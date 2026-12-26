use crate::{
    GameState,
    assets::GameDefinition,
    gameplay::{GameStep, Session, SessionEntity},
    player::Player,
};
use avian3d::prelude::*;
use bevy::prelude::*;
const MEDALLIONS: [[f32; 3]; 4] = [
    [-11.1252, 11.5316, 1.5748],
    [-71.0438, 9.1694, -1.4732],
    [26.2636, 13.35405, 53.9242],
    [33.36925, -6.45795, -116.32565],
];
const MEDALLION_APPROACHES: [[f32; 3]; 4] = [
    [-11.6586, 12.8524, 3.2004],
    [-70.612, 9.8806, -2.1336],
    [26.9494, 14.0208, 53.5686],
    [35.3695, -4.2164, -114.5413],
];
const REWARD: [f32; 3] = [-2.2352, 9.5504, 0.2032];
const BLOOD: [f32; 3] = [3.0988, 8.5344, 6.9088];

#[derive(Resource, Default)]
pub struct SideRewards {
    pub seals: [bool; 4],
    pub magna_collected: bool,
    pub fires_out: [bool; 3],
    fire_timer: f32,
    blood_round: Option<u32>,
    spare: std::collections::HashSet<Entity>,
    delivered: bool,
}
#[derive(Clone, Copy)]
enum MedallionLeg {
    Approach(usize),
    Collect(usize),
    Depart(usize),
    Deliver,
}
#[derive(Component)]
pub(crate) struct MedallionFlight {
    leg: MedallionLeg,
    wait: f32,
}
impl MedallionFlight {
    fn goal(&self) -> Vec3 {
        match self.leg {
            MedallionLeg::Approach(index) | MedallionLeg::Depart(index) => {
                Vec3::from_array(MEDALLION_APPROACHES[index])
            }
            MedallionLeg::Collect(index) => Vec3::from_array(MEDALLIONS[index]) + Vec3::Y * 0.762,
            MedallionLeg::Deliver => Vec3::from_array(REWARD) + Vec3::Y * 0.762,
        }
    }

