//! The vehicle's nine repairable side openings, windshield and door entries.
//! Actors and boards both sample the source delta tracks in vehicle space.
use super::*;
use crate::{
    actions::Rumble,
    animation::{BlendGraphHandle, ClipAssets, SceneClips},
    barriers::{Barriers, BoardState},
    enemies::{EnemyGoal, body_center},
    input::GameInput,
    interactions::InteractionFocus,
    life::{LifeState, Vitality},
    origins::{AnimationDefinition, EnemyAnimation},
    powerups::{PowerupCollected, PowerupEffects},
    solo_revive::PerkInventory,
};
use std::collections::BTreeMap;

mod boarding;

pub(super) fn install(app: &mut App) {
    app.add_systems(
        FixedUpdate,
        (
            refresh
                .after(super::riders)
                .before(crate::interactions::SelectInteraction),
            repair.in_set(UseMap),
            boarding::carry
                .in_set(GameStep::Movement)
                .after(super::drive)
                .before(crate::movement::platforms::SyncPlatforms),
            boarding::move_zombies
                .after(GameStep::Interactions)
                .before(GameStep::EnemyIntent),
        )
            .run_if(in_state(GameState::Playing)),
    )
    .add_systems(Update, animate.run_if(in_state(GameState::Playing)));
}

const SIDE: usize = 9;
const FRONT: usize = 9;
const DOORS: usize = 10;
const COUNT: usize = 12;
// Window tag origins composed with tag_body in the supplied bus skeleton.
const BIND_X: [f32; SIDE] = [
    2.87, 58.45, 114.36, 170.23, 226.06, 2.87, 114.36, 170.23, 226.06,
];

struct Opening {
    bind: Transform,
    jump: Vec3,
    approach: Vec3,
    radius: f32,
    hold: Option<Volume>,
    touching: bool,
    repair: Vec3,
    pieces: Vec<Piece>,
    wait: f32,
}
impl Opening {
    fn new(game: &GameDefinition, source: &Transform, i: usize) -> Self {
        if i >= DOORS {
            let x = if i == DOORS { 331.56 } else { 58.47 };
            let jump = inches(x, -118.9, 0.);
            return Self {
                bind: Transform::from_translation(jump)
                    .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2)),
                jump,
                approach: jump,
                radius: 32. * INCH,
                hold: None,
                touching: false,
                repair: Vec3::ZERO,
                pieces: Vec::new(),
                wait: 0.,
            };
        }
        let name = format!("tag_entry_point{}", i + 1);
        let sites = game.sites.iter().filter(|s| s.named(&name));
        let trigger = sites
            .clone()
            .find(|s| s.get("script_noteworthy") == "zombie")
            .unwrap();
        let barrier = sites
            .clone()
            .find(|s| s.class().starts_with("zbarrier_"))
            .unwrap();
        let mut hold = None;
        let mut repair = Vec3::ZERO;
        if let Some(site) = sites
            .clone()
            .find(|s| s.get("script_noteworthy") == "rebuild")
        {
            repair = local(source, site.pose.translation);
            let mut zone = Volume::new(site);
            zone.pose.translation = repair;
            zone.pose.rotation = source.rotation.inverse() * zone.pose.rotation;
            hold = Some(zone);
        }
        let (attach, jump) = if i == FRONT {
            (
                inches(385.455, -27.989, 48.35),
                inches(442.487, -24.374, 0.),
            )
        } else {
            let sign = if i < 5 { 1. } else { -1. };
            (
                inches(BIND_X[i], sign * 87., 48.35),
                inches(BIND_X[i], sign * 141.33, 0.),
            )
        };
        Self {
            bind: Transform::from_translation(attach)
                .with_rotation(source.rotation.inverse() * barrier.pose.rotation),
            jump,
            approach: local(source, trigger.pose.translation),
            radius: trigger.get("radius").parse::<f32>().unwrap() * INCH,
            hold,
            touching: false,
            repair,
            pieces: Vec::new(),
            wait: 0.,
        }
    }
    fn clear(&self) -> bool {
        self.pieces
            .iter()
            .all(|p| matches!(p.state, BoardState::Opening(_) | BoardState::Missing))
    }
    fn needs_repair(&self) -> bool {
        self.pieces.iter().any(|p| p.state == BoardState::Missing)
    }
    fn in_reach(&self, feet: Vec3) -> bool {
        self.hold.as_ref().map_or_else(
            || {
                let d = feet - self.bind.translation;
                d.xz().length_squared() <= (72. * INCH).powi(2) && d.y.abs() <= 37. * INCH
            },
            |_| self.touching,
        )
    }
}

