use crate::{
    assets::GameDefinition,
    gameplay::{GameStep, SessionEntity},
    input::GameInput,
    life::{LifeState, Vitality},
    origins::content::{ContentId, WeaponId},
    player::Player,
};
use avian3d::prelude::*;
use bevy::{prelude::*, world_serialization::WorldAssetRoot};

#[derive(Clone, serde::Deserialize)]
pub struct MineDefinition {
    pub stock: u32,
    pub limit: u32,
    pub place_seconds: f32,
    pub recovery_seconds: f32,
    pub trigger_radius: f32,
    pub trigger_cos: f32,
    pub minimum_forward: f32,
    pub alert_seconds: f32,
    pub unsafe_seconds: f32,
    pub radius: f32,
    pub inner_damage: u32,
    pub outer_damage: u32,
    pub blast_cos: f32,
    pub presentation: ContentId,
}
#[derive(Component, Default)]
pub struct MineInventory {
    pub definition: Option<WeaponId>,
    pub count: u32,
    pub remaining: f32,
    held: bool,
    placing: bool,
}
impl MineInventory {
    pub(crate) fn presentation_phase(&self) -> Option<(bool, f32)> {
        self.busy().then_some((self.placing, self.remaining))
    }
    pub fn busy(&self) -> bool {
        self.remaining > 0.
    }
    pub fn cancel(&mut self) {
        self.remaining = 0.;
        self.placing = false;
    }
    pub fn receive(
        &mut self,
        weapon: &crate::origins::content::WeaponDefinition,
    ) -> Result<(), crate::interactions::InteractionRejection> {
        if self.busy() {
            return Err(crate::interactions::InteractionRejection::Busy);
        }
        if self.definition.is_some() {
            return Err(crate::interactions::InteractionRejection::Duplicate);
        }
        let Some(profile) = &weapon.mine else {
            return Err(crate::interactions::InteractionRejection::Unavailable);
        };
        self.definition = Some(weapon.id.clone());
        self.count = profile.stock;
        Ok(())
    }
}
#[derive(Component)]
pub struct PlantedMine {
    pub owner: Entity,
    pub definition: WeaponId,
    pub(crate) profile: MineDefinition,
    pub unsafe_plant: bool,
}

// A mine either watches its trigger volume or counts down to a blast.
#[derive(Component)]
pub(crate) struct MineSensor(Collider);

#[derive(Component)]
struct MineFuse(f32);

fn arm(mine: &mut EntityCommands, profile: &MineDefinition, unsafe_plant: bool) {
    if unsafe_plant {
        mine.insert(MineFuse(profile.unsafe_seconds));
    } else {
        mine.insert(MineSensor(Collider::cylinder(
            profile.trigger_radius,
            4.8768,
        )));
    }
}