    pub(crate) fn owns_goal(&self, goal: Option<Vec3>) -> bool {
        goal == Some(self.goal())
    }
}
#[derive(Component)]
struct Medallion(usize);
#[derive(Component)]
pub(crate) struct Reward;
pub struct SideRewardPlugin;
impl Plugin for SideRewardPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SideRewards>()
            .add_systems(
                OnEnter(GameState::StartingSession),
                reset.in_set(crate::session::SessionSetup::World),
            )
            .add_systems(
                FixedUpdate,
                (spare_change, fires, medallions)
                    .in_set(GameStep::Rewards)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(FixedUpdate, select_interaction.in_set(crate::interactions::SelectInteraction))
            .add_systems(
                FixedUpdate,
                collect
                    .in_set(GameStep::Interactions)
                    .after(crate::quest_recovery::recover)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}
fn reset(
    mut commands: Commands,
    mut state: ResMut<SideRewards>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
) {
    *state = default();
    let scene =
        crate::assets::native_scene(&game, "p6_zm_tm_medallion").expect("Origins medallion model");
    for (index, position) in MEDALLIONS.into_iter().enumerate() {
        commands.spawn((
            SessionEntity,
            Medallion(index),
            WorldAssetRoot(server.load(scene.clone())),
            Transform::from_translation(Vec3::from_array(position)).with_rotation(if index == 3 {
                Quat::from_rotation_z(-36_f32.to_radians())
            } else {
                Quat::IDENTITY
            }),
            Visibility::Inherited,
        ));
    }
}
fn spare_change(
    mut commands: Commands,
    mut state: ResMut<SideRewards>,
    mut session: ResMut<Session>,
    spatial: SpatialQuery,
    players: Query<(Entity, &Player, &Transform, &crate::life::Vitality)>,
    machines: Query<(
        Entity,
        &Transform,
        Option<&crate::interactions::Usable>,
        Option<&crate::stations::Station>,
    )>,
) {
    let Ok((owner, player, pose, health)) = players.single() else {
        return;
    };
    if !player.prone || health.state() != crate::life::LifeState::Standing {
        return;
    }
    for (entity, location, usable, station) in &machines {
        let eligible = usable.is_some_and(|u| {
            matches!(
                u.source.action,
                crate::origins::content::InteractionAction::Perk { .. }
            )
        }) || matches!(station, Some(crate::stations::Station::PackAPunch));
        if !eligible || state.spare.contains(&entity) {
            continue;
        }
        let touching = spatial
            .shape_intersections(
                &Collider::cylinder(0.889, 1.6256),
                location.translation + Vec3::Y * 0.8128,
                Quat::IDENTITY,
                &SpatialQueryFilter::default(),
            )
            .contains(&owner);
        if touching {
            state.spare.insert(entity);
            session.award(25);
            crate::audio::emit(
                &mut commands,
                "purchase",
                crate::audio::SoundSource::World(pose.translation),
            );
        }
    }
}
fn fires(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut state: ResMut<SideRewards>,
    session: Res<Session>,
    weather: Res<crate::environment::weather::Weather>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut hits: MessageReader<crate::environment::support::EnvironmentalHit>,
    triggers: Query<&crate::environment::triggers::MapTrigger>,
    players: Query<(), With<Player>>,
) {
    if let Some(round) = state.blood_round {
        if session.round <= round || weather.kind == crate::environment::weather::WeatherKind::Rain
        {
            return;
        }
        state.blood_round = None;
        state.fires_out = [false; 3];
    }
    state.fire_timer = (state.fire_timer - time.delta_secs()).max(0.);
    if state.fire_timer == 0. && state.fires_out.iter().any(|b| *b) {
        state.fires_out = [false; 3];
    }
    for hit in hits.read() {
        if !hit.weapon.0.starts_with("weapon.staff_water_") || !players.contains(hit.attacker) {
            continue;
        }
        let Ok(trigger) = triggers.get(hit.target) else {
            continue;
        };
        let Some(source) = game.environment.triggers.iter().find(|t| {
            t.id == trigger.0
                && t.source
                    .get("targetname")
                    .is_some_and(|n| n == "wagon_damage_trigger")
        }) else {
            continue;
        };
        let Some(index) = source
            .source
            .get("script_noteworthy")
            .and_then(|n| n.strip_prefix("wagon_"))
            .and_then(|n| n.strip_suffix("_fire"))
            .and_then(|n| n.parse::<usize>().ok())
            .and_then(|n| n.checked_sub(1))
            .filter(|i| *i < 3)
        else {
            continue;
        };
        if !state.fires_out[index] {
            state.fires_out[index] = true;
            if state.fire_timer == 0. {
                state.fire_timer = 30.;
            }
        }
    }
    if state.fires_out.iter().all(|b| *b) {
        state.blood_round = Some(session.round);
        state.fire_timer = 0.;
        crate::audio::emit(
            &mut commands,
            "mus_side_stinger_1",
            crate::audio::SoundSource::World(Vec3::from_array(BLOOD)),
        );
        crate::powerups::spawn_named(
            &mut commands,
            &game,
            &server,
            "zombie_blood",
            Vec3::from_array(BLOOD),
        );
    }
}

#[test]
fn the_wagon_reward_emits_the_normal_pickup_sounds_once() {
    let mut game: GameDefinition =
        crate::origins::read(std::path::Path::new("gameplay/origins/game.json"));
    for alias in ["zmb_spawn_powerup", "zmb_spawn_powerup_loop"] {
        game.audio
            .aliases
            .insert(alias.into(), crate::audio::Alias { native: Vec::new() });
    }
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<WorldAsset>()
        .insert_resource(game)
        .init_resource::<Session>()
        .init_resource::<crate::environment::weather::Weather>()
        .add_message::<crate::environment::support::EnvironmentalHit>()
        .insert_resource(SideRewards {
            fires_out: [true; 3],
            fire_timer: 1.,
            ..default()
        })
        .add_systems(Update, fires);
    app.update();
    app.update();
    let world = app.world_mut();
    let (pickup, pose) = world
        .query_filtered::<(&crate::powerups::Pickup, &Transform), With<WorldAssetRoot>>()
        .single(world)
        .unwrap();
    assert_eq!(
        world.resource::<GameDefinition>().content.powerups[pickup.definition]
            .id
            .0,
        "powerup.zombie_blood"
    );
    assert_eq!(pose.translation, Vec3::from_array(BLOOD));
    // One quest stinger, one pickup spawn and one attached loop.
    assert_eq!(
        world
            .query::<&crate::audio::SoundRequest>()
            .iter(world)
            .count(),
        3
    );
}

fn medallions(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut state: ResMut<SideRewards>,
    players: Query<&Transform, (With<Player>, Without<crate::buildables::Drone>)>,
    mut drones: Query<
        (
            Entity,
            &mut crate::buildables::Drone,
            &Transform,
            &crate::life::Vitality,
            Option<&mut MedallionFlight>,
        ),
        Without<Player>,
    >,
    pickups: Query<(&crate::powerups::Pickup, &Transform), Without<crate::buildables::Drone>>,
    medallions: Query<(Entity, &Medallion)>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
) {
    if state.delivered {
        return;
    }
    for (entity, mut drone, pose, health, flight) in &mut drones {
        let Some(mut flight) = flight else {
            let Ok(player) = players.get(drone.owner) else {
                continue;
            };
            if health.state() != crate::life::LifeState::ActorAlive
                || !drone.can_collect_medallion()
                || pickups.iter().any(|(pickup, pose)| {
                    pickup.remaining > 0.
                        && pose.translation.distance_squared(player.translation) < 12.7_f32.powi(2)
                })
            {
                continue;
            }
            let leg = if state.seals.iter().all(|found| *found) {
                MedallionLeg::Deliver
            } else {
                let Some(index) = MEDALLIONS
                    .iter()
                    .enumerate()
                    .filter(|(index, _)| !state.seals[*index])
                    .filter(|(_, position)| {
                        player
                            .translation
                            .distance_squared(Vec3::from_array(**position))
                            < 12.7_f32.powi(2)
                    })
                    .min_by(|a, b| {
                        player
                            .translation
                            .distance_squared(Vec3::from_array(*a.1))
                            .total_cmp(&player.translation.distance_squared(Vec3::from_array(*b.1)))
                    })
                    .map(|(index, _)| index)
                else {
                    continue;
                };
                MedallionLeg::Approach(index)
            };
            let flight = MedallionFlight { leg, wait: 0. };
            drone.quest_goal = Some(flight.goal());
            commands.entity(entity).insert(flight);
            continue;
        };
        if !flight.owns_goal(drone.quest_goal)
            || drone.returning
            || health.state() != crate::life::LifeState::ActorAlive
        {
            if flight.owns_goal(drone.quest_goal) {
                drone.quest_goal = None;
            }
            commands.entity(entity).remove::<MedallionFlight>();
            continue;
        }
        let goal = flight.goal();
        if pose.translation.distance(goal) >= 0.1016 {
            flight.wait = 0.;
            continue;
        }
        match flight.leg {
            MedallionLeg::Approach(index) => {
                flight.leg = MedallionLeg::Collect(index);
                drone.quest_goal = Some(flight.goal());
            }
            MedallionLeg::Depart(_) => {
                drone.quest_goal = None;
                commands.entity(entity).remove::<MedallionFlight>();
            }
            MedallionLeg::Collect(index) => {
                flight.wait += time.delta_secs();
                if flight.wait < 1. {
                    continue;
                }
                state.seals[index] = true;
                for (medallion_entity, medallion) in &medallions {
                    if medallion.0 == index {
                        commands.entity(medallion_entity).despawn();
                    }
                }
                crate::native_fx::emit(
                    &mut commands,
                    "weapon/zmb_staff/fx_zmb_staff_charge",
                    Transform::from_translation(Vec3::from_array(MEDALLIONS[index])),
                );
                crate::audio::emit(
                    &mut commands,
                    "zmb_medallion_pickup",
                    crate::audio::SoundSource::World(goal),
                );
                let count = state.seals.iter().filter(|found| **found).count();
                crate::audio::emit(
                    &mut commands,
                    format!("vox_maxi_drone_pickups_{}", count - 1),
                    crate::audio::SoundSource::World(goal),
                );
                if count == 4 {
                    crate::audio::emit(
                        &mut commands,
                        "vox_maxi_drone_pickups_4",
                        crate::audio::SoundSource::World(goal),
                    );
                }
                flight.leg = MedallionLeg::Depart(index);
                flight.wait = 0.;
                drone.quest_goal = Some(flight.goal());
            }
            MedallionLeg::Deliver => {
                flight.wait += time.delta_secs();
                if flight.wait < 1. {
                    continue;
                }
                state.delivered = true;
                drone.quest_goal = None;
                commands.entity(entity).remove::<MedallionFlight>();
                crate::native_fx::emit(
                    &mut commands,
                    "weapon/zmb_staff/fx_zmb_staff_charge",
                    Transform::from_translation(Vec3::from_array(REWARD)),
                );
                crate::audio::emit(
                    &mut commands,
                    "zmb_perks_packa_ready",
                    crate::audio::SoundSource::World(goal),
                );
                crate::audio::emit(
                    &mut commands,
                    "mus_side_stinger_4",
                    crate::audio::SoundSource::World(goal),
                );
                let weapon = game
                    .content
                    .weapons
                    .iter()
                    .find(|weapon| weapon.id.0 == "weapon.mg08_upgraded_zm")
                    .expect("Origins Magna Collider weapon");
                let scene = game
                    .content
                    .presentations
                    .iter()
                    .find(|presentation| Some(&presentation.id) == weapon.pickup.as_ref())
                    .and_then(|presentation| presentation.scene.as_ref())
                    .expect("Origins Magna Collider pickup model");
                let reward = commands
                    .spawn((
                        SessionEntity,
                        Reward,
                        crate::presentation::camo::PackCamo,
                        WorldAssetRoot(server.load(scene.clone())),
                        Transform::from_translation(Vec3::from_array(REWARD))
                            .with_rotation(Quat::from_rotation_y(90_f32.to_radians())),
                        Visibility::Inherited,
                    ))
                    .id();
                crate::native_fx::attach(
                    &mut commands,
                    "maps/zombie_tomb/fx_tomb_elem_reveal_glow",
                    reward,
                    Transform::IDENTITY,
                );
            }
        }
    }
}
fn select_interaction(
    search: Res<crate::interactions::InteractionSearch>,
    spatial: SpatialQuery,
    rewards: Query<(Entity, &Transform), With<Reward>>,
) {
    for (entity, pose) in &rewards {
        if let Some(score) = search.visible(&spatial, pose.translation, 2.54, 0.8, 0.1) {
            search.offer(entity, score, false);
        }
    }
}

pub(crate) fn collect(
    mut commands: Commands,
    input: Res<crate::input::GameInput>,
    settings: Res<crate::input::ControlSettings>,
    mut state: ResMut<SideRewards>,
    mut focus: ResMut<crate::interactions::InteractionFocus>,
    game: Res<GameDefinition>,
    rewards: Query<(Entity, &Transform), With<Reward>>,
    mut players: Query<
        (
            Entity,
            &Player,
            &Transform,
            &crate::life::Vitality,
            &mut crate::weapons::WeaponInventory,
            Has<crate::perks::PerkDrinking>,
            Option<&crate::actions::HandReservation>,
        ),
        Without<Reward>,
    >,
) {
    let Ok((_, _, _, health, mut inventory, drinking, reservation)) =
        players.single_mut()
    else {
        return;
    };
    if health.state() != crate::life::LifeState::Standing {
        return;
    }
    let Some((entity, _)) = focus.target.and_then(|e| rewards.get(e).ok()) else {
        return;
    };
    focus.prompt = format!(
        "Press {} to take Magna Collider",
        settings.label(crate::input::Action::Interact)
    );
    if input.use_held
        && !drinking
        && reservation.is_none()
        && inventory.action == crate::weapons::WeaponAction::Ready
        && inventory.active().is_some()
        && let Some(weapon) = game
            .content
            .weapons
            .iter()
            .find(|w| w.id.0 == "weapon.mg08_upgraded_zm")
    {
        if inventory.owned().any(|(_, w)| w.definition == weapon.id)
            || inventory.receive(weapon).is_ok()
        {
            inventory.fill_received(weapon);
            commands.entity(entity).despawn();
            state.magna_collected = true;
            focus.accepted += 1;
        }
    }
}