struct Piece {
    state: BoardState,
    pull: usize,
    close: usize,
    reward: bool,
}
#[derive(Component)]
pub(super) struct Windows {
    slots: [Opening; COUNT],
    clips: BTreeMap<String, usize>,
    roof_in: f32,
    tearing: Option<Entity>,
    attached: u32,
    boarded: u32,
    pulled: u32,
    repaired: u32,
    roof: u32,
    swipes: u32,
    chasing: bool,
}
impl Windows {
    fn clip<'a>(&self, game: &'a GameDefinition, key: &str) -> &'a AnimationDefinition {
        &game.content.animations[self.clips[key]]
    }
}
#[derive(Component)]
pub(super) struct Board {
    slot: usize,
    index: usize,
}
#[derive(Component)]
pub(super) struct HandleRepair(usize);

pub(super) fn spawn(
    commands: &mut Commands,
    game: &GameDefinition,
    assets: &AssetServer,
    bus: Entity,
    source: &Transform,
) {
    let mut slots: [Opening; COUNT] = std::array::from_fn(|i| Opening::new(game, source, i));
    for (slot, opening) in slots.iter_mut().enumerate().take(SIDE) {
        let tag = format!("tag_entry_point{}", slot + 1);
        let barrier = game
            .sites
            .iter()
            .find(|s| s.named(&tag) && s.class().starts_with("zbarrier_"))
            .unwrap();
        let n = barrier.get("zbarriernumboards").parse().unwrap();
        for i in 1..=n {
            let model = barrier.get(&format!("zbarrierboardmodel{i}"));
            let index = |key: &str| {
                let clip = barrier.get(&format!("{key}{i}"));
                let id = format!("animation.{model}.{clip}");
                game.content
                    .animations
                    .iter()
                    .position(|a| a.id.0 == id)
                    .unwrap_or_else(|| panic!("missing TranZit barrier clip {id}"))
            };
            let pull = index("zbarriertearanim");
            let close = index("zbarrierboardanim");
            let pose = sample(opening.bind, &game.content.animations[close], f32::MAX);
            let id = prop(commands, game, assets, model, pose);
            commands.entity(id).insert((
                ChildOf(bus),
                Board { slot, index: i - 1 },
                SceneClips::default(),
            ));
            opening.pieces.push(Piece {
                state: BoardState::Closed,
                pull,
                close,
                reward: false,
            });
        }
        let mut site = UseSite::new("rebuild bus barrier").disabled();
        site.seconds = 1.;
        commands.spawn((
            SessionEntity,
            Transform::from_translation(source.transform_point(opening.repair)),
            HandleRepair(slot),
            site,
        ));
    }
    let mut clips = BTreeMap::new();
    for (index, clip) in game.content.animations.iter().enumerate() {
        let key = clip.id.0.rsplit('.').next().unwrap();
        if key.contains("bus_") && key.starts_with("ai_zombie_") {
            clips.entry(key.to_owned()).or_insert(index);
        }
    }
    commands.entity(bus).insert(Windows {
        slots,
        clips,
        roof_in: 0.,
        tearing: None,
        attached: 0,
        boarded: 0,
        pulled: 0,
        repaired: 0,
        roof: 0,
        swipes: 0,
        chasing: false,
    });
}

fn sample(anchor: Transform, track: &AnimationDefinition, age: f32) -> Transform {
    if let Some(root) = &track.root_motion {
        let seconds = age.min(track.seconds);
        anchor.mul_transform(
            Transform::from_translation(Vec3::from_array(root.translation_at(seconds)))
                .with_rotation(Quat::from_array(root.rotation_at(seconds))),
        )
    } else {
        anchor
    }
}

