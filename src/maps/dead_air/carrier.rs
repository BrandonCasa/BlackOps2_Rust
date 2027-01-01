//! Steer the storm carrier across the roofline. A detent only counts when
//! a real shot ends at the live coil, or someone works its hand crank.
use super::{
    RELAYS,
    stage::{self, Surface, rig},
};
use crate::{
    GameState,
    gameplay::{GameStep, Session, SessionEntity},
    maps::{Activated, Power, UseSite},
    native_fx::shooting::Shot,
    player::Player,
    session::SessionSetup,
};
use bevy::prelude::*;
#[cfg(feature = "renzora")]
use bevy::{light as bevy_light, pbr as bevy_pbr};
use bevy_light::PointLight;
use bevy_pbr::MeshMaterial3d;

const NAMES: [&str; 3] = ["TURBINE W", "UPLINK N", "SONAR E"];
pub(super) const CRANK: Vec3 = Vec3::new(0., 1.32, 0.34);
const HEIGHT: f32 = 5.8;

#[derive(Resource, Default)]
pub(super) struct Carrier {
    pub(super) locked: usize,
    pub(super) turns: u8,
    offsets: [u8; 3],
}

impl Carrier {
    fn detents(seed: u64) -> Self {
        // Mix independent bits of the map seed without disturbing the round RNG.
        let offsets = std::array::from_fn(|i| {
            1 + ((seed.rotate_right(i as u32 * 17) ^ (i as u64 + 1)) % 3) as u8
        });
        Self {
            locked: 0,
            turns: offsets[0],
            offsets,
        }
    }

    pub(super) fn objective(&self) -> Option<String> {
        let name = NAMES.get(self.locked)?;
        Some(format!(
            "POWER  {}/3    {}\nShoot base or crank   x{}",
            self.locked, name, self.turns
        ))
    }

    fn advance(&mut self, power: &mut Power) {
        if self.turns == 0 {
            return;
        }
        self.turns -= 1;
        if self.turns == 0 {
            power.turbines.push(RELAYS[self.locked]);
            self.locked += 1;
            if let Some(turns) = self.offsets.get(self.locked) {
                self.turns = *turns;
            } else {
                power.turbines.clear();
                power.on = true;
            }
        }
    }
}

#[derive(Component)]
struct Crank(usize);

pub(super) fn install(app: &mut App) {
    app.init_resource::<Carrier>()
        .add_systems(
            OnEnter(GameState::StartingSession),
            reset.in_set(SessionSetup::World),
        )
        .add_systems(
            FixedUpdate,
            turn.after(GameStep::Combat)
                .before(GameStep::Damage)
                .run_if(in_state(GameState::Playing)),
        );
    if app.get_sub_app(bevy::render::RenderApp).is_some() {
        app.add_systems(
            OnEnter(GameState::StartingSession),
            build.in_set(SessionSetup::World),
        )
        .add_systems(Update, steer.run_if(in_state(GameState::Playing)));
    }
}

fn reset(
    mut commands: Commands,
    session: Res<Session>,
    mut power: ResMut<Power>,
    mut carrier: ResMut<Carrier>,
) {
    *power = Power::default();
    *carrier = Carrier::detents(session.seed);
    for (i, base) in RELAYS.into_iter().enumerate() {
        let mut site = UseSite::new("Turn dish");
        refresh(&mut site, &carrier, i);
        commands.spawn((
            SessionEntity,
            Crank(i),
            Transform::from_translation(base + CRANK),
            site,
        ));
    }
}

fn refresh(site: &mut UseSite, carrier: &Carrier, i: usize) {
    if i == carrier.locked {
        site.prompt(
            format!("Crank {} dish ({} left)", NAMES[i], carrier.turns),
            0.42,
        );
    } else {
        site.enabled = false;
    }
}

fn contact(end: Vec3, base: Vec3) -> bool {
    let d = end - base;
    d.x.abs() <= 0.33 && d.z.abs() <= 0.33 && (0.12..=2.22).contains(&d.y)
}