#[derive(Resource, Default)]
pub struct MineEvidence {
    pub placed: u32,
    pub unsafe_plants: u32,
    pub triggered: u32,
    pub detonated: u32,
    pub blocked: u32,
    pub replenished: u32,
    pub peak_owned: usize,
    pub events: Vec<serde_json::Value>,
}
impl MineEvidence {
    fn record(&mut self, event: serde_json::Value) {
        if self.events.len() < 128 {
            self.events.push(event)
        }
    }
}
pub fn install(app: &mut App) {
    app.init_resource::<MineEvidence>()
        .add_systems(
            FixedUpdate,
            // Unsafe plants tick immediately. A sensor hit starts its fuse next tick.
            (place, tick_fuses, detect)
                .chain()
                .in_set(GameStep::Combat)
                .after(crate::equipment::throw_input)
                .before(crate::equipment::resolve_blasts)
                .run_if(in_state(crate::GameState::Playing)),
        )
        .add_systems(
            FixedUpdate,
            replenish
                .in_set(GameStep::Rounds)
                .after(crate::rounds::advance)
                .run_if(in_state(crate::GameState::Playing)),
        );
}
fn replenish(
    session: Res<crate::session::SessionId>,
    mut started: MessageReader<crate::rounds::RoundStarted>,
    definition: Res<GameDefinition>,
    mut players: Query<&mut MineInventory>,
    mut evidence: ResMut<MineEvidence>,
) {
    for event in started.read() {
        if event.session != *session {
            continue;
        }
        for mut inventory in &mut players {
            if let Some(profile) = inventory
                .definition
                .as_ref()
                .and_then(|id| definition.content.weapons.iter().find(|w| w.id == *id))
                .and_then(|w| w.mine.as_ref())
            {
                inventory.count = profile.stock;
                evidence.replenished += 1;
                evidence.record(serde_json::json!({"event":"replenish","round":event.round,"stock":inventory.count}));
            }
        }
    }
}
fn plant_position(
    query: &SpatialQuery,
    filter: &SpatialQueryFilter,
    center: Vec3,
    forward: Vec3,
    height: f32,
) -> Option<Vec3> {
    let origin = center + forward * 0.7;
    let hit = query.cast_ray(origin, Dir3::NEG_Y, height + 1., true, filter)?;
    if hit.normal.y < 0.7 {
        return None;
    }
    let position = origin - Vec3::Y * hit.distance + Vec3::Y * 0.08;
    let (direction, distance) = Dir3::new_and_length(position - center).ok()?;
    query
        .cast_shape(
            &Collider::sphere(0.06),
            center,
            Quat::IDENTITY,
            direction,
            &ShapeCastConfig::from_max_distance(distance),
            filter,
        )
        .is_none()
        .then_some(position)
}
fn place(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    input: Res<GameInput>,
    definition: Res<GameDefinition>,
    query: SpatialQuery,
    sensors: crate::environment::SceneSensors,
    server: Res<AssetServer>,
    mines: Query<&PlantedMine>,
    lava: Query<&crate::maps::Lava>,
    bodies: Query<&Collider>,
    mut players: Query<(
        Entity,
        &Player,
        &Transform,
        &Vitality,
        &mut MineInventory,
        &mut crate::weapons::WeaponInventory,
        &crate::equipment::GrenadeInventory,
        &crate::equipment::TacticalInventory,
        Has<crate::perks::PerkDrinking>,
        crate::equipment::EquipmentLocks,
    )>,
    mut evidence: ResMut<MineEvidence>,
) {
    for (
        owner,
        player,
        pose,
        vitality,
        mut inventory,
        mut weapon,
        grenades,
        tactical,
        drinking,
        locks,
    ) in &mut players
    {
        let pressed = input.mine_held && !inventory.held;
        inventory.held = input.mine_held;
        let Some(id) = inventory.definition.clone() else {
            continue;
        };
        let Some(profile) = definition
            .content
            .weapons
            .iter()
            .find(|w| w.id == id)
            .and_then(|w| w.mine.as_ref())
        else {
            continue;
        };
        if vitality.state() != LifeState::Standing || drinking || locks.active() {
            inventory.cancel();
            continue;
        }
        if inventory.remaining > 0. {
            inventory.remaining = (inventory.remaining - time.delta_secs()).max(0.);
            if inventory.remaining > 0. || !inventory.placing {
                continue;
            }
            inventory.placing = false;
            let forward = Quat::from_rotation_y(player.yaw) * Vec3::NEG_Z;
            let filter = crate::environment::player_solids(std::iter::once(owner).chain(&sensors));
            let Some(position) =
                plant_position(&query, &filter, pose.translation, forward, player.height)
            else {
                evidence.blocked += 1;
                continue;
            };
            let owned = mines
                .iter()
                .filter(|m| m.owner == owner && !m.unsafe_plant)
                .count();
            let unsafe_plant = owned >= profile.limit as usize
                || lava.single().is_ok_and(|lava| {
                    lava.lava_at(position)
                        || bodies
                            .get(owner)
                            .is_ok_and(|shape| lava.touching(pose, shape))
                });
            let Some(scene) = definition
                .content
                .presentations
                .iter()
                .find(|p| p.id == profile.presentation)
            else {
                continue;
            };
            let entity = commands
                .spawn((
                    SessionEntity,
                    PlantedMine {
                        owner,
                        definition: id.clone(),
                        unsafe_plant,
                        profile: profile.clone(),
                    },
                    Transform::from_translation(position)
                        .with_rotation(Quat::from_rotation_y(player.yaw)),
                    Visibility::default(),
                    Name::new("Claymore"),
                ))
                .id();
            arm(&mut commands.entity(entity), profile, unsafe_plant);
            commands.entity(entity).with_children(|children| {
                children.spawn((
                    WorldAssetRoot(server.load(scene.scene.clone().expect("validated mine scene"))),
                    Transform::from_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2)),
                    Visibility::default(),
                ));
            });
            inventory.count -= 1;
            inventory.remaining = profile.recovery_seconds;
            evidence.placed += 1;
            evidence.unsafe_plants += u32::from(unsafe_plant);
            evidence.peak_owned = evidence.peak_owned.max(owned + usize::from(!unsafe_plant));
            evidence.record(serde_json::json!({"event":"place","position":position.to_array(),"owned":owned,"unsafe":unsafe_plant,"stock":inventory.count}));
        } else if pressed
            && inventory.count > 0
            && !grenades.busy()
            && !tactical.busy()
            && weapon.action == crate::weapons::WeaponAction::Ready
        {
            inventory.placing = true;
            inventory.remaining = profile.place_seconds;
            weapon.cancel_action();
        }
    }
}
fn tick_fuses(
    mut commands: Commands,
    session: Res<crate::session::SessionId>,
    time: Res<Time<Fixed>>,
    mut mines: Query<(Entity, &PlantedMine, &Transform, &mut MineFuse)>,
    mut blasts: ResMut<crate::equipment::BlastQueue>,
    mut evidence: ResMut<MineEvidence>,
) {
    for (entity, mine, pose, mut fuse) in &mut mines {
        fuse.0 -= time.delta_secs();
        if fuse.0 > 0. {
            continue;
        }
        let profile = &mine.profile;
        let forward = pose.rotation * Vec3::NEG_Z;
        blasts.0.push(crate::equipment::BlastRequest {
            session: *session,
            owner: mine.owner,
            definition: mine.definition.clone(),
            center: pose.translation,
            radius: profile.radius,
            inner_radius: 0.,
            inner_damage: profile.inner_damage,
            outer_damage: profile.outer_damage,
            direction: Some((forward, profile.blast_cos)),
            category: None,
            player_damage: None,
            source: None,
        });
        evidence.detonated += 1;
        evidence.record(serde_json::json!({"event":"detonate","unsafe":mine.unsafe_plant}));
        commands.entity(entity).despawn();
    }
}