fn animate(
    game: Res<GameDefinition>,
    buses: Query<&Windows>,
    mut assets: ClipAssets,
    mut boards: Query<(
        &Board,
        &mut Transform,
        &mut Visibility,
        &mut SceneClips,
        &mut AnimationPlayer,
        &mut BlendGraphHandle,
    )>,
) {
    let Ok(w) = buses.single() else { return };
    for (board, mut pose, mut visibility, mut clips, mut player, mut graph) in &mut boards {
        let opening = &w.slots[board.slot];
        let piece = &opening.pieces[board.index];
        let (clip, age) = match piece.state {
            BoardState::Opening(age) => (piece.pull, age),
            BoardState::Closing(age) => (piece.close, age),
            BoardState::Missing => {
                visibility.set_if_neq(Visibility::Hidden);
                continue;
            }
            _ => (piece.close, game.content.animations[piece.close].seconds),
        };
        let track = &game.content.animations[clip];
        let ready = clips.sample(
            &track.path,
            age,
            false,
            &mut player,
            &mut graph,
            &mut assets,
        );
        visibility.set_if_neq(if ready {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        pose.set_if_neq(sample(opening.bind, track, age));
    }
}

fn refresh(
    mut buses: Query<(&mut Windows, &Transform)>,
    on: Res<OnBus>,
    players: Query<(&Transform, &Collider, &PerkInventory), (With<Player>, Without<HandleRepair>)>,
    mut handles: Query<(&HandleRepair, &mut Transform, &mut UseSite), Without<Windows>>,
) {
    let (Ok((mut w, bus)), Ok((body, collider, perks))) = (buses.single_mut(), players.single())
    else {
        return;
    };
    let passenger = Transform::from_translation(local(bus, body.translation))
        .with_rotation(bus.rotation.inverse() * body.rotation);
    for (HandleRepair(i), mut t, mut site) in &mut handles {
        let opening = &mut w.slots[*i];
        t.translation = bus.transform_point(opening.repair);
        opening.touching = on.0
            && opening
                .hold
                .as_ref()
                .is_some_and(|v| v.touches(&passenger, collider));
        site.enabled = opening.touching && opening.needs_repair();
        site.seconds = if perks.owned.iter().any(|p| p.0 == "perk.speed_cola") {
            0.5
        } else {
            1.
        };
    }
}

fn repair(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    mut buses: Query<(&mut Windows, &Transform)>,
    mut uses: MessageReader<Activated>,
    handles: Query<(&HandleRepair, &UseSite)>,
    input: Res<GameInput>,
    focus: Res<InteractionFocus>,
    mut bonus: MessageReader<PowerupCollected>,
    mut barriers: ResMut<Barriers>,
    mut session: ResMut<Session>,
    effects: Res<PowerupEffects>,
) {
    let Ok((mut windows, bus)) = buses.single_mut() else {
        return;
    };
    let w = &mut *windows;
    let carpenter = bonus.read().any(|p| p.0.0 == "powerup.carpenter");
    let pressed = uses
        .read()
        .find_map(|a| handles.get(a.0).ok().map(|(h, _)| h.0));
    let held = focus
        .target
        .and_then(|e| handles.get(e).ok())
        .filter(|(_, site)| site.enabled && input.use_held);
    let dt = time.delta_secs();
    for (slot, opening) in w.slots.iter_mut().enumerate().take(SIDE) {
        let point = bus.transform_point(opening.repair);
        let mut active = false;
        if let Some((h, site)) = held
            && h.0 == slot
        {
            opening.wait -= dt;
            if pressed == Some(slot)
                || opening.wait <= 0. && opening.wait > -dt - dt && focus.latched
            {
                active = true;
                opening.wait = site.seconds;
            }
        } else {
            opening.wait = 0.;
        }
        let choice = if active {
            let missing = opening
                .pieces
                .iter()
                .filter(|p| p.state == BoardState::Missing)
                .count();
            if missing > 0 {
                let n = session.random() as usize % missing;
                opening
                    .pieces
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p.state == BoardState::Missing)
                    .nth(n)
                    .map(|(i, _)| i)
            } else {
                None
            }
        } else {
            None
        };
        for (index, piece) in opening.pieces.iter_mut().enumerate() {
            match piece.state {
                BoardState::Opening(age) => {
                    piece.state = if age + dt >= game.content.animations[piece.pull].seconds {
                        BoardState::Missing
                    } else {
                        BoardState::Opening(age + dt)
                    };
                }
                BoardState::Missing if carpenter || choice == Some(index) => {
                    sound(&mut commands, "zmb_boards_float", point);
                    piece.reward = !carpenter;
                    piece.state = BoardState::Closing(0.);
                }
                BoardState::Closing(age) => {
                    if age + dt < game.content.animations[piece.close].seconds {
                        piece.state = BoardState::Closing(age + dt);
                        continue;
                    }
                    piece.state = BoardState::Closed;
                    sound(&mut commands, "zmb_board_slam", point);
                    native_fx::emit(
                        &mut commands,
                        "impacts/fx_large_woodhit",
                        Transform::from_translation(point),
                    );
                    Rumble::explosion(&mut commands, point, [0.25, 0.2, 150. * INCH]);
                    w.repaired += 1;
                    barriers.repaired += 1;
                    if piece.reward {
                        barriers.reward_counter = barriers.reward_counter.saturating_add(10);
                        if barriers.reward_counter < session.round.saturating_mul(50).min(500) {
                            let points = 10 * effects.multiplier();
                            session.award(points);
                            barriers.awarded += points;
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    let drawn = world
        .query::<(&Board, &Visibility, &SceneClips)>()
        .iter(world)
        .filter(|(_, v, c)| **v != Visibility::Hidden && c.ready)
        .count();
    if let Ok(w) = world.query::<&Windows>().single(world) {
        let boards = w.slots[..SIDE]
            .iter()
            .map(|o| {
                o.pieces
                    .iter()
                    .filter(|p| p.state == BoardState::Closed)
                    .count()
            })
            .collect::<Vec<_>>();
        result["bus"]["windows"] = serde_json::json!({
            "boards":boards, "rendered":drawn, "jumped":w.attached,"boarded":w.boarded,"torn":w.pulled,
            "roof":w.roof,"attacks":w.swipes,"repaired":w.repaired
        });
    }
}
