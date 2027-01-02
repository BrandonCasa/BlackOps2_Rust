//! Salvage on opposite sides of the station feeds two bow workbenches.
//! The bench retains the recipe. Its machine gets one charge per round.
mod models;
#[cfg(test)]
mod tests;

use super::wings;
use crate::{
    GameState,
    combat_effects::{Wounds, knockdown},
    damage::{DamageQueue, Impact, ImpactSource},
    environment::{self, SceneSensors},
    gameplay::{GameStep, Session, SessionEntity, Zombie},
    hud::native::{NativeText, SafeAnchor, rect},
    input::{Action, ControlSettings, GameInput},
    life::{LifeState, Vitality},
    maps::{Activated, UseMap, UseSite, sound},
    origins::DamageCategory,
    player::Player,
    session::SessionSetup,
    weapons::HitRegion,
};
use avian3d::prelude::{Collider, SpatialQuery, SpatialQueryFilter};
use bevy::prelude::*;

const DURATION: f32 = 18.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Shaker,
    Lifeline,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Shaker => "Deck Shaker",
            Self::Lifeline => "Lifeline",
        }
    }

    fn action(self) -> Action {
        match self {
            Self::Shaker => Action::Buildable,
            Self::Lifeline => Action::Drone,
        }
    }

    fn parts(self) -> [&'static str; 3] {
        match self {
            Self::Shaker => ["flywheel", "hammer", "inductor"],
            Self::Lifeline => ["manifold", "oxygen tank", "regulator"],
        }
    }

    fn radius(self) -> f32 {
        match self {
            Self::Shaker => 5.,
            Self::Lifeline => 4.,
        }
    }

    fn period(self) -> f32 {
        match self {
            Self::Shaker => 2.,
            Self::Lifeline => 0.5,
        }
    }
}

#[derive(Component)]
struct Part {
    bench: Entity,
    index: usize,
}

#[derive(Component)]
pub(super) struct Bench {
    kind: Kind,
    parts: u8,
    pub(super) built: bool,
    deployed_round: Option<u32>,
    blocked: f32,
}

impl Bench {
    fn next_location(&self) -> &'static str {
        match (self.kind, self.parts.trailing_ones()) {
            (_, 0) => "Uplink rail",
            (Kind::Shaker, 1) => "Theatre stern",
            (Kind::Lifeline, 1) => "Ward stern",
            (Kind::Shaker, _) => "Theatre rear rail",
            (Kind::Lifeline, _) => "Ward rear rail",
        }
    }

    fn update_prompt(&self, site: &mut UseSite) {
        let name = self.kind.name();
        if self.built {
            site.hint(format!("{name}   /   One deployment per round"));
        } else if self.parts == 7 {
            let effect = match self.kind {
                Kind::Shaker => "repel zombies",
                Kind::Lifeline => "restore health",
            };
            site.prompt(format!("build {name} to {effect}"), 0.7);
        } else {
            let index = self.parts.trailing_ones() as usize;
            let part = self.kind.parts()[index];
            let location = self.next_location();
            site.hint(format!("{name}   /   Find {part} at {location}"));
        }
    }
}

#[derive(Component)]
struct Device(Kind);

#[derive(Component, Default)]
struct Running {
    elapsed: f32,
    next: f32,
    pulses: u32,
    hits: u32,
    healed: u32,
}

pub(super) fn install(app: &mut App) {
    app.add_systems(
        OnEnter(GameState::StartingSession),
        setup.in_set(SessionSetup::World),
    )
    .add_systems(
        FixedUpdate,
        (
            assemble.in_set(UseMap),
            deploy.in_set(GameStep::EnemyIntent),
            pulse.in_set(GameStep::Combat),
        )
            .run_if(in_state(GameState::Playing)),
    )
    .add_systems(Update, readout.run_if(in_state(GameState::Playing)));
    if app.get_sub_app(bevy::render::RenderApp).is_some() {
        bevy::asset::embedded_asset!(app, "art/deck_shaker_bench.glb");
        models::install(app);
    }
}

