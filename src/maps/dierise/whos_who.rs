use super::*;
use crate::{
    achievements::{Achievements, earn},
    environment::hazards::BoundarySites,
    equipment::{GrenadeInventory, TacticalInventory},
    interactions::InteractionFocus,
    life::{LifeState, ReviveRestoration, SelfReviveToken, Vitality},
    movement::Mobility,
    native_fx,
    player_health::Recovery,
    presentation::cues::CueParameters,
    solo_revive::{PerkInventory, PlayerDowned},
    weapons::WeaponInventory,
};
use avian3d::prelude::SpatialQuery;

#[derive(Resource, Default)]
pub(crate) struct WhosWhoVision {
    pub active: bool,
    pub body: Option<Entity>,
    pub remaining: f32,
    pub progress: f32,
    shaft_node: usize,
    pod_node: usize,
}

#[derive(Component)]
pub(crate) struct WhosWhoTransition {
    token: SelfReviveToken,
    wait: f32,
    leave_body: bool,
}

#[derive(Component)]
struct Loadout {
    weapons: WeaponInventory,
    lethal: GrenadeInventory,
    tactical: TacticalInventory,
    perks: PerkInventory,
    equipment: Option<Recipe>,
    durability: f32,
    score: u32,
    yaw: f32,
    pitch: f32,
}

pub(crate) fn has_whos_who(perks: &PerkInventory) -> bool {
    perks.owned.iter().any(|perk| perk.0 == "perk.whos_who")
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<WhosWhoVision>()
        .add_systems(
            OnEnter(GameState::StartingSession),
            crate::session::reset::<WhosWhoVision>.in_set(SessionSetup::Prepare),
        )
        .add_systems(
            FixedUpdate,
            (begin, respawn, recover)
                .chain()
                .in_set(GameStep::PlayerLife)
                .after(crate::solo_revive::begin)
                .before(crate::solo_revive::finish)
                .run_if(in_state(GameState::Playing)),
        );
}

fn begin(
    mut commands: Commands,
    mut downs: MessageReader<PlayerDowned>,
    mut damage: MessageReader<crate::player_health::PlayerDamage>,
    game: Res<GameDefinition>,
    mut vision: ResMut<WhosWhoVision>,
    mut assembly: ResMut<Assembly>,
    session: Res<Session>,
    mut players: Query<(
        &Player,
        &mut Vitality,
        &mut Recovery,
        &mut PerkInventory,
        &mut WeaponInventory,
        &mut GrenadeInventory,
        &mut TacticalInventory,
    )>,
) {
    let leave_body = !damage
        .read()
        .any(|hit| hit.impact.source.id() == hazards::SHAFT);
    for event in downs.read() {
        let Ok((
            player,
            mut health,
            mut recovery,
            mut perks,
            mut weapons,
            mut lethal,
            mut tactical,
        )) = players.get_mut(event.target)
        else {
            continue;
        };
        if !has_whos_who(&perks) || health.downed_episode() != Some(event.episode) {
            continue;
        }
        if let Some(body) = vision.body.take() {
            commands.entity(body).despawn();
        }
        vision.active = false;
        vision.progress = 0.;
        vision.remaining = 0.;
        let token = health
            .begin_self_revive(event.target, event.episode)
            .expect("Who's Who requires an active player down");
        weapons.cancel_action();
        lethal.cancel();
        if let Some(grenade) = &mut tactical.0 {
            grenade.cancel();
        }
        let frag = game
            .content
            .weapons
            .iter()
            .find(|w| w.id.0 == "weapon.frag_grenade_zm")
            .unwrap();
        let mut grenades = GrenadeInventory::new(frag.id.clone(), frag.throwable.as_ref().unwrap());
        grenades.count = 2;
        perks.owned.retain(|perk| perk.0 != "perk.whos_who");
        let empty = PerkInventory {
            solo_purchases: perks.solo_purchases,
            earned_slots: perks.earned_slots,
            ..default()
        };
        let backup = Loadout {
            weapons: std::mem::take(&mut *weapons),
            lethal: std::mem::replace(&mut *lethal, grenades),
            tactical: std::mem::take(&mut *tactical),
            perks: std::mem::replace(&mut *perks, empty),
            equipment: assembly.equipment.take(),
            durability: assembly.durability,
            score: session.points,
            yaw: player.yaw,
            pitch: player.pitch,
        };
        recovery.immunity = 4.;
        commands.entity(event.target).insert((
            WhosWhoTransition {
                token,
                wait: 4.,
                leave_body,
            },
            backup,
        ));
    }
}