fn turn(
    mut shots: MessageReader<Shot>,
    mut actions: MessageReader<Activated>,
    players: Query<(), With<Player>>,
    mut sites: Query<(&Crank, &mut UseSite)>,
    mut carrier: ResMut<Carrier>,
    mut power: ResMut<Power>,
) {
    let Some(base) = RELAYS.get(carrier.locked) else {
        return;
    };
    // Drain both queues even for a shotgun blast or two simultaneous players.
    let mut moved = false;
    for action in actions.read() {
        moved |= sites
            .get(action.0)
            .is_ok_and(|(crank, site)| site.enabled && crank.0 == carrier.locked);
    }
    for shot in shots.read() {
        moved |= shot.muzzle
            && players.contains(shot.owner)
            && shot.end.is_some_and(|(end, _)| contact(end, *base));
    }
    if moved {
        carrier.advance(&mut power);
        for (crank, mut site) in &mut sites {
            refresh(&mut site, &carrier, crank.0);
        }
    }
}

#[derive(Component)]
enum ArrayPart {
    Dish(usize),
    Lamp(usize),
    Beam(usize, Handle<Surface>, Handle<Surface>),
}

fn build(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<Surface>>,
) {
    let dish = meshes.add(rig::dish().build());
    let mut post = rig::Model::default();
    let h = HEIGHT - 0.22;
    for side in [-1., 1.] {
        let foot = Vec3::new(side * 0.18, 1.78, 0.);
        post.tube(foot, Vec3::Y * h, 0.036, 0x918880 | rig::Model::METAL);
        for j in 0..6 {
            let y = 2.4 + j as f32 * 0.5;
            let a = side * 0.17 * (h - y);
            post.beam(
                Vec3::new(a * 0.25, y, 0.),
                Vec3::new(-a * 0.2, y + 0.5, 0.),
                0.023,
                0x9c5139,
            );
        }
    }
    post.tube(
        Vec3::Y * 2.3,
        Vec3::Y * h,
        0.055,
        0x393f45 | rig::Model::METAL,
    );
    post.tube(Vec3::Y * (h - 0.18), Vec3::Y * (h + 0.08), 0.15, 0x895c38);
    let post = meshes.add(post.build());
    let metal = materials.add(stage::surface(Color::WHITE));
    let beam = meshes.add(Cuboid::default());
    let mut light = |emissive| {
        let mut material = stage::surface(Color::BLACK);
        material.base.emissive = emissive;
        materials.add(material)
    };
    let active = light(LinearRgba::rgb(2.6, 0.8, 0.025));
    let linked = light(LinearRgba::rgb(0.01, 0.74, 0.57));
    for (i, base) in RELAYS.into_iter().enumerate() {
        commands.spawn((
            SessionEntity,
            Mesh3d(post.clone()),
            MeshMaterial3d(metal.clone()),
            Transform::from_translation(base),
        ));
        commands.spawn((
            SessionEntity,
            ArrayPart::Dish(i),
            Mesh3d(dish.clone()),
            MeshMaterial3d(metal.clone()),
            Transform::from_translation(base + Vec3::Y * h).with_scale(Vec3::splat(0.43)),
        ));
        commands.spawn((
            SessionEntity,
            ArrayPart::Beam(i, active.clone(), linked.clone()),
            Mesh3d(beam.clone()),
            MeshMaterial3d(active.clone()),
            Transform::default(),
            Visibility::Hidden,
        ));
        commands.spawn((
            SessionEntity,
            ArrayPart::Lamp(i),
            PointLight {
                intensity: 0.,
                range: 7.,
                radius: 0.28,
                ..default()
            },
            Transform::from_translation(base + Vec3::new(0., 2.48, 0.6)),
        ));
    }
}