fn setup(mut commands: Commands) {
    for (kind, side) in [(Kind::Shaker, -1.), (Kind::Lifeline, 1.)] {
        let bench = Bench {
            kind,
            parts: 0,
            built: false,
            deployed_round: None,
            blocked: 0.,
        };
        let mut site = UseSite::new("");
        bench.update_prompt(&mut site);
        let bench = commands
            .spawn((
                SessionEntity,
                bench,
                site,
                Transform::from_xyz(side * 15., 1.24, -19.4),
                Visibility::Inherited,
            ))
            .id();
        // The worktop stops players without blocking the use point above it.
        commands.spawn((
            SessionEntity,
            crate::assets::WorldCollider,
            crate::assets::WorldContents(1),
            crate::assets::world_collision_layers(1),
            crate::movement::physics::SurfaceFlags(13 << 20),
            avian3d::prelude::RigidBody::Static,
            Collider::cuboid(1.96, 0.97, 0.73),
            Transform::from_xyz(side * 15., 0.485, -19.53),
        ));
        for (index, (x, z, normal)) in [
            (4.6, -19.54, Vec3::Z),
            (31., 19.54, Vec3::NEG_Z),
            (53.59, -11.8, Vec3::X * -side),
        ]
        .into_iter()
        .enumerate()
        {
            let mut site = UseSite::new("");
            site.prompt(
                format!("collect {}  /  {}", kind.parts()[index], kind.name()),
                0.23,
            );
            commands.spawn((
                SessionEntity,
                Part { bench, index },
                site,
                Transform::from_xyz(x * side, wings::floor(x * side) + 1.27, z)
                    .with_rotation(Quat::from_rotation_y(normal.x.atan2(normal.z))),
                Visibility::Inherited,
            ));
        }
        commands.spawn((
            SessionEntity,
            Device(kind),
            Transform::IDENTITY,
            Visibility::Hidden,
        ));
    }
}

fn assemble(
    mut commands: Commands,
    mut events: MessageReader<Activated>,
    parts: Query<(&Part, &Transform)>,
    mut benches: Query<(&mut Bench, &mut UseSite, &Transform)>,
) {
    for &Activated(id) in events.read() {
        if let Ok((part, pose)) = parts.get(id) {
            let Ok((mut bench, mut site, _)) = benches.get_mut(part.bench) else {
                continue;
            };
            let bit = 1 << part.index;
            if bench.parts & bit != 0 {
                continue;
            }
            bench.parts |= bit;
            bench.update_prompt(&mut site);
            sound(&mut commands, "zmb_buildable_pickup", pose.translation);
            commands.entity(id).despawn();
        } else if let Ok((mut bench, mut site, pose)) = benches.get_mut(id)
            && !bench.built
            && bench.parts == 7
        {
            bench.built = true;
            bench.update_prompt(&mut site);
            sound(&mut commands, "zmb_buildable_complete", pose.translation);
            crate::native_fx::emit(
                &mut commands,
                "maps/zombie_tomb/fx_tomb_mech_dmg_sparks_os3",
                Transform::from_translation(pose.translation)
                    .with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)),
            );
        }
    }
}

// Reject placements through a wall, on a prop, on an incline or half over
// the gallery lip. A rejected placement never consumes this round's charge.
fn placement(
    player: &Player,
    pose: &Transform,
    spatial: &SpatialQuery,
    filter: &SpatialQueryFilter,
) -> Option<Transform> {
    if !player.grounded {
        return None;
    }
    let rotation = Quat::from_rotation_y(player.yaw);
    let feet = pose.translation - Vec3::Y * (player.height * 0.5);
    let ahead = feet + rotation * Vec3::NEG_Z * 1.35;
    let mut base = ahead;
    for offset in [Vec3::ZERO, Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z] {
        let start = ahead + Vec3::Y * 0.5 + offset * 0.32;
        let hit = spatial.cast_ray(start, Dir3::NEG_Y, 0.94, true, filter)?;
        let floor = start.y - hit.distance;
        if hit.normal.y < 0.99 || (floor - base.y).abs() > 0.07 {
            return None;
        }
        if offset == Vec3::ZERO {
            base.y = floor;
        }
    }
    let center = base + Vec3::Y * 0.48;
    let eye = player.eye(pose);
    let (ray, length) = Dir3::new_and_length(center - eye).ok()?;
    if spatial.cast_ray(eye, ray, length, true, filter).is_some()
        || !environment::is_clear(
            spatial,
            &Collider::cuboid(0.74, 0.9, 0.74),
            center,
            rotation,
            filter,
        )
    {
        return None;
    }
    Some(Transform::from_translation(base).with_rotation(rotation))
}