fn detect(
    mut commands: Commands,
    query: SpatialQuery,
    mines: Query<(Entity, &PlantedMine, &Transform, &MineSensor)>,
    targets: Query<
        (Entity, &Vitality, &Transform, &Collider),
        (With<crate::enemies::Zombie>, Without<ColliderDisabled>),
    >,
    mut evidence: ResMut<MineEvidence>,
) {
    for (entity, mine, pose, sensor) in &mines {
        let profile = &mine.profile;
        let forward = pose.rotation * Vec3::NEG_Z;
        for (target, life, target_pose, collider) in &targets {
            if life.state() != LifeState::ActorAlive || target == mine.owner {
                continue;
            }
            let delta = target_pose.translation - pose.translation;
            if forward.dot(delta) < profile.minimum_forward {
                continue;
            }
            let Ok(direction) = Dir3::new(delta) else {
                continue;
            };
            if forward.dot(direction.as_vec3()) <= profile.trigger_cos {
                continue;
            }
            if !avian3d::collision::collider::contact_query::intersection_test(
                &sensor.0,
                pose.translation,
                Quat::IDENTITY,
                collider,
                target_pose.translation,
                target_pose.rotation,
            )
            .unwrap_or(false)
            {
                continue;
            }
            if query
                .cast_ray_predicate(
                    pose.translation,
                    direction,
                    delta.length(),
                    true,
                    &crate::environment::solids([target, mine.owner]),
                    &|e| !targets.contains(e),
                )
                .is_some()
            {
                continue;
            }
            commands
                .entity(entity)
                .remove::<MineSensor>()
                .insert(MineFuse(profile.alert_seconds));
            evidence.triggered += 1;
            evidence.record(serde_json::json!({"event":"trigger","target":target.to_bits(),"delay":profile.alert_seconds,"distance":delta.length()}));
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile() -> MineDefinition {
        MineDefinition {
            stock: 2,
            limit: 2,
            place_seconds: 1.,
            recovery_seconds: 1.,
            trigger_radius: 3.,
            trigger_cos: 0.5,
            minimum_forward: 0.1,
            alert_seconds: 0.25,
            unsafe_seconds: 0.5,
            radius: 4.,
            inner_damage: 150,
            outer_damage: 30,
            blast_cos: 0.4,
            presentation: ContentId("test".into()),
        }
    }

    #[test]
    fn claymores_ignore_friendly_actors_and_inactive_zombie_colliders() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            TransformPlugin,
            AssetPlugin::default(),
            bevy::mesh::MeshPlugin,
            PhysicsPlugins::new(PostUpdate),
        ))
        .init_resource::<MineEvidence>()
        .add_systems(Update, detect);
        app.finish();
        let mine = app
            .world_mut()
            .spawn((
                PlantedMine {
                    owner: Entity::PLACEHOLDER,
                    definition: WeaponId("mine".into()),
                    profile: profile(),
                    unsafe_plant: false,
                },
                MineSensor(Collider::cylinder(3., 4.8768)),
                Transform::IDENTITY,
            ))
            .id();
        let target = app
            .world_mut()
            .spawn((
                Vitality::ordinary_actor(200, 200).unwrap(),
                Collider::sphere(0.4),
                Transform::from_translation(Vec3::NEG_Z),
            ))
            .id();
        app.update();
        assert!(app.world().get::<MineFuse>(mine).is_none());
        app.world_mut().entity_mut(target).insert((
            crate::enemies::Zombie::new(
                Vec3::NEG_Z,
                ContentId("zombie".into()),
                crate::rounds::Gait::Walk,
            ),
            ColliderDisabled,
        ));
        app.update();
        assert!(app.world().get::<MineFuse>(mine).is_none());
        app.world_mut()
            .entity_mut(target)
            .remove::<ColliderDisabled>();
        app.update();
        assert!(app.world().get::<MineFuse>(mine).is_some());
    }

    #[test]
    fn only_over_limit_plants_start_with_a_fuse() {
        let mut world = World::new();
        for unsafe_plant in [false, true] {
            let mut commands = world.commands();
            let mut mine = commands.spawn_empty();
            arm(&mut mine, &profile(), unsafe_plant);
            let id = mine.id();
            world.flush();
            assert_eq!(world.get::<MineSensor>(id).is_some(), !unsafe_plant);
            assert_eq!(
                world.get::<MineFuse>(id).map(|f| f.0),
                unsafe_plant.then_some(0.5)
            );
        }
    }

    #[test]
    fn a_clear_landing_point_behind_a_wall_is_not_reachable() {
        use bevy::ecs::system::RunSystemOnce;

        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            TransformPlugin,
            AssetPlugin::default(),
            bevy::mesh::MeshPlugin,
            PhysicsPlugins::new(PostUpdate),
        ));
        app.finish();
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(4., 0.2, 4.),
            Transform::from_xyz(0., -0.1, 0.),
        ));
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(1., 2., 0.05),
            Transform::from_xyz(0., 1., -0.45),
        ));
        app.update();
        app.update();
        app.world_mut()
            .run_system_once(|query: SpatialQuery| {
                let filter = crate::environment::player_solids([]);
                assert!(plant_position(&query, &filter, Vec3::Y, Vec3::Z, 2.).is_some());
                assert!(plant_position(&query, &filter, Vec3::Y, Vec3::NEG_Z, 2.).is_none());
            })
            .unwrap();
    }

    #[test]
    fn fuse_queues_one_directional_blast_in_the_current_session() {
        let mut app = App::new();
        let mut time = Time::<Fixed>::default();
        time.advance_by(std::time::Duration::from_millis(125));
        app.insert_resource(time)
            .insert_resource(crate::session::SessionId(42))
            .init_resource::<MineEvidence>()
            .init_resource::<crate::equipment::BlastQueue>()
            .add_systems(Update, tick_fuses);
        let owner = app.world_mut().spawn_empty().id();
        let entity = app
            .world_mut()
            .spawn((
                PlantedMine {
                    owner,
                    definition: WeaponId("mine".into()),
                    profile: profile(),
                    unsafe_plant: false,
                },
                Transform::from_translation(Vec3::X),
                MineFuse(0.25),
            ))
            .id();
        app.update();
        assert!(app.world().get_entity(entity).is_ok());
        app.update();
        app.update();
        assert!(app.world().get_entity(entity).is_err());
        let queue = &app.world().resource::<crate::equipment::BlastQueue>().0;
        assert_eq!(queue.len(), 1);
        assert_eq!(queue[0].owner, owner);
        assert_eq!(queue[0].session.0, 42);
        assert_eq!(queue[0].center, Vec3::X);
        assert_eq!(queue[0].direction, Some((Vec3::NEG_Z, 0.4)));
        assert_eq!(queue[0].inner_damage, 150);
    }

    #[test]
    fn holding_the_shield_blocks_both_grenades_and_claymores() {
        use crate::{
            crafting::BuildableInventory,
            equipment::{EquipmentEvidence, GrenadeInventory, throw_input},
        };
        #[derive(serde::Deserialize)]
        struct Catalog {
            weapons: Vec<crate::origins::WeaponDefinition>,
        }
        let root = std::path::Path::new("gameplay/origins");
        let mut game: GameDefinition = crate::origins::read(&root.join("game.json"));
        let Catalog { weapons } = crate::origins::read(&root.join("weapons.json"));
        let frag = weapons
            .iter()
            .find(|w| w.id.0 == "weapon.frag_grenade_zm")
            .unwrap();
        let grenades = GrenadeInventory::new(frag.id.clone(), frag.throwable.as_ref().unwrap());
        let mut mines = MineInventory::default();
        mines
            .receive(weapons.iter().find(|w| w.mine.is_some()).unwrap())
            .unwrap();
        game.content.weapons = weapons;
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            TransformPlugin,
            AssetPlugin::default(),
            bevy::mesh::MeshPlugin,
            PhysicsPlugins::new(PostUpdate),
        ))
        .init_resource::<GameInput>()
        .insert_resource(game)
        .init_resource::<MineEvidence>()
        .init_resource::<EquipmentEvidence>()
        .init_resource::<crate::damage::DamageQueue>()
        .add_systems(Update, (throw_input, place).chain());
        app.finish();
        let player = app
            .world_mut()
            .spawn((
                Player {
                    yaw: 0.,
                    pitch: 0.,
                    velocity: Vec3::ZERO,
                    height: 1.8,
                    grounded: true,
                    crouched: false,
                    prone: false,
                    eye_height: 1.6,
                },
                Transform::default(),
                Vitality::human(
                    100,
                    100,
                    1,
                    crate::life::PlayerLethalPolicy::SoloOrLastEligiblePlayer,
                )
                .unwrap(),
                crate::weapons::WeaponInventory::default(),
                BuildableInventory {
                    shield_held: true,
                    shield_health: 1500,
                    ..default()
                },
                grenades,
                mines,
            ))
            .id();
        app.world_mut().resource_mut::<GameInput>().mine_held = true;
        app.update();
        assert!(!app.world().get::<MineInventory>(player).unwrap().busy());
        app.world_mut().resource_mut::<GameInput>().grenade_held = true;
        app.update();
        assert!(!app.world().get::<GrenadeInventory>(player).unwrap().busy());
        app.world_mut()
            .get_mut::<BuildableInventory>(player)
            .unwrap()
            .shield_held = false;
        app.update();
        assert!(!app.world().get::<GrenadeInventory>(player).unwrap().busy());
        app.world_mut().resource_mut::<GameInput>().grenade_held = false;
        app.update();
        app.world_mut().resource_mut::<GameInput>().grenade_held = true;
        app.update();
        assert!(app.world().get::<GrenadeInventory>(player).unwrap().busy());
    }
}
