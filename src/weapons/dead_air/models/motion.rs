//! Station 09 mechanisms are sampled directly from the inventory clocks.
//! No separate animation timer can drift past an interrupted reload, and a
//! replicated action can be sampled at any point without replaying a shot.
mod hands;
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
use std::f32::consts::TAU;

pub(super) fn install(app: &mut App) {
    app.add_observer(hands::bind)
        .add_systems(PostUpdate, animate.in_set(AnimationPoseModifiers));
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
enum Mechanism {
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
    fn of(id: &WeaponId) -> Option<Self> {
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
            Morse => [Vec3::new(-612., -92., 0.), Vec3::new(-201., -39., 0.)],
            Harpoon => [Vec3::new(-948., -82., 0.), Vec3::new(-535., -54., 0.)],
            Corona => [Vec3::new(-326., -84., 0.), Vec3::new(-304., -97., -18.)],
            Siren => [Vec3::new(-769., -65., 0.), Vec3::new(-439., -43., 0.)],
            Relay => [Vec3::new(-790., -90., 0.), Vec3::new(-419., -55., 0.)],
            Undertow => [Vec3::new(-410., -74., 0.), Vec3::new(-114., -50., 0.)],
        }
    }

    fn trigger(self) -> Vec3 {
        let (x, y) = match self {
            Riptide => (-276., -31.),
            Cutlass => (-624., -45.),
            Morse => (-572., -37.),
            Harpoon => (-894., -36.),
            Corona => (-286., -47.),
            Siren => (-729., -36.),
            Relay => (-750., -62.),
            Undertow => (-371., -45.),
        };
        Vec3::new(x, y, 0.)
    }

    // Rearward stroke, muzzle climb, recovery time, and reload cant.
    fn handling(self) -> (f32, f32, f32, f32) {
        match self {
            Riptide => (12., 1.55, 0.11, 32.),
            Cutlass => (45., 6.4, 0.29, -42.),
            Morse => (17., 2.15, 0.135, -18.),
            Harpoon => (38., 4.2, 0.34, -22.),
            Corona => (31., 11.5, 0.31, 29.),
            Siren => (53., 7.3, 0.43, -31.),
            Relay => (25., 2.9, 0.24, -37.),
            Undertow => (48., 6.8, 0.42, 34.),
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
struct Frame {
    clock: f32,
    speed: f32,
    sprint: f32,
    ads: f32,
    lowered: f32,
    strike: f32,
    shot: f32,
    cycle: Option<f32>,
    spent: u32,
    packed: bool,
    load: Loading,
}

impl Frame {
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
        let lowered = match inventory.action {
            WeaponAction::Equipping { .. } => 1. - ease(progress),
            WeaponAction::Unequipping { .. } => ease(progress),
            _ => 0.,
        };
        let strike = if matches!(inventory.action, WeaponAction::Melee { .. }) {
            hold(progress, 0., 0.28, 0.54, 1.)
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
            cycle,
            spent,
            packed: def.id.0.ends_with("_upgraded_zm"),
            load: Loading::sample(inventory, def),
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Hand {
    travel: Vec3,
    roll: f32,
    release: f32,
}

#[derive(Default)]
pub(crate) struct Motion {
    root: Transform,
    trigger: Transform,
    bolt: Transform,
    feed: Transform,
    piston: Transform,
    pump: Transform,
    rotor: Transform,
    catch: Transform,
    lever: Transform,
    sight: Transform,
    hammer: Transform,
    hands: [Hand; 2],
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
        let [grip, support] = kind.grips();
        let (stroke, rise, recovery, cant) = kind.handling();
        let t = frame.clock;
        let shot = frame.shot;
        let load = frame.load;
        let aim = frame.ads.clamp(0., 1.);
        let loose = (1. - 0.92 * aim) * (1. - load.open);
        let energy = if frame.packed { 1.1 } else { 1. };
        let recoil = (1. - ramp(shot, 0., recovery))
            - 0.115 * hold(shot, recovery * 0.67, recovery, recovery, recovery * 1.44);
        let shove = energy * recoil * (1. - 0.36 * aim);
        let walk = frame.speed * loose;
        let sprint = frame.sprint * loose;
        let breath = (t * 1.76 + rise * 0.17).sin() * loose;
        let stride = (t * 9.1).sin() * walk;
        let heel = (t * 18.2).cos() * walk;
        let dip = frame.lowered;
        let seat = hold(load.feed, 0.68, 0.752, 0.752, 0.825);
        let drop = frame.strike;
        let roll = 0.52 * breath
            + stride * 1.4
            + cant * load.open
            + dip * cant * 0.8
            + 12. * sprint
            + 19. * drop;
        let yaw = -0.75 * stride + load.open * 3. + dip * 7. - sprint * 15. + drop * 17.;
        let pitch = rise * shove * (1. - 0.35 * aim) + 0.25 * breath - 0.38 * heel
            + (4. + rise * 0.35) * load.open
            - dip * 14.
            - sprint * 9.
            - drop * 18.
            - seat * 1.7;
        let travel = Vec3::new(
            -stroke * shove - 25. * dip - 16. * load.open + 2. * heel + 39. * drop,
            1.85 * breath + 4. * heel - 145. * dip + 20. * load.open - 45. * sprint - 75. * drop
                + 4. * seat,
            4. * stride + 22. * dip - 23. * load.open - 10. * sprint,
        );
        let mut v = Motion {
            root: hinged(grip, angle(roll, yaw, pitch), travel),
            pull: 1. - ramp(shot, 0.027, 0.122),
            ..default()
        };
        v.trigger = hinged(kind.trigger(), angle(0., 0., -17. * v.pull), Vec3::ZERO);
        let latch = hold(load.feed, 0.12, 0.205, 0.675, 0.76);
        let rack = hold(load.feed, 0.765, 0.848, 0.872, 0.94);
        let index = frame.spent as f32;
        let stroke = 1. - ramp(shot, 0.012, 0.084);
        match kind {
            Riptide | Morse | Harpoon | Siren | Relay => {
                let (pin, extraction) = match kind {
                    Riptide => (Vec3::new(-351., 24., 0.), Vec3::new(0., 85., 0.)),
                    Morse => (Vec3::new(-420., -125., 0.), Vec3::new(18., -145., 0.)),
                    Harpoon => (Vec3::new(-764., -92., 0.), Vec3::new(0., -157., 0.)),
                    Siren => (Vec3::new(-619., -72., 0.), Vec3::new(0., -145., 0.)),
                    Relay => (Vec3::new(-528., -84., 0.), Vec3::new(0., -180., 0.)),
                    _ => unreachable!(),
                };
                v.exchange(pin, extraction, support, load.feed);
            }
            _ => {}
        }
        match kind {
            Riptide => {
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
                    Vec3::new(-345., 24., 0.),
                    angle(0., 0., -12. * stroke),
                    Vec3::ZERO,
                );
            }
            Harpoon => {
                let f = frame.cycle.unwrap_or_else(|| ramp(shot, 0.046, 0.75));
                let unlock =
                    hold(f, 0.065, 0.28, 0.72, 0.96).max(hold(load.feed, 0.741, 0.83, 0.89, 0.97));
                let slide = hold(f, 0.28, 0.49, 0.55, 0.72).max(rack);
                let knob = Vec3::new(-874., -24., 60.);
                v.bolt = hinged(
                    Vec3::new(-846., 0., 0.),
                    angle(-54. * unlock, 0., 0.),
                    -Vec3::X * 110. * slide,
                );
                let reach =
                    hold(f, 0., 0.17, 0.89, 1.).max(hold(load.feed, 0.706, 0.792, 0.937, 1.));
                v.hands[0] = Hand {
                    travel: (v.bolt.transform_point(knob) - grip) * reach,
                    roll: -38. * unlock,
                    release: reach,
                };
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
            Cutlass => {
                let cycle = frame.cycle.unwrap_or_else(|| ramp(shot, 0.045, 0.49));
                let drag = hold(cycle, 0.06, 0.43, 0.54, 0.92).max(hold(
                    load.closing,
                    0.05,
                    0.38,
                    0.51,
                    0.86,
                ));
                v.pump.translation.x = -94. * drag;
                v.bolt.translation = v.pump.translation;
                v.hands[1].travel = v.pump.translation;
                v.shell(
                    Vec3::new(-516., -44., 0.),
                    Vec3::new(0., -85., 0.),
                    support,
                    load,
                );
                let gate = load.shell.map_or(0., |t| hold(t, 0.14, 0.34, 0.68, 0.84));
                v.catch = hinged(
                    Vec3::new(-555., -41., 0.),
                    angle(0., 0., 21. * gate),
                    Vec3::ZERO,
                );
            }
            Corona => {
                let detent = if frame.packed { 30. } else { 60. };
                let rotate = detent * (index - (1. - ramp(shot, 0., 0.12)));
                let open = load.open;
                let pin = Vec3::new(-225., -19., 0.);
                let slide = -Vec3::Z * 68. * open;
                v.feed = hinged(pin, angle(rotate, 0., 0.), slide);
                let cock = hold(shot, 0.045, 0.18, 0.24, 0.39);
                v.hammer = hinged(
                    Vec3::new(-303., -12., 0.),
                    angle(0., 0., 31. * cock),
                    Vec3::ZERO,
                );
                v.piston.translation.x = -12. * stroke;
                let reach = load.shell.map_or(0., |t| hold(t, 0., 0.24, 0.64, 0.98));
                v.hands[1] = Hand {
                    travel: open
                        * (pin + slide - support
                            + Vec3::new(-41., -56., -34.)
                            + Vec3::new(47., 52., 19.) * reach),
                    roll: 36. * open,
                    release: open * (1. - 0.7 * reach),
                };
            }
            Siren => {
                v.rotor = hinged(
                    Vec3::new(-171., -13., 0.),
                    Quat::from_rotation_x(t * 0.75 + TAU * (index - ramp(shot, 0.86, 0.))),
                    Vec3::ZERO,
                );
                v.piston.translation.x = -18. * recoil.max(0.);
                v.bolt.translation.x = -49. * (1. - ramp(shot, 0.1, 0.45)).max(rack);
            }
            Relay => {
                v.rotor.rotation =
                    Quat::from_rotation_x(t * 1.7 + (index - 1. + ramp(shot, 0., 0.29)) * TAU / 3.);
                v.bolt.translation.x = -54. * stroke.max(rack);
                v.lever.translation.x = -90. * rack;
                let reach = hold(load.feed, 0.735, 0.792, 0.902, 0.99);
                let lever = Vec3::new(-528., 24., -66.) + v.lever.translation;
                let hand = &mut v.hands[1];
                hand.travel = hand.travel.lerp(lever - support, reach);
                hand.roll -= 44. * reach;
                hand.release = hand.release.lerp(0.1, reach);
            }
            Undertow => {
                let drag = hold(shot, 0.16, 0.44, 0.56, 0.87).max(hold(
                    load.closing,
                    0.05,
                    0.46,
                    0.55,
                    0.94,
                ));
                v.rotor.rotation = Quat::from_rotation_x(t * 0.6 + TAU * ramp(shot, 0., 0.91));
                v.piston.translation.x = -64. * recoil.max(0.);
                v.pump.translation.x = -75. * drag;
                v.hands[1].travel = v.pump.translation;
                let pin = Vec3::new(-554., -15., -28.);
                if load.shell.is_some() || load.open > 0. && load.feed == 0. {
                    v.shell(pin, -Vec3::Z * 145., support, load);
                } else if load.feed > 0. {
                    v.exchange(pin, -Vec3::Z * 145., support, load.feed);
                }
            }
        }
        v
    }

    fn exchange(&mut self, pin: Vec3, direction: Vec3, support: Vec3, feed: f32) {
        let reach = hold(feed, 0., 0.188, 0.79, 1.);
        let extract = hold(feed, 0.2, 0.375, 0.6, 0.75);
        let clear = hold(feed, 0.37, 0.474, 0.526, 0.6);
        let rotation = angle(14. * clear, -22. * clear, 4. * clear);
        let travel = direction * extract + Vec3::new(-27., -24., -160.) * clear;
        self.feed = hinged(pin, rotation, travel);
        self.hands[1] = Hand {
            travel: reach * (pin - support + travel) - Vec3::Z * 67. * 4. * reach * (1. - reach),
            roll: reach * 23. + 14. * clear,
            release: reach * (1. - extract * 0.92),
        };
    }

    fn shell(&mut self, pin: Vec3, out: Vec3, support: Vec3, load: Loading) {
        let gate = load.open * (1. - ramp(load.closing, 0., 0.49));
        let insert = load.shell.map_or(0., |t| hold(t, 0., 0.28, 0.39, 0.7));
        self.feed.translation = out * insert;
        let grip = pin - support + out * insert + Vec3::new(-16., -35., -26.);
        let hand = &mut self.hands[1];
        hand.travel = hand.travel.lerp(grip, gate);
        hand.roll = gate * 31.;
        hand.release = gate * (1. - 0.75 * insert);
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