fn deploy(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    input: Res<GameInput>,
    session: Res<Session>,
    players: Query<
        (Entity, &Player, &Transform, &Vitality),
        Without<crate::actions::HandReservation>,
    >,
    spatial: SpatialQuery,
    sensors: SceneSensors,
    mut benches: Query<&mut Bench>,
    devices: Query<(Entity, &Device, &Transform, Has<Running>)>,
) {
    for mut bench in &mut benches {
        if bench.blocked > 0. {
            bench.blocked = (bench.blocked - time.delta_secs()).max(0.);
        }
        let pressed = match bench.kind {
            Kind::Shaker => input.buildable,
            Kind::Lifeline => input.drone && !input.buildable,
        };
        if !pressed || !bench.built || bench.deployed_round == Some(session.round) {
            continue;
        }
        let Ok((owner, player, pose, life)) = players.single() else {
            continue;
        };
        if life.state() != LifeState::Standing {
            continue;
        }
        let Some((entity, _, _, false)) = devices.iter().find(|(_, d, ..)| d.0 == bench.kind)
        else {
            continue;
        };
        let filter = environment::player_solids(std::iter::once(owner).chain(&sensors));
        let Some(place) = placement(player, pose, &spatial, &filter).filter(|p| {
            !devices.iter().any(|(_, _, t, active)| {
                active && p.translation.distance_squared(t.translation) < 0.81
            })
        }) else {
            bench.blocked = 1.6;
            continue;
        };
        bench.deployed_round = Some(session.round);
        bench.blocked = 0.;
        sound(&mut commands, "wpn_riotshield_plant", place.translation);
        commands
            .entity(entity)
            .insert((place, Running::default(), Visibility::Inherited));
    }
}

fn pulse(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    session: Res<Session>,
    spatial: SpatialQuery,
    mut devices: Query<(Entity, &Device, &Transform, &mut Running)>,
    mut players: Query<(Entity, &Transform, &mut Vitality), With<Player>>,
    mut zombies: Query<(Entity, &Transform, &Vitality, &mut Zombie, &mut Wounds), Without<Player>>,
    actors: Query<(), With<Zombie>>,
    mut damage: ResMut<DamageQueue>,
) {
    let Ok((owner, player, mut life)) = players.single_mut() else {
        return;
    };
    for (entity, device, pose, mut run) in &mut devices {
        let origin = pose.translation + Vec3::Y * 0.45;
        if run.elapsed >= DURATION {
            commands
                .entity(entity)
                .remove::<Running>()
                .insert(Visibility::Hidden);
            sound(&mut commands, "zmb_buildable_inv_out", origin);
            continue;
        }
        let due = run.elapsed >= run.next;
        run.elapsed += time.delta_secs();
        if !due {
            continue;
        }
        run.next += device.0.period();
        run.pulses += 1;
        let reaches = |target, point: Vec3| {
            let delta = point - origin;
            delta.length_squared() <= device.0.radius().powi(2)
                && !crate::equipment::blast_blocked(&spatial, origin, delta, owner, target, |e| {
                    actors.contains(e)
                })
        };
        match device.0 {
            Kind::Shaker => {
                sound(&mut commands, "wpn_airstaff_proj_impact", origin);
                crate::actions::Rumble::explosion(&mut commands, origin, [0.09, 0.18, 5.]);
                crate::native_fx::emit(
                    &mut commands,
                    "maps/zombie_tomb/fx_tomb_robot_eject_steam",
                    Transform::from_translation(pose.translation + Vec3::Y * 0.15)
                        .with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)),
                );
                for (target, transform, vitality, mut zombie, mut wounds) in &mut zombies {
                    // Zombie transforms are at the soles. A ray to the feet
                    // can hit the deck instead of the intended target.
                    let chest = transform.translation + Vec3::Y * 0.9;
                    if vitality.state() != LifeState::ActorAlive
                        || !zombie.completed_emerging()
                        || !reaches(target, chest)
                    {
                        continue;
                    }
                    knockdown(
                        &mut wounds,
                        &mut zombie,
                        origin,
                        transform.translation,
                        0.85,
                    );
                    damage.0.push(Impact {
                        attacker: owner,
                        target,
                        point: Some(chest),
                        source: ImpactSource::Environment("trap.deck_shaker".into()),
                        category: DamageCategory::Crush,
                        region: HitRegion::None,
                        amount: 180 + 18 * session.round,
                    });
                    run.hits += 1;
                }
            }
            Kind::Lifeline => {
                if life.state() == LifeState::Standing
                    && life.current() != Some(life.maximum())
                    && reaches(owner, player.translation)
                {
                    run.healed += life.regenerate(18).expect("standing player");
                    sound(&mut commands, "evt_beacon_beep", origin);
                }
            }
        }
    }
}