fn touches(site: &Site, point: Vec3) -> bool {
    site.collider
        .as_ref()
        .is_some_and(|shape| shape.contains_point(site.pose.translation, site.pose.rotation, point))
}

fn inside(game: &GameDefinition, name: &str, point: Vec3) -> bool {
    game.sites
        .iter()
        .any(|s| s.named(name) && touches(s, point))
}

fn elevator(game: &GameDefinition, point: Vec3) -> bool {
    game.sites.iter().any(|s| {
        matches!(
            s.get("targetname"),
            "elevator_1b"
                | "elevator_1c"
                | "elevator_1d"
                | "elevator_3a"
                | "elevator_3b"
                | "elevator_3c"
                | "elevator_3d"
        ) && touches(s, point)
    })
}

fn next_node(game: &GameDefinition, name: &str, index: &mut usize) -> Vec3 {
    let nodes: Vec<_> = game.sites.iter().filter(|s| s.named(name)).collect();
    let point = nodes[*index].pose.translation;
    *index = (*index + 1) % nodes.len();
    point
}

fn positions(
    game: &GameDefinition,
    vision: &mut WhosWhoVision,
    spatial: &SpatialQuery,
    access: &ZoneAccess,
    volumes: &BoundarySites,
    entity: Entity,
    origin: Vec3,
) -> (Option<Vec3>, Vec3) {
    let slide = inside(game, "whos_who_slide_info_volume", origin);
    let orange = inside(game, "zone_orange_level1_whos_who_info_volume", origin);
    let shaft = [
        "zone_orange_elevator_shaft_middle_1",
        "zone_orange_elevator_shaft_middle_2",
    ]
    .iter()
    .any(|name| inside(game, name, origin));
    let pod = |p| inside(game, "escape_pod_trigger", p) || inside(game, "zone_green_escape_pod", p);
    let mut body = (!elevator(game, origin)).then_some(origin);
    if body.is_some() && slide {
        body = Some(
            game.site("whos_who_slide_corpse_respawn_position")
                .pose
                .translation,
        );
    }
    if body.is_some() && shaft {
        return (
            body,
            next_node(
                game,
                "orange_elevator_middle_2_player_respawn_loc",
                &mut vision.shaft_node,
            ),
        );
    }
    let mut nodes: Vec<_> = game
        .sites
        .iter()
        .filter(|s| s.class() == "node_pathnode")
        .filter_map(|s| {
            let delta = (s.pose.translation - origin) / INCH;
            let d = delta.xz().length();
            (d <= 700. && delta.y.abs() <= 256.).then_some((s, d, delta.y.abs()))
        })
        .collect();
    nodes.sort_by(|a, b| b.1.total_cmp(&a.1));
    let filter = crate::environment::player_solids([entity]);
    let height = game.tuning.standing_height;
    let shape = crate::player::player_bounds(game.tuning.radius, height);
    let mut spawn = Vec3::from_array(game.spawn);
    'search: for (min, max, cap, untargeted) in [
        (500., 700., 64., true),
        (100., 400., 64., true),
        (50., 400., 256., false),
    ] {
        for &(s, distance, vertical) in &nodes {
            if distance < min
                || distance > max
                || vertical > cap
                || (untargeted && !s.get("target").is_empty())
            {
                continue;
            }
            let point = s.pose.translation;
            if (orange && !inside(game, "zone_orange_level1_whos_who_info_volume", point))
                || (!shaft && elevator(game, point))
            {
                continue;
            }
            let start = point + Vec3::Y * 30. * INCH;
            let Some(hit) = spatial.cast_ray(start, Dir3::NEG_Y, 60. * INCH, false, &filter) else {
                continue;
            };
            let feet = start - Vec3::Y * (hit.distance - 0.025);
            let center = feet + Vec3::Y * (height * 0.5);
            if !crate::environment::hazards::playable(
                spatial,
                &shape,
                &Transform::from_translation(center),
                access,
                volumes,
            ) || !spatial
                .shape_intersections(&shape, center, Quat::IDENTITY, &filter)
                .is_empty()
            {
                continue;
            }
            spawn = feet;
            break 'search;
        }
    }
    if body.is_some_and(pod) && !pod(spawn) && spawn.y > 3300. * INCH {
        body = Some(next_node(
            game,
            "escape_pod_corpse_respawn_loc",
            &mut vision.pod_node,
        ));
    }
    (body, spawn)
}

