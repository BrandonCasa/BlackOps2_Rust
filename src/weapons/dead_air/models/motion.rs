//! Station 09 mechanisms are sampled directly from the inventory clocks.
//! No separate animation timer can drift past an interrupted reload, and a
//! replicated action can be sampled at any point without replaying a shot.
mod hands;
mod library;
#[cfg(feature = "dev-tools")]
mod review;
#[cfg(test)]
mod tests;

use super::{ActionRoot, Group, trigger};
use crate::{
    animation::{AnimationPoseModifiers, RestPose},
    assets::GameDefinition,
    origins::{WeaponDefinition, WeaponId},
    player::Player,
    presentation::Rig,
    weapons::{ShellPhase, WeaponAction, WeaponInventory, WeaponSignal},
};
use bevy::prelude::*;
pub(crate) use hands::bend as bend_arm;
use std::f32::consts::TAU;

pub(super) fn install(app: &mut App) {
    app.add_observer(hands::bind)
        .add_systems(PostUpdate, animate.in_set(AnimationPoseModifiers));
    #[cfg(feature = "dev-tools")]
    review::install(app);
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect_hands(world: &World, weapon: &WeaponId) -> serde_json::Value {
    world
        .try_query::<(&Rig, &hands::Arms)>()
        .and_then(|mut rigs| {
            rigs.iter(world)
                .find_map(|(rig, arms)| (&rig.weapon == weapon).then(|| arms.inspect(world)))
        })
        .unwrap_or(serde_json::Value::Null)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Mechanism {
    Riptide,
    Cutlass,
    Morse,
    Harpoon,
    Corona,
    Siren,
    Relay,
    Undertow,
}

use Mechanism::*;

pub(super) fn grip_points(id: &WeaponId) -> (Vec3, Vec3) {
    let kind = Mechanism::of(id).expect("Station 09 mechanism");
    (kind.grips()[0], kind.trigger())
}

impl Mechanism {
    pub(crate) fn of(id: &WeaponId) -> Option<Self> {
        use crate::weapons::dead_air::*;
        Some(match id.0.as_str() {
            RIPTIDE | WHITEWATER => Riptide,
            CUTLASS | BROADSIDE => Cutlass,
            MORSE | MAYDAY => Morse,
            HARPOON | LEVIATHAN => Harpoon,
            CORONA | SOLAR_FLARE => Corona,
            SIREN | LAST_BROADCAST => Siren,
            RELAY | NINE_LIVES => Relay,
            UNDERTOW | MAELSTROM => Undertow,
            _ => return None,
        })
    }

    // Millimetres in the assembly frame, +X down the bore, +Y up, +Z right.
    fn grips(self) -> [Vec3; 2] {
        match self {
            Riptide => [Vec3::new(-312., -80., 0.), Vec3::new(-118., -36., 0.)],
            Cutlass => [Vec3::new(-680., -83., 0.), Vec3::new(-230., -41., 0.)],
            Morse => [Vec3::new(-620., -100., 0.), Vec3::new(-196., -51., 0.)],
            Harpoon => [Vec3::new(-948., -82., 0.), Vec3::new(-535., -54., 0.)],
            Corona => [Vec3::new(-326., -84., 0.), Vec3::new(-304., -97., -18.)],
            Siren => [Vec3::new(-776., -95., 0.), Vec3::new(-487., -95., 0.)],
            Relay => [Vec3::new(-759., -123., 0.), Vec3::new(-185., -77., 0.)],
            Undertow => [Vec3::new(-410., -74., 0.), Vec3::new(-114., -50., 0.)],
        }
    }

    fn trigger(self) -> Vec3 {
        let (x, y) = match self {
            Riptide => (-276., -31.),
            Cutlass => (-624., -45.),
            Morse => (-568., -59.),
            Harpoon => (-894., -36.),
            Corona => (-286., -47.),
            Siren => (-728., -43.),
            Relay => (-708., -70.),
            Undertow => (-371., -45.),
        };
        Vec3::new(x, y, 0.)
    }

    // Seconds from ignition through the final recovery key.
    fn recovery(self) -> f32 {
        match self {
            Riptide => 0.1584,
            Cutlass => 0.4176,
            Morse => 0.1944,
            Harpoon => 0.4896,
            Corona => 0.4464,
            Siren => 0.6192,
            Relay => 0.3456,
            Undertow => 0.6048,
        }
    }
}

fn ease(t: f32) -> f32 {
    let x = t.clamp(0., 1.);
    x * x * (3. - 2. * x)
}

fn ramp(t: f32, start: f32, end: f32) -> f32 {
    ease((t - start) / (end - start))
}

fn hold(t: f32, a: f32, b: f32, c: f32, d: f32) -> f32 {
    ramp(t, a, b) * (1. - ramp(t, c, d))
}

// Pivot about a physical pin in the common model frame. Every part is a
// sibling of the receiver; its vertices are already in their seated position.
fn hinged(pin: Vec3, rotation: Quat, travel: Vec3) -> Transform {
    Transform::from_translation(pin - rotation * pin + travel).with_rotation(rotation)
}

fn angle(x: f32, y: f32, z: f32) -> Quat {
    Quat::from_euler(
        EulerRot::XYZ,
        x.to_radians(),
        y.to_radians(),
        z.to_radians(),
    )
}

#[derive(Debug, Clone, Copy, Default)]
#[cfg_attr(feature = "dev-tools", derive(serde::Serialize, serde::Deserialize))]
struct Loading {
    // 0..1 for the full magazine cycle. A shell reload has a continuous
    // opening/closing envelope and a separate clock for each inserted round.
    open: f32,
    feed: f32,
    shell: Option<f32>,
    closing: f32,
}

impl Loading {
    fn sample(inventory: &WeaponInventory, def: &WeaponDefinition) -> Self {
        let Some((duration, remaining)) = inventory.reload_timing(def) else {
            return default();
        };
        let t = (1. - remaining / duration).clamp(0., 1.);
        let m = &def.mechanics;
        match inventory.action {
            WeaponAction::Reloading { empty, .. } => {
                // Match the actual transfer event where one exists. Leave
                // room on the action tail for the latch and the returning hand.
                let transfer = def.reload_transfer(empty, duration);
                let at = if transfer < duration {
                    transfer / duration
                } else {
                    // With no ammo marker the gesture finishes before the
                    // first fire-ready tick, including the charging stroke.
                    0.74
                };
                let feed = if t < at {
                    0.75 * t / at
                } else {
                    0.75 + 0.25 * (t - at) / (1. - at)
                };
                Self {
                    open: hold(t, 0., 0.21, 0.8, 1.),
                    feed,
                    closing: ramp(t, 0.73, 1.),
                    ..default()
                }
            }
            WeaponAction::ShellReload { phase, .. } => {
                let (open, at, closing) = match phase {
                    ShellPhase::Start => (ramp(t, 0., 0.38), m.reload_start_insert, 0.),
                    ShellPhase::Loop => (1., m.shell_seconds.min(duration), 0.),
                    ShellPhase::End => (1. - ramp(t, 0.24, 1.), f32::INFINITY, t),
                };
                let shell = (at <= duration).then(|| {
                    let transfer = (at / duration).clamp(0.22, 0.95);
                    let ready = if phase == ShellPhase::Start {
                        0.28 * transfer
                    } else {
                        0.
                    };
                    if t < transfer {
                        0.7 * (t - ready).max(0.) / (transfer - ready)
                    } else {
                        0.7 + 0.3 * (t - transfer) / (1. - transfer)
                    }
                });
                Self {
                    open,
                    feed: 0.,
                    shell,
                    closing,
                }
            }
            _ => default(),
        }
    }
}

#[derive(Default, Clone, Copy)]
#[cfg_attr(feature = "dev-tools", derive(serde::Serialize, serde::Deserialize))]
struct Frame {
    clock: f32,
    speed: f32,
    sprint: f32,
    ads: f32,
    lowered: f32,
    strike: f32,
    shot: f32,
    dry: f32,
    cycle: Option<f32>,
    spent: u32,
    packed: bool,
    load: Loading,
}

impl Frame {
    fn manual_cycle(self, kind: Mechanism) -> Option<f32> {
        let (start, end) = match kind {
            Cutlass => (0.045, 0.49),
            Harpoon => (0.046, 0.75),
            Undertow => (0.12, 0.91),
            _ => return None,
        };
        self.cycle
            .or_else(|| (self.shot < end).then(|| ((self.shot - start) / (end - start)).max(0.)))
    }

    fn sample(
        inventory: &WeaponInventory,
        def: &WeaponDefinition,
        player: Option<&Player>,
        clock: f32,
    ) -> Self {
        let progress = inventory
            .presentation_timing(def, def)
            .map_or(0., |(duration, remaining)| {
                (1. - remaining / duration).clamp(0., 1.)
            });
        // The Blender take carries its own acceleration and settle. Feed the
        // inventory's playhead directly to preserve its authored contact times.
        let lowered = match inventory.action {
            WeaponAction::Equipping { .. } => 1. - progress,
            WeaponAction::Unequipping { .. } => progress,
            _ => 0.,
        };
        let strike = if matches!(inventory.action, WeaponAction::Melee { .. }) {
            progress
        } else {
            0.
        };
        let cycle = match inventory.signal {
            WeaponSignal::Rechamber => Some(progress),
            WeaponSignal::Fire if def.mechanics.rechamber.is_some() => Some(0.),
            _ => None,
        };
        let spent = inventory
            .active()
            .map_or(0, |held| def.magazine.saturating_sub(held.magazine));
        let speed = player.map_or(0., |p| p.velocity.xz().length());
        Self {
            clock,
            speed: (speed / 4.8).min(1.),
            sprint: ramp(speed, 4.9, 6.9),
            ads: inventory.ads,
            lowered,
            strike,
            shot: inventory.hand_shot_elapsed(false).unwrap_or(10.),
            dry: if inventory.signal == WeaponSignal::DryFire {
                (inventory.cooldown / 0.18).clamp(0., 1.)
            } else {
                0.
            },
            cycle,
            spent,
            packed: def.id.0.ends_with("_upgraded_zm"),
            load: Loading::sample(inventory, def),
        }
    }
}

// The audio pass detects marker crossings on the same normalized clocks.
// Returning None per inactive channel prevents a canceled reload from
// producing a spurious magazine seating or handle sound.
#[derive(Default, Clone, Copy, Debug)]
pub(crate) struct Foley {
    pub feed: Option<f32>,
    pub shell: Option<f32>,
    pub cycle: Option<f32>,
    pub raise: Option<f32>,
    pub lower: Option<f32>,
    pub closing: Option<f32>,
    pub dry: bool,
}

pub(crate) fn foley(inventory: &WeaponInventory, def: &WeaponDefinition) -> Option<Foley> {
    let kind = Mechanism::of(&def.id)?;
    let frame = Frame::sample(inventory, def, None, 0.);
    let action = inventory.action;
    Some(Foley {
        feed: matches!(action, WeaponAction::Reloading { .. }).then_some(frame.load.feed),
        shell: frame.load.shell,
        cycle: frame.manual_cycle(kind),
        raise: matches!(action, WeaponAction::Equipping { .. }).then_some(1. - frame.lowered),
        lower: matches!(action, WeaponAction::Unequipping { .. }).then_some(frame.lowered),
        closing: matches!(
            action,
            WeaponAction::ShellReload {
                phase: ShellPhase::End,
                ..
            }
        )
        .then_some(frame.load.closing),
        dry: inventory.signal == WeaponSignal::DryFire,
    })
}

#[derive(Clone, Copy, Default)]
struct Hand {
    travel: Vec3,
    rotation: Quat,
}

#[derive(Default)]
pub(crate) struct Motion {
    root: Transform,
    trigger: Transform,
    bolt: Transform,
    feed: Transform,
    feed_phase: f32,
    piston: Transform,
    pump: Transform,
    rotor: Transform,
    catch: Transform,
    lever: Transform,
    sight: Transform,
    hammer: Transform,
    hands: [Hand; 2],
    elbows: [Vec3; 2],
    fingers: [f32; 10],
    pull: f32,
}

pub(crate) fn remote(
    inventory: &WeaponInventory,
    def: &WeaponDefinition,
    player: &Player,
    clock: f32,
) -> Option<Motion> {
    Some(Motion::sample(
        Mechanism::of(&def.id)?,
        Frame::sample(inventory, def, Some(player), clock),
    ))
}

impl Motion {
    pub(crate) fn root(&self) -> Transform {
        self.root
    }

    /// Palm target in the already animated gun's millimetre frame.
    pub(crate) fn support(&self, id: &WeaponId) -> Vec3 {
        Mechanism::of(id).expect("Dead Air carrying").grips()[1] + self.hands[1].travel
    }

    pub(crate) fn part(&self, group: Group) -> Transform {
        match group {
            Group::Body => Transform::IDENTITY,
            Group::Trigger => self.trigger,
            Group::Bolt => self.bolt,
            Group::Magazine | Group::Cell | Group::Cylinder => self.feed,
            Group::Pump => self.pump,
            Group::Rotor => self.rotor,
            Group::Sight => self.sight,
            Group::Hammer => self.hammer,
            Group::Lever => self.lever,
            Group::Catch => self.catch,
            Group::Barrel => self.piston,
        }
    }

    fn sample(kind: Mechanism, frame: Frame) -> Self {
        use library::Take::{Cycle, Insert, Load};
        let [grip, support] = kind.grips();
        let shot = frame.shot;
        let load = frame.load;
        let recoil_phase = shot / kind.recovery();
        let mut pose = library::Pose::body(kind, frame, recoil_phase);

        // Shell-fed weapons hold their service stance between inserts. The
        // thumbs and feedway have their own repeating take, driven by the
        // inventory's ammo-transfer marker rather than time since the reload.
        let shells = matches!(kind, Cutlass | Corona | Undertow)
            && (load.shell.is_some() || (load.open > 0. && load.feed == 0.));
        let gate = load.open * (1. - ramp(load.closing, 0., 0.49));
        let mut exchange = library::Pose::default();
        if shells {
            let mut hold = Load.sample(kind, 0.275);
            if kind == Undertow {
                hold.palms[1] = Vec3::ZERO;
                hold.wrists[1] = Vec3::ZERO;
                hold.digits[5..].copy_from_slice(&[13., -22., -21., -18., -16.]);
            }
            pose.layer(hold, load.open);
        } else if load.feed > 0. {
            exchange = Load.sample(kind, load.feed);
            pose.layer(exchange, 1.);
        }
        let insert = load
            .shell
            .map_or_else(library::Pose::default, |t| Insert.sample(kind, t));
        if load.shell.is_some() {
            pose.layer(insert, gate);
        }

        let cycle = frame
            .manual_cycle(kind)
            .or_else(|| {
                (load.closing > 0. && matches!(kind, Cutlass | Undertow)).then_some(load.closing)
            })
            .map_or_else(library::Pose::default, |t| Cycle.sample(kind, t));
        pose.layer(cycle, 1.);
        let rotation = |v: Vec3| angle(v.x, v.y, v.z);
        let mut v = Motion {
            root: hinged(grip, rotation(pose.angles), pose.travel),
            feed_phase: load.feed,
            pull: pose.pull,
            elbows: pose.elbows,
            fingers: pose.digits,
            hands: std::array::from_fn(|side| Hand {
                travel: pose.palms[side],
                rotation: rotation(pose.wrists[side]),
            }),
            ..default()
        };
        v.trigger = hinged(kind.trigger(), angle(0., 0., -17. * v.pull), Vec3::ZERO);

        // Pin rotations and spring travel are mechanical constraints. Both
        // views apply them on the same frame as the authored hand motion.
        let latch = exchange.latch.x;
        let rack = exchange.actuator.x;
        let index = frame.spent as f32;
        let stroke = 1. - ramp(shot, 0.012, 0.084);
        let recoil = 1. - ramp(recoil_phase, 0., 0.69);
        let pin = match kind {
            Riptide => Vec3::new(-351., 24., 0.),
            Morse => Vec3::new(-420., -125., 0.),
            Harpoon => Vec3::new(-764., -92., 0.),
            Siren => Vec3::new(-619., -72., 0.),
            Relay => Vec3::new(-367., -117., 0.),
            Undertow => Vec3::new(-554., -15., -28.),
            Cutlass => Vec3::new(-516., -44., 0.),
            Corona => Vec3::new(-225., -19., 0.),
        };
        v.feed = hinged(pin, rotation(exchange.tilt), exchange.feed);
        if (0.1875..=0.75).contains(&load.feed) {
            // Until the magazine has seated, the fingers own the same point
            // as the feed. A following lever key cannot pull the hand away.
            v.hands[1].travel = v.feed.transform_point(pin) - support;
        }
        match kind {
            Riptide => {
                // The support grip approaches from below. Turn the palm over
                // as it clears the rail, then clasp the upper near edge of
                // the cassette, forward of the latch. Carry the contact and
                // forearm roll in cassette space while it leaves the well.
                let clasp = hold(load.feed, 0.0625, 0.1875, 0.75, 0.9375);
                if clasp > 0. {
                    let palm = &mut v.hands[1];
                    palm.travel += v.feed.rotation * Vec3::new(27., 29., 1.) * clasp;
                    palm.rotation = palm.rotation.slerp(
                        v.feed.rotation * Quat::from_rotation_x(89_f32.to_radians()),
                        clasp,
                    );
                }
                // Duck beneath the fore-end on both the reach and return.
                let release = hold(load.feed, 0., 0.038, 0.075, 0.114)
                    + hold(load.feed, 0.895, 0.936, 0.968, 1.);
                v.hands[1].travel += Vec3::new(0., -31., -9.) * release;
                v.hands[1].travel +=
                    Vec3::new(0., 12., -30.) * hold(load.feed, 0.75, 0.776, 0.815, 0.852);
                v.catch = hinged(
                    Vec3::new(-351., 8., 0.),
                    angle(0., 0., 24. * latch),
                    Vec3::ZERO,
                );
                v.bolt.translation.x = -32. * stroke.max(rack);
                v.rotor.rotation =
                    Quat::from_rotation_x((index - (1. - ramp(shot, 0., 0.096))) * TAU / 6.);
            }
            Morse => {
                v.catch = hinged(
                    Vec3::new(-491., -44., 0.),
                    angle(0., 0., -19. * latch),
                    Vec3::ZERO,
                );
                v.bolt.translation.x = -72. * stroke.max(rack);
                v.lever = hinged(
                    Vec3::new(-388., 41., 0.),
                    angle(0., 0., -12. * stroke),
                    Vec3::ZERO,
                );
            }
            Harpoon => {
                let unlock = cycle.actuator.y.max(exchange.actuator.y);
                let slide = cycle.actuator.x.max(rack);
                let knob = Vec3::new(-874., -24., 60.);
                v.bolt = hinged(
                    Vec3::new(-846., 0., 0.),
                    angle(-54. * unlock, 0., 0.),
                    -Vec3::X * 110. * slide,
                );
                // Keep the palm on the exact rotating handle between frames.
                let reach = cycle.latch.y.max(exchange.latch.y);
                v.hands[0].travel = (v.bolt.transform_point(knob) - grip) * reach;
                v.rotor = hinged(
                    Vec3::new(-434., -29., -41.),
                    angle(0., 0., -135. * slide),
                    Vec3::ZERO,
                );
                v.sight = hinged(
                    Vec3::new(-781., 58., 0.),
                    angle(0., 0., -1.1 * recoil),
                    -Vec3::X * 4. * stroke,
                );
            }
            Cutlass | Undertow => {
                let distance = if kind == Cutlass { 94. } else { 75. };
                v.pump.translation.x = -distance * cycle.actuator.x;
                if kind == Cutlass {
                    v.bolt.translation = v.pump.translation;
                    v.catch = hinged(
                        Vec3::new(-555., -41., 0.),
                        angle(0., 0., 21. * insert.actuator.y),
                        Vec3::ZERO,
                    );
                } else {
                    v.rotor.rotation =
                        Quat::from_rotation_x(frame.clock * 0.6 + TAU * ramp(shot, 0., 0.91));
                    v.piston.translation.x = -64. * recoil;
                }
                if shells {
                    v.feed.translation = insert.feed;
                    let (seat, turn) = if kind == Cutlass {
                        (Vec3::new(-31., -2.5, -9.), 11.)
                    } else {
                        (Vec3::new(-16., -35., -26.), 31.)
                    };
                    let target = pin - support + insert.feed + seat;
                    v.hands[1].travel = v.pump.translation.lerp(target, gate);
                    if kind == Cutlass {
                        v.hands[1].travel.y -= 28. * hold(gate, 0., 0.16, 0.79, 1.);
                    }
                    let wrist = pose.wrists[1];
                    v.hands[1].rotation =
                        angle(gate * (turn + insert.wrists[1].x), wrist.y, wrist.z);
                } else if load.feed <= 0. {
                    v.hands[1].travel = v.pump.translation;
                }
            }
            Corona => {
                let detent = if frame.packed { 30. } else { 60. };
                let rotate = detent * (index - (1. - ramp(shot, 0., 0.12)));
                v.feed = hinged(pin, angle(rotate, 0., 0.), -Vec3::Z * 68. * load.open);
                let cock = hold(shot, 0.045, 0.18, 0.24, 0.39);
                v.hammer = hinged(
                    Vec3::new(-303., -12., 0.),
                    angle(0., 0., 31. * cock),
                    Vec3::ZERO,
                );
                v.piston.translation.x = -12. * stroke;
            }
            Siren => {
                v.rotor.rotation = Quat::from_rotation_x(
                    frame.clock * 0.75 + TAU * (index - ramp(shot, 0.86, 0.)),
                );
                v.piston.translation.x = -18. * recoil;
                v.bolt.translation.x = -49. * (1. - ramp(shot, 0.1, 0.45)).max(rack);
            }
            Relay => {
                v.catch = hinged(
                    Vec3::new(-367., -75., -45.),
                    angle(0., 0., -38. * latch),
                    Vec3::ZERO,
                );
                v.rotor.rotation = Quat::from_rotation_x(
                    frame.clock * 1.7 + (index - 1. + ramp(shot, 0., 0.29)) * TAU / 3.,
                );
                v.bolt.translation.x = -54. * stroke.max(rack);
                v.lever.translation.x = -90. * rack;
            }
        }
        v
    }
}

fn animate(
    game: Option<Res<GameDefinition>>,
    time: Res<Time>,
    owners: Query<(&WeaponInventory, Option<&Player>)>,
    rigs: Query<(&Rig, Option<&hands::Arms>)>,
    mut roots: Query<(&ActionRoot, &Children, &mut Transform), (Without<RestPose>, Without<Group>)>,
    mut pieces: Query<(&Group, &mut Transform), Without<RestPose>>,
    mut joints: Query<&mut Transform, With<RestPose>>,
) {
    let Some(game) = game else { return };
    for (root, children, mut transform) in &mut roots {
        let Ok((rig, _)) = rigs.get(root.rig) else {
            continue;
        };
        let Ok((inventory, player)) = owners.get(rig.owner) else {
            continue;
        };
        let Some(active) = inventory.active().filter(|w| w.definition == root.weapon) else {
            continue;
        };
        let Some(def) = game.content.weapon(&active.definition) else {
            continue;
        };
        let Some(kind) = Mechanism::of(&def.id) else {
            continue;
        };
        let pose = Motion::sample(
            kind,
            Frame::sample(inventory, def, player, time.elapsed_secs()),
        );
        transform.set_if_neq(pose.root);
        for child in children.iter() {
            if let Ok((part, mut local)) = pieces.get_mut(child) {
                local.set_if_neq(pose.part(*part));
            }
        }
        if let Some(arms) = rigs.iter().find_map(|(candidate, arms)| {
            (candidate.owner == rig.owner
                && candidate.weapon == root.weapon
                && candidate.arms
                && !candidate.left)
                .then_some(arms)
                .flatten()
        }) {
            arms.pose(&mut joints, &pose, trigger(&root.weapon), kind);
        }
    }
}
