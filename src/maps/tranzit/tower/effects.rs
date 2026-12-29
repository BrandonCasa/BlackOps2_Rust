use super::*;
use crate::powerups::{Pickup, spawn_named};
use avian3d::prelude::SpatialQuery;
use std::sync::Arc;

#[derive(Component)]
pub(super) struct Show {
    side: Option<Side>,
    fresh: bool,
    poles: Vec<Arc<[Vec3]>>,
    top: Vec3,
    orb: f32,
    next: usize,
    delay: f32,
    links: Vec<(Vec3, f32)>,
    drop_in: Option<f32>,
    pub lightning: u32,
    pub runners: u32,
    pub rewards: u32,
}
impl Show {
    pub fn new(game: &GameDefinition) -> Self {
        let poles = game
            .sites
            .named("sq_common_pole_fx")
            .map(|pole| {
                let points: Arc<[_]> = game
                    .site_chain(pole)
                    .map(|link| link.pose.translation)
                    .collect();
                assert!(
                    points.len() >= 2,
                    "TranZit pole {} missing destination",
                    pole.id
                );
                points
            })
            .collect();
        Self {
            side: None,
            fresh: false,
            poles,
            top: game.site("sq_common_tower_fx").pose.translation,
            orb: 0.,
            next: 0,
            delay: 0.,
            links: Vec::new(),
            drop_in: None,
            lightning: 0,
            runners: 0,
            rewards: 0,
        }
    }
}
#[derive(Component)]
pub(super) struct Runner {
    path: Arc<[Vec3]>,
    segment: usize,
    progress: f32,
    duration: f32,
    prize: bool,
    side: Side,
}

fn run(commands: &mut Commands, path: Arc<[Vec3]>, side: Side, prize: bool) {
    let pose = Transform::from_translation(path[0]);
    let id = commands
        .spawn((
            SessionEntity,
            pose,
            Visibility::Inherited,
            Runner {
                path,
                segment: 0,
                progress: 0.,
                duration: if prize { 10. } else { 1.4 },
                prize,
                side,
            },
        ))
        .id();
    native_fx::attach(
        commands,
        match side {
            Side::Maxis => "maps/zombie/fx_zmb_race_trail_grief",
            Side::Richtofen => "maps/zombie/fx_zmb_race_trail_neutral",
        },
        id,
        Transform::IDENTITY,
    );
}

pub(super) fn show(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut session: ResMut<Session>,
    mut towers: Query<(&Tower, &mut Show)>,
    lamps: Query<&Lamp>,
    spatial: SpatialQuery,
) {
    let Ok((t, mut show)) = towers.single_mut() else {
        return;
    };
    let Some(side) = t.owner else { return };
    if show.side != Some(side) || t.complete.is_some() && !show.fresh {
        show.side = Some(side);
        show.fresh = t.complete.is_some();
        show.next = 0;
        show.orb = if show.fresh { 1. } else { 0. };
        show.delay = show.orb;
        show.links.clear();
        if show.fresh {
            for (i, index) in t.lamps.iter().enumerate() {
                if let Some(lamp) = lamps.iter().find(|l| l.index == *index) {
                    let delay = if side == Side::Maxis { 3. } else { 2. } + i as f32 * 2.;
                    show.links.push((lamp.origin, delay + 0.05));
                }
            }
            show.drop_in = Some(if side == Side::Maxis { 5.5 } else { 9.5 });
        }
    }
    let dt = time.delta_secs();
    let top = show.top;
    show.orb -= dt;
    if show.orb <= 0. {
        native_fx::emit(
            &mut commands,
            "maps/zombie/fx_zmb_tranzit_sq_lightning_orb",
            Transform::from_translation(top - Vec3::Y * 768. * INCH),
        );
        show.orb = 1. + session.fraction();
        show.lightning += 1;
    }
    show.delay -= dt;
    if show.delay <= 0. && !show.poles.is_empty() {
        run(&mut commands, show.poles[show.next].clone(), side, false);
        show.runners += 1;
        show.delay = 0.5 + session.fraction() * 0.5;
        show.next += 1;
        if show.next >= show.poles.len() {
            show.next = 0;
            show.delay += 3. + (session.random() % 6) as f32;
        }
    }
    let mut launched = 0;
    for (start, left) in &mut show.links {
        *left -= dt;
        if *left <= 0. {
            run(
                &mut commands,
                Arc::new([
                    *start + Vec3::Y * 140. * INCH,
                    *start + Vec3::Y * 100. * INCH,
                    top,
                ]),
                side,
                false,
            );
            *left = 6. + 2. * session.fraction() + (session.random() % 4) as f32;
            launched += 1;
        }
    }
    show.runners += launched;
    if let Some(left) = &mut show.drop_in {
        *left -= dt;
        if *left <= 0. {
            let ground = spatial
                .cast_ray(
                    top,
                    Dir3::NEG_Y,
                    999999. * INCH,
                    false,
                    &crate::environment::solids([]),
                )
                .map_or(t.area.pose.translation, |hit| top - Vec3::Y * hit.distance);
            run(
                &mut commands,
                Arc::new([top, ground + Vec3::Y * 25. * INCH]),
                side,
                true,
            );
            *left = 251.5 + (session.random() % 480) as f32;
            show.runners += 1;
        }
    }
}