fn respawn(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut vision: ResMut<WhosWhoVision>,
    mut session: ResMut<Session>,
    spatial: SpatialQuery,
    access: Res<ZoneAccess>,
    volumes: BoundarySites,
    mut players: Query<(
        Entity,
        &mut Player,
        &mut Transform,
        &mut Mobility,
        &mut Vitality,
        &mut Recovery,
        &mut WeaponInventory,
        &mut WhosWhoTransition,
        &Loadout,
    )>,
) {
    for (
        entity,
        mut player,
        mut pose,
        mut mobility,
        mut health,
        mut recovery,
        mut weapons,
        mut transition,
        saved,
    ) in &mut players
    {
        transition.wait -= time.delta_secs();
        if transition.wait > 0.00001 {
            continue;
        }
        let origin = pose.translation - Vec3::Y * (player.height * 0.5);
        let (body, feet) = positions(
            &game,
            &mut vision,
            &spatial,
            &access,
            &volumes,
            entity,
            origin,
        );
        if let Some(point) = body.filter(|_| transition.leave_body) {
            let character = game.map.characters()[session.character];
            let model = format!("c_zom_player_{character}_dlc1_fb");
            let actor = prop(
                &mut commands,
                &game,
                &server,
                &model,
                Transform::from_translation(point).with_rotation(Quat::from_rotation_y(
                    saved.yaw + std::f32::consts::FRAC_PI_2,
                )),
            );
            let mut animation = ScriptAnimation::default();
            animation.play("pb_laststand_idle", true);
            let mut site = UseSite::new("revive yourself");
            site.seconds = 3.;
            site.offset = Vec3::Y * 20. * INCH;
            let mut cue = CueParameters::default();
            cue.script_vectors[3][0] = 1.;
            cue.script_available = 1 << 3;
            commands
                .entity(actor)
                .insert((site, animation, cue, Name::new("Who's Who")));
            vision.body = Some(actor);
            vision.active = true;
            vision.remaining = game.solo_revive.bleedout_seconds + 1.1;
        } else {
            commands.entity(entity).remove::<Loadout>();
        }
        native_fx::whos_who(&mut commands, origin, false);
        native_fx::whos_who(&mut commands, feet, true);
        let maximum = game.player_health.maximum;
        health
            .complete_self_revive(
                entity,
                transition.token,
                ReviveRestoration::new(maximum, maximum).unwrap(),
            )
            .expect("Who's Who began this down");
        *recovery = Recovery::default();
        recovery.immunity = 1.;
        let pistol = game
            .content
            .weapons
            .iter()
            .find(|w| w.id.0 == "weapon.m1911_zm")
            .unwrap();
        weapons.grant(pistol).expect("fresh M1911");
        weapons.equip_new(pistol);
        session.points = saved.score;
        let facing = origin - feet;
        player.yaw = (-facing.x).atan2(-facing.z);
        player.pitch = facing.y.atan2(facing.xz().length());
        player.crouched = false;
        player.prone = false;
        player.height = game.tuning.standing_height;
        player.eye_height = game.tuning.eye_height;
        *mobility = Mobility::default();
        mobility.fall_origin = feet.y;
        crate::portals::relocate(
            &mut commands,
            entity,
            &mut player,
            &mut pose,
            &mut mobility,
            feet,
        );
        commands
            .entity(entity)
            .remove::<WhosWhoTransition>()
            .insert(crate::player::player_bounds(
                game.tuning.radius,
                player.height,
            ));
    }
}

