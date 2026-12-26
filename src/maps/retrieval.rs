//! World pickups created from ordinary projectile contacts and planted mines.
use super::*;
use crate::{
    enemies::body_center,
    gameplay::Zombie,
    hit_regions::HitRig,
    life::{LifeState, Vitality},
    mines::{MineInventory, MineSensor, PlantedMine},
    movement::platforms::MovingPlatform,
    origins::WeaponId,
    player::Player,
    projectiles::ProjectileImpact,
    weapons::{HitRegion, WeaponInventory},
};
use avian3d::prelude::SpatialQuery;

pub(super) struct Plugin;
impl bevy::app::Plugin for Plugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Recovered>()
            .add_systems(
                OnEnter(GameState::StartingSession),
                crate::session::reset::<Recovered>.in_set(SessionSetup::Prepare),
            )
            .add_systems(
                FixedUpdate,
                (
                    embed.after(GameStep::Combat).before(GameStep::Damage),
                    (recover_blades, mine_prompts)
                        .after(GameStep::Movement)
                        .before(crate::interactions::SelectInteraction),
                    recover_mines.in_set(UseMap),
                    disable_mines
                        .after(GameStep::Combat)
                        .before(GameStep::Damage),
                )
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

#[derive(Resource, Default)]
struct Recovered {
    embedded: u32,
    mounted: u32,
    blades: u32,
    mines: u32,
    disabled: u32,
}

#[derive(Component)]
struct Blade {
    owner: Entity,
    weapon: WeaponId,
    trigger: Vec3,
    anchor: Anchor,
}

#[derive(Clone, Copy)]
enum Anchor {
    Ground,
    Mounted {
        target: Entity,
        joint: Option<Entity>,
        offset: Transform,
    },
    Falling {
        from: Entity,
        velocity: f32,
    },
}

impl Anchor {
    fn mounted(target: Entity, joint: Option<Entity>, frame: Transform, pose: Transform) -> Self {
        let inverse = frame.rotation.inverse();
        let offset = Transform::from_translation(inverse * (pose.translation - frame.translation))
            .with_rotation(inverse * pose.rotation);
        Self::Mounted {
            target,
            joint,
            offset,
        }
    }
}

fn joint_pose(joint: &GlobalTransform) -> Option<Transform> {
    // Detached limbs have zero-scale bones. A live bone may be in native inches.
    if joint.affine().matrix3.determinant().abs() <= f32::EPSILON {
        return None;
    }
    Some(joint.compute_transform().with_scale(Vec3::ONE))
}

fn embed(
    mut commands: Commands,
    game: Res<GameDefinition>,
    assets: Res<AssetServer>,
    mut hits: MessageReader<ProjectileImpact>,
    frames: Query<(&Transform, Has<MovingPlatform>)>,
    joints: Query<&GlobalTransform>,
    rigs: Query<&HitRig>,
    mut stats: ResMut<Recovered>,
) {
    for hit in hits.read() {
        if !hit.weapon.0.starts_with("weapon.knife_ballistic_") {
            continue;
        }
        let pose = Transform::from_translation(hit.point)
            .with_rotation(Quat::from_rotation_arc(Vec3::X, *hit.direction));
        let mut anchor = Anchor::Ground;
        if let Some((target, region)) = hit.target
            && let Ok((body, platform)) = frames.get(target)
        {
            if region != HitRegion::None {
                // A single hit region can cover several joints. Prefer the one
                // whose current animated pose is nearest the point of impact.
                let bound = rigs
                    .iter()
                    .filter(|rig| rig.owner == target && rig.active)
                    .flat_map(|rig| &rig.bindings)
                    .filter(|b| b.region == region)
                    .filter_map(|b| Some((b.joint, joint_pose(joints.get(b.joint).ok()?)?)))
                    .min_by(|(_, a), (_, b)| {
                        a.translation
                            .distance_squared(hit.point)
                            .total_cmp(&b.translation.distance_squared(hit.point))
                    });
                let (joint, frame) = bound.map_or((None, *body), |(j, frame)| (Some(j), frame));
                anchor = Anchor::mounted(target, joint, frame, pose);
            } else if platform {
                anchor = Anchor::mounted(target, None, *body, pose);
            }
        }
        let entity = prop(
            &mut commands,
            &game,
            &assets,
            "t5_weapon_ballistic_knife_blade_retrieve",
            pose,
        );
        stats.embedded += 1;
        stats.mounted += u32::from(matches!(anchor, Anchor::Mounted { .. }));
        commands.entity(entity).insert(Blade {
            owner: hit.owner,
            weapon: hit.weapon.clone(),
            trigger: pose.rotation.inverse() * hit.normal * (10. * INCH),
            anchor,
        });
    }
}

fn recover_blades(
    mut commands: Commands,
    game: Res<GameDefinition>,
    time: Res<Time<Fixed>>,
    spatial: SpatialQuery,
    mut stats: ResMut<Recovered>,
    mut players: Query<(&Player, &Transform, &Vitality, &mut WeaponInventory), Without<Blade>>,
    mut knives: Query<(Entity, &mut Blade, &mut Transform)>,
    frames: Query<
        (
            &Transform,
            Option<&Vitality>,
            Option<&Zombie>,
            Has<MovingPlatform>,
        ),
        Without<Blade>,
    >,
    joints: Query<&GlobalTransform>,
) {
    for (entity, mut knife, mut pose) in &mut knives {
        let Ok((player, body, life, mut inventory)) = players.get_mut(knife.owner) else {
            commands.entity(entity).despawn();
            continue;
        };
        if life.state() == LifeState::HumanTerminal
            || !inventory
                .owned()
                .any(|(_, weapon)| weapon.definition == knife.weapon)
        {
            commands.entity(entity).despawn();
            continue;
        }
        let mut trigger = pose.transform_point(knife.trigger);
        match knife.anchor {
            Anchor::Ground => {}
            Anchor::Mounted {
                target,
                joint,
                offset,
            } => {
                let frame = frames.get(target).ok().filter(|(_, health, _, _)| {
                    health.is_none_or(|h| h.state() == LifeState::ActorAlive)
                });
                let Some((t, _, zombie, _)) = frame else {
                    knife.anchor = Anchor::Falling {
                        from: target,
                        velocity: 0.,
                    };
                    continue;
                };
                let frame = if let Some(joint) = joint {
                    let Some(frame) = joints.get(joint).ok().and_then(joint_pose) else {
                        knife.anchor = Anchor::Falling {
                            from: target,
                            velocity: 0.,
                        };
                        continue;
                    };
                    frame
                } else {
                    *t
                };
                *pose = frame.mul_transform(offset);
                trigger = pose.transform_point(knife.trigger);
                if let Some(zombie) = zombie
                    && let Some(definition) = game
                        .content
                        .enemies
                        .iter()
                        .find(|d| d.id == zombie.definition)
                {
                    trigger = t.translation - body_center(definition, zombie.crawler())
                        + Vec3::Y * (10. * INCH);
                }
            }
            Anchor::Falling { from, velocity } => {
                let dt = time.delta_secs();
                let speed = velocity + game.tuning.gravity * dt;
                let distance = (speed + velocity) * 0.5 * dt;
                if let Some(hit) = spatial.cast_ray(
                    pose.translation,
                    Dir3::NEG_Y,
                    distance + INCH,
                    true,
                    &crate::environment::solids([knife.owner, from]),
                ) {
                    pose.translation.y -= hit.distance - INCH;
                    knife.trigger = pose.rotation.inverse() * Vec3::Y * (10. * INCH);
                    knife.anchor = match frames.get(hit.entity) {
                        Ok((frame, _, _, true)) => Anchor::mounted(hit.entity, None, *frame, *pose),
                        _ => Anchor::Ground,
                    };
                } else if speed > game.tuning.gravity * 10. {
                    commands.entity(entity).despawn();
                } else {
                    pose.translation.y -= distance;
                    knife.anchor = Anchor::Falling {
                        from,
                        velocity: speed,
                    };
                }
                continue;
            }
        }
        let delta = trigger - body.translation;
        if player.grounded
            && life.state() == LifeState::Standing
            && delta.xz().length_squared() <= (50. * INCH).powi(2)
            && delta.y.abs() <= 50. * INCH + player.height * 0.5
            && let Some(weapon) = game.content.weapons.iter().find(|w| w.id == knife.weapon)
            && inventory.recover_blade(weapon)
        {
            if game.audio.aliases.contains_key("wpn_bal_knife_pickup_npc") {
                sound(&mut commands, "wpn_bal_knife_pickup_npc", pose.translation);
            }
            commands.entity(entity).despawn();
            stats.blades += 1;
        }
    }
}

#[derive(Component)]
struct Disabled(f32);

fn mine_prompts(
    mut commands: Commands,
    owners: Query<&MineInventory, With<Player>>,
    mut mines: Query<(Entity, &PlantedMine, Has<MineSensor>, Option<&mut UseSite>)>,
) {
    for (entity, mine, armed, site) in &mut mines {
        let enabled = armed
            && owners.get(mine.owner).is_ok_and(|inventory| {
                inventory.definition.as_ref() == Some(&mine.definition)
                    && inventory.count < mine.profile.stock
                    && !inventory.busy()
            });
        if let Some(mut site) = site {
            site.enabled = enabled;
        } else if enabled {
            let mut site = UseSite::new("pick up Claymore");
            site.offset.y = 20. * INCH;
            commands.entity(entity).insert(site);
        }
    }
}

fn recover_mines(
    mut commands: Commands,
    mut uses: MessageReader<Activated>,
    mut owners: Query<&mut MineInventory, With<Player>>,
    mines: Query<&PlantedMine, With<MineSensor>>,
    mut stats: ResMut<Recovered>,
) {
    for &Activated(entity) in uses.read() {
        if let Ok(mine) = mines.get(entity)
            && let Ok(mut inventory) = owners.get_mut(mine.owner)
            && inventory.definition.as_ref() == Some(&mine.definition)
            && inventory.count < mine.profile.stock
            && !inventory.busy()
        {
            inventory.count += 1;
            stats.mines += 1;
            commands.entity(entity).despawn();
        }
    }
}

fn disable_mines(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut pulses: MessageReader<EmpPulse>,
    active: Query<(Entity, &Transform), With<MineSensor>>,
    mut disabled: Query<(Entity, &mut Disabled), With<PlantedMine>>,
    mut stats: ResMut<Recovered>,
) {
    for (entity, mut timer) in &mut disabled {
        timer.0 -= time.delta_secs();
        if timer.0 <= 0. {
            commands.entity(entity).despawn();
            stats.disabled += 1;
        }
    }
    for pulse in pulses.read() {
        for (entity, pose) in &active {
            if pose.translation.distance_squared(pulse.center) <= pulse.radius.powi(2) {
                crate::native_fx::emit(
                    &mut commands,
                    "weapon/emp/fx_emp_explosion_equip",
                    Transform::from_translation(pose.translation + Vec3::Y * (5. * INCH)),
                );
                commands
                    .entity(entity)
                    .remove::<(MineSensor, UseSite)>()
                    .insert(Disabled(1.1));
            }
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    let blades = world
        .query::<(&Blade, &Transform)>()
        .iter(world)
        .map(|(blade, pose)| {
            serde_json::json!({"weapon":blade.weapon, "position":pose.translation,
            "mounted":matches!(blade.anchor, Anchor::Mounted{..})})
        })
        .collect::<Vec<_>>();
    if let Some(stats) = world.get_resource::<Recovered>() {
        result["retrieval"] = serde_json::json!({"blades":blades,"retrieved":stats.blades,
            "embedded":stats.embedded,"mounted":stats.mounted,
            "mines_recovered":stats.mines,"mines_disarmed":stats.disabled});
    }
}