#[derive(Component)]
struct Readout(Kind);

pub(crate) fn hud(parent: &mut ChildSpawnerCommands) {
    for (i, kind) in [Kind::Shaker, Kind::Lifeline].into_iter().enumerate() {
        parent
            .spawn((
                Readout(kind),
                SafeAnchor::right(986.),
                rect(986., 24. + i as f32 * 28., 270., 26.),
                BackgroundColor(Color::srgba(0.01, 0.04, 0.06, 0.78)),
                Visibility::Hidden,
                Pickable::IGNORE,
            ))
            .with_child((
                NativeText::new("", 17.).color(match kind {
                    Kind::Shaker => Color::srgb_u8(255, 192, 93),
                    Kind::Lifeline => Color::srgb_u8(104, 255, 191),
                }),
                rect(8., 3., 254., 22.),
                Pickable::IGNORE,
            ));
    }
}

fn readout(
    settings: Res<ControlSettings>,
    session: Res<Session>,
    benches: Query<Ref<Bench>>,
    devices: Query<(&Device, &Running)>,
    mut rows: Query<(&Readout, &mut Visibility, &Children)>,
    mut labels: Query<&mut NativeText>,
    mut previous: Local<[(Option<u32>, u32); 2]>,
) {
    for (row, mut visible, children) in &mut rows {
        let kind = row.0;
        let Some(bench) = benches.iter().find(|b| b.kind == kind) else {
            continue;
        };
        if bench.parts == 0 {
            visible.set_if_neq(Visibility::Hidden);
            continue;
        }
        let active = devices
            .iter()
            .find(|(d, _)| d.0 == kind)
            .map(|(_, run)| (DURATION - run.elapsed).ceil().max(0.) as u32);
        let last = &mut previous[kind as usize];
        if *last == (active, session.round)
            && !bench.is_changed()
            && !visible.is_added()
            && !settings.is_changed()
        {
            continue;
        }
        *last = (active, session.round);
        visible.set_if_neq(Visibility::Inherited);
        let Ok(mut label) = labels.get_mut(children[0]) else {
            continue;
        };
        let name = kind.name();
        label.value = if let Some(s) = active {
            format!("{name}  /  Active  {s}s")
        } else if bench.deployed_round == Some(session.round) {
            format!("{name}  /  Next round")
        } else if bench.blocked > 0. {
            format!("{name}  /  Need flat ground")
        } else if bench.built {
            format!("[{}]  Deploy {name}", settings.label(kind.action()))
        } else if bench.parts == 7 {
            format!("{name}  /  Build at bow rail")
        } else {
            format!(
                "{name}  {}/3  /  {}",
                bench.parts.count_ones(),
                bench.next_location()
            )
        };
    }
}

#[cfg(feature = "dev-tools")]
pub(crate) fn inspect(world: &mut World) -> serde_json::Value {
    use serde_json::json;
    let benches = world
        .query::<(Entity, &Bench, &UseSite, &Transform)>()
        .iter(world)
        .map(|(e, b, s, t)| {
            json!({"entity":e.to_bits(), "kind":b.kind,
            "position":t.translation.to_array(), "prompt":s.prompt, "built":b.built,
            "collected":b.parts.count_ones(), "deployed_round":b.deployed_round})
        })
        .collect::<Vec<_>>();
    let parts = world
        .query::<(Entity, &Part, &UseSite, &Transform)>()
        .iter(world)
        .map(|(e, p, s, t)| {
            json!({"entity":e.to_bits(),"kind":world.get::<Bench>(p.bench).map(|b| b.kind),
            "index":p.index,"position":t.translation.to_array(),"prompt":s.prompt})
        })
        .collect::<Vec<_>>();
    let devices = world.query::<(&Device,&Transform,&Running)>().iter(world)
        .map(|(d,t,r)| {
            json!({"kind":d.0,"position":t.translation.to_array(),
                "remaining":(DURATION-r.elapsed).max(0.),"hits":r.hits,"healed":r.healed,"pulses":r.pulses})
        }).collect::<Vec<_>>();
    json!({"benches":benches,"parts":parts,"devices":devices})
}