fn recover(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    mut vision: ResMut<WhosWhoVision>,
    mut session: ResMut<Session>,
    mut assembly: ResMut<Assembly>,
    mut awards: ResMut<Achievements>,
    focus: Res<InteractionFocus>,
    mut uses: MessageReader<Activated>,
    bodies: Query<(&Transform, &UseSite), Without<Player>>,
    mut players: Query<
        (
            Entity,
            &mut Player,
            &mut Transform,
            &mut Mobility,
            &mut Vitality,
            &mut Recovery,
            &mut PerkInventory,
            &mut WeaponInventory,
            &mut GrenadeInventory,
            &mut TacticalInventory,
            &mut Loadout,
        ),
        Without<WhosWhoTransition>,
    >,
) {
    let Some(actor) = vision.body else {
        uses.clear();
        return;
    };
    let Ok((
        entity,
        mut player,
        mut pose,
        mut mobility,
        mut health,
        mut recovery,
        mut perks,
        mut weapons,
        mut lethal,
        mut tactical,
        mut saved,
    )) = players.single_mut()
    else {
        return;
    };
    let Ok((body, site)) = bodies.get(actor) else {
        return;
    };
    let activated = uses.read().any(|e| e.0 == actor);
    vision.progress = if focus.target == Some(actor) {
        (focus.progress / site.seconds).clamp(0., 1.)
    } else {
        0.
    };
    vision.remaining = (vision.remaining - time.delta_secs()).max(0.);
    let alive = health.state() == LifeState::Standing;
    if alive && !activated && (vision.remaining > 0. || vision.progress > 0.) {
        return;
    }
    let quick = alive
        && !activated
        && saved.perks.solo_charges > 0
        && saved.perks.owned.remove(&game.solo_revive.perk);
    if activated || quick {
        if quick {
            saved.perks.solo_charges -= 1;
        }
        *perks = std::mem::take(&mut saved.perks);
        *weapons = std::mem::take(&mut saved.weapons);
        std::mem::swap(&mut *lethal, &mut saved.lethal);
        *tactical = std::mem::take(&mut saved.tactical);
        assembly.equipment = saved.equipment;
        assembly.durability = saved.durability;
        session.points = saved.score;
        player.yaw = saved.yaw;
        player.pitch = saved.pitch;
        let feet = body.translation;
        *mobility = Mobility::default();
        mobility.fall_origin = feet.y;
        crate::portals::relocate(
            &mut commands,
            entity,
            &mut player,
            &mut pose,
            &mut mobility,
            feet,
        );
        let maximum = game
            .content
            .perks
            .iter()
            .filter(|p| perks.owned.contains(&p.id))
            .filter_map(|p| p.maximum_health)
            .max()
            .unwrap_or(game.player_health.maximum);
        health.set_human_maximum(maximum).unwrap();
        health.regenerate(maximum).unwrap();
        *recovery = Recovery::default();
        commands
            .entity(entity)
            .remove::<crate::perks::PerkDrinking>();
        earn(
            &mut awards,
            "ZM_DLC1_IM_MY_OWN_BEST_FRIEND",
            "I'm My Own Best Friend",
        );
    }
    native_fx::whos_who(&mut commands, body.translation, activated || quick);
    commands.entity(actor).despawn();
    commands.entity(entity).remove::<Loadout>();
    vision.active = false;
    vision.body = None;
    vision.remaining = 0.;
    vision.progress = 0.;
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    let vision = world.resource::<WhosWhoVision>();
    result["whos_who"] = serde_json::json!({
        "active": vision.active, "remaining": vision.remaining, "progress": vision.progress,
        "body": vision.body.and_then(|e|world.get::<Transform>(e)).map(|p|p.translation.to_array())
    });
}