fn steer(
    carrier: Res<Carrier>,
    time: Res<Time>,
    mut parts: Query<(
        &ArrayPart,
        &mut Transform,
        &mut Visibility,
        Option<&mut MeshMaterial3d<Surface>>,
        Option<&mut PointLight>,
    )>,
) {
    let pulse = (time.elapsed_secs() * 4.).sin();
    for (part, mut pose, mut visibility, paint, lamp) in &mut parts {
        let &i = match part {
            ArrayPart::Dish(i) | ArrayPart::Lamp(i) | ArrayPart::Beam(i, ..) => i,
        };
        let locked = i < carrier.locked;
        let live = i == carrier.locked;
        let target = RELAYS.get(i + 1).copied().unwrap_or(Vec3::ZERO) - RELAYS[i];
        let steps = if locked {
            0
        } else if live {
            carrier.turns
        } else {
            carrier.offsets[i]
        };
        let angle = target.x.atan2(target.z) - steps as f32 * std::f32::consts::FRAC_PI_4;
        let desired = Quat::from_rotation_y(angle);
        match part {
            ArrayPart::Dish(_) => {
                let rotation = pose
                    .rotation
                    .slerp(desired, 1. - (-14. * time.delta_secs()).exp());
                if pose.rotation.dot(desired).abs() < 0.999999 {
                    pose.rotation = rotation;
                }
            }
            ArrayPart::Lamp(_) => {
                let mut l = lamp.unwrap();
                l.color = if locked {
                    Color::srgb_u8(40, 255, 215)
                } else {
                    Color::srgb_u8(255, 147, 29)
                };
                l.intensity = if locked {
                    3200.
                } else if live {
                    5200. + pulse * 1700.
                } else {
                    0.
                };
            }
            ArrayPart::Beam(_, amber, cyan) => {
                visibility.set_if_neq(if live || locked {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                });
                if !(live || locked) {
                    continue;
                }
                let mut paint = paint.unwrap();
                let handle = if locked { cyan } else { amber };
                if paint.0 != *handle {
                    paint.0 = handle.clone();
                }
                let length = if locked {
                    target.length()
                } else {
                    4.6 + pulse * 0.48
                };
                let width = if locked { 0.022 } else { 0.05 };
                pose.set_if_neq(Transform {
                    translation: RELAYS[i] + Vec3::Y * HEIGHT + desired * Vec3::Z * length * 0.5,
                    rotation: desired,
                    scale: Vec3::new(width, width, length),
                });
            }
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(crate) fn inspect(world: &mut World) -> serde_json::Value {
    let carrier = world.resource::<Carrier>();
    let power = world.resource::<Power>();
    serde_json::json!({"locked":carrier.locked, "turns":carrier.turns,
        "on":power.on, "pack":power.local(super::PACK),
        "coils":RELAYS.map(|p| (p+CRANK).to_array())})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_seed_has_a_finite_route_and_only_the_last_link_supplies_the_tower() {
        for seed in 0..512 {
            let mut carrier = Carrier::detents(seed);
            let mut power = Power::default();
            let total: u8 = carrier.offsets.iter().sum();
            assert!((3..=9).contains(&total));
            for _ in 0..total {
                assert!(!power.on && !power.local(super::super::PACK));
                assert_eq!(power.turbines.len(), carrier.locked);
                if carrier.locked > 0 {
                    assert!(power.local(super::super::PERKS[2].1));
                }
                carrier.advance(&mut power);
            }
            carrier.advance(&mut power);
            assert!(power.on && power.local(super::super::PACK));
            assert_eq!(carrier.locked, 3);
            assert!(power.turbines.is_empty());
        }
    }
    #[test]
    fn only_coil_contacts_count() {
        for point in RELAYS {
            assert!(contact(point + Vec3::new(0.3, 1.3, 0.), point));
            assert!(!contact(point + Vec3::new(0., 1.3, 0.6), point));
            assert!(!contact(point + Vec3::Y * 2.6, point));
        }
    }
}