pub(super) fn travel(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut session: ResMut<Session>,
    mut towers: Query<&mut Show>,
    mut runners: Query<(Entity, &mut Runner, &mut Transform)>,
) {
    let Ok(mut show) = towers.single_mut() else {
        return;
    };
    for (id, mut r, mut pose) in &mut runners {
        if Some(r.side) != show.side {
            commands.entity(id).try_despawn();
            continue;
        }
        r.progress += time.delta_secs();
        let pos = r.path[r.segment].lerp(r.path[r.segment + 1], (r.progress / r.duration).min(1.));
        pose.translation = pos;
        if r.progress < r.duration {
            continue;
        }
        r.segment += 1;
        r.progress = 0.;
        if r.segment + 1 < r.path.len() {
            continue;
        }
        commands.entity(id).try_despawn();
        if !r.prize {
            continue;
        }
        let mut choices = Vec::new();
        for name in [
            "powerup.insta_kill",
            "powerup.nuke",
            "powerup.double_points",
            "powerup.carpenter",
        ] {
            if let Some(idx) = game
                .content
                .powerups
                .iter()
                .position(|p| p.id.0 == name && p.presentation.is_some())
            {
                choices.push(idx);
            }
        }
        for i in 0..choices.len() {
            let slot = i + session.random() as usize % (choices.len() - i);
            choices.swap(i, slot);
        }
        if let Some(&first) = choices.first()
            && let Some(id) = spawn_named(
                &mut commands,
                &game,
                &server,
                &game.content.powerups[first].id.0,
                pos,
            )
        {
            commands.entity(id).insert(Temptation { choices, slot: 0 });
            show.rewards += 1;
        }
    }
}

#[derive(Component)]
pub(super) struct Temptation {
    choices: Vec<usize>,
    slot: usize,
}

pub(super) fn temptation(
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut drops: Query<(&mut Temptation, &mut Pickup, &mut WorldAssetRoot)>,
) {
    for (mut cycle, mut pickup, mut root) in &mut drops {
        let slot = match pickup.remaining {
            n if n > 11.5 => 0,
            n if n > 4. => 1,
            n if n > 1.5 => 2,
            _ => 3,
        } % cycle.choices.len();
        if slot == cycle.slot {
            continue;
        }
        let index = cycle.choices[slot];
        let next = &game.content.powerups[index].presentation;
        if let Some(scene) = game
            .content
            .presentations
            .iter()
            .find(|p| next.as_ref() == Some(&p.id))
            .and_then(|p| p.scene.as_ref())
        {
            *root = WorldAssetRoot(server.load(scene.clone()));
            cycle.slot = slot;
            pickup.definition = index;
        }
    }
}

#[test]
fn poles_share_their_destination_without_merging_their_routes() {
    let game = crate::maps::sites::path_fixture(&[
        ("sq_common_pole_fx", "turn", ""),
        ("sq_common_pole_fx", "sq_common_tower_fx", ""),
        ("sq_common_tower_fx", "", ""),
        ("turn", "sq_common_tower_fx", ""),
    ]);
    let show = Show::new(&game);
    assert_eq!(&*show.poles[0], &[Vec3::ZERO, Vec3::X * 3., show.top]);
    assert_eq!(&*show.poles[1], &[Vec3::X, show.top]);
}

#[test]
#[should_panic(expected = "Circular script path")]
fn tower_rejects_a_loop_before_spawning_a_runner() {
    let game = crate::maps::sites::path_fixture(&[
        ("sq_common_pole_fx", "turn", ""),
        ("turn", "turn", ""),
    ]);
    Show::new(&game);
}

#[test]
#[should_panic(expected = "missing destination")]
fn tower_rejects_a_one_point_path() {
    Show::new(&crate::maps::sites::path_fixture(&[(
        "sq_common_pole_fx",
        "",
        "",
    )]));
}
