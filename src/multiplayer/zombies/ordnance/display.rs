//! Replay a shot once, including the first/last trail segment when the entire
//! flight was shorter than one snapshot interval. Host state owns damage.
use super::*;
use crate::{
    audio::{self, SoundSource},
    multiplayer::{LevelReady, network::Client},
    native_fx::{self, Catalog, shooting::Shot, sliquifier},
    player::Player,
    presentation::PresentationAnimation,
};
use bevy::world_serialization::WorldAssetRoot;
use std::collections::HashMap;

struct Flight {
    proxy: Entity,
    trail: Option<Entity>,
    sound: Option<Entity>,
    pose: Transform,
}

impl Flight {
    fn new(
        commands: &mut Commands,
        server: &AssetServer,
        gun: &WeaponDefinition,
        origin: Vec3,
        direction: Vec3,
        active: bool,
    ) -> Self {
        let pose = Transform::from_translation(origin).with_rotation(Quat::from_rotation_arc(
            Vec3::X,
            direction.normalize_or(Vec3::X),
        ));
        let proxy = commands.spawn((pose, Visibility::Inherited)).id();
        if active && let Some(scene) = gun.effects.projectile_scene.clone() {
            commands
                .entity(proxy)
                .insert(WorldAssetRoot(server.load(scene)));
        }
        let trail = gun
            .mechanics
            .projectile_trail
            .as_deref()
            .map(|effect| native_fx::follow(commands, effect, proxy, pose));
        let sound = gun
            .mechanics
            .projectile_loop
            .as_ref()
            .filter(|_| active)
            .map(|alias| audio::emit_loop(commands, alias.clone(), SoundSource::attached(proxy)));
        Self {
            proxy,
            trail,
            sound,
            pose,
        }
    }

    fn finish(self, commands: &mut Commands, end: Option<Vec3>) {
        if let Some(trail) = self.trail {
            if let Some(point) = end {
                native_fx::finish_trail(commands, trail, self.pose.with_translation(point));
            } else {
                native_fx::stop(commands, trail);
            }
        }
        if let Some(sound) = self.sound {
            audio::fade_out(commands, sound, 0.05);
        }
        commands.entity(self.proxy).try_despawn();
    }
}

#[cfg(feature = "dev-tools")]
#[derive(Default, Serialize)]
struct Played {
    shots: u32,
    impacts: u32,
    steps: u32,
    kills: u32,
    corona: u32,
    arcs: u32,
    remote_sockets: u32,
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &World) -> serde_json::Value {
    let Some(playback) = world.get_resource::<Playback>() else {
        return serde_json::Value::Null;
    };
    let mut summary = serde_json::json!(playback.played);
    summary["last_id"] = serde_json::json!(playback.last);
    summary["trails"] = serde_json::json!(playback.flights.len());
    summary["sizzles"] = serde_json::json!(playback.marks.len());
    summary
}

#[derive(Resource, Default)]
struct Playback {
    #[cfg(feature = "dev-tools")]
    played: Played,
    tick: u64,
    last: u64,
    flights: HashMap<u32, Flight>,
    marks: HashMap<u32, Entity>,
}

impl Playback {
    fn reset(&mut self, commands: &mut Commands) {
        for (_, flight) in self.flights.drain() {
            flight.finish(commands, None);
        }
        for (_, anchor) in self.marks.drain() {
            commands.entity(anchor).try_despawn();
        }
        self.last = 0;
        #[cfg(feature = "dev-tools")]
        {
            self.played = Played::default();
        }
    }
}

pub(super) fn install(app: &mut App) {
    sliquifier::install_survival(app);
    app.init_resource::<Playback>().add_systems(
        Update,
        play.before(PresentationAnimation)
            .run_if(resource_exists::<LevelReady>)
            .run_if(resource_exists::<Catalog>),
    );
}

fn play(
    mut commands: Commands,
    server: Res<AssetServer>,
    catalog: Res<Catalog>,
    game: Res<GameDefinition>,
    state: Res<Survival>,
    client: Option<Res<Client>>,
    players: Query<(Entity, &Survivor)>,
    views: Query<Entity, With<Player>>,
    walkers: Query<(Entity, &Walker)>,
    children: Query<&Children>,
    joints: Query<(&Name, &GlobalTransform)>,
    mut messages: MessageWriter<Shot>,
    mut cadence: ResMut<native_fx::shooting::TracerCadence>,
    mut playback: ResMut<Playback>,
) {
    let ord = &state.ordnance;
    if playback.tick > ord.tick || playback.last > ord.serial {
        playback.reset(&mut commands);
        cadence.clear();
    }
    playback.tick = ord.tick;
    let local = client.as_deref().map_or(Some(0), Client::slot);
    let socket = |root: Entity, name: &str| {
        children.iter_descendants(root).find_map(|joint| {
            let (tag, transform) = joints.get(joint).ok()?;
            (tag.as_str() == name && transform.to_matrix().determinant() != 0.)
                .then_some((joint, *transform))
        })
    };
    for event in &ord.events {
        if event.id <= playback.last {
            continue;
        }
        playback.last = event.id;
        // Late joiners see live ordnance, not a second of old gunfire.
        if ord.tick.saturating_sub(event.tick) > 12 {
            continue;
        }
        let src = &event.source;
        let Some(weapon) = game.content.weapon(&src.weapon) else {
            continue;
        };
        let sound = |commands: &mut Commands, alias: &str| {
            audio::emit(commands, alias, SoundSource::World(event.point));
        };
        match event.kind {
            Kind::Shot => {
                let direction = event.vector - event.point;
                let first = local == Some(src.owner);
                let owner = if first {
                    views.single().ok()
                } else {
                    players
                        .iter()
                        .find(|(_, s)| s.id == src.owner)
                        .map(|(e, _)| e)
                };
                let mut origin = event.point;
                if !first && let Some(actor) = owner {
                    let tag = if src.left_view.is_some() {
                        "tag_flash1"
                    } else {
                        "tag_flash"
                    };
                    let offset = native_fx::shooting::socket_local(weapon.effects.flash_offset, 1.);
                    if let Some((joint, global)) = socket(actor, tag)
                        && global.translation().distance_squared(origin) < 4.
                    {
                        origin = global.transform_point(offset.translation);
                        #[cfg(feature = "dev-tools")]
                        {
                            playback.played.remote_sockets += 1;
                        }
                        if let Some(flash) = weapon.effects.flash.as_ref() {
                            native_fx::attach(&mut commands, flash, joint, offset);
                        }
                    } else if let Some(flash) = weapon.effects.flash.as_ref()
                        && let Ok(dir) = Dir3::new(direction)
                    {
                        // The first shot can precede asynchronous world-rig loading.
                        origin += *dir * 0.45 - Vec3::Y * 0.15;
                        native_fx::emit(
                            &mut commands,
                            flash,
                            Transform::from_translation(origin)
                                .with_rotation(Quat::from_rotation_arc(Vec3::X, *dir)),
                        );
                    }
                }
                let trail = if src.goo() {
                    let active = ord.bolts.iter().any(|b| b.source.shot == src.shot);
                    let flight =
                        Flight::new(&mut commands, &server, weapon, origin, direction, active);
                    let trail = flight.trail;
                    playback.flights.insert(src.shot, flight);
                    trail
                } else {
                    None
                };
                if let Some(owner) = owner {
                    let mut shot = Shot::pulse(owner, &src.weapon, origin, event.vector);
                    if let Some(view) = src.left_view.as_ref() {
                        shot.left = true;
                        shot.view_weapon.clone_from(view);
                    }
                    shot.last = src.last;
                    shot.trail = trail;
                    if src.goo() {
                        shot.end = None;
                    }
                    shot.muzzle = first;
                    shot.eject = first && (shot.last || weapon.mechanics.rechamber.is_none());
                    messages.write(shot);
                    #[cfg(feature = "dev-tools")]
                    {
                        playback.played.shots += 1;
                    }
                }
            }
            Kind::Impact => {
                if let Some(flight) = playback.flights.remove(&src.shot) {
                    flight.finish(&mut commands, Some(event.point));
                }
                // A single discharge can produce nine arc events. Play
                // the impact once at the original contact on every client.
                if crate::weapons::dead_air::relay_chain(&src.weapon.0).is_some() {
                    audio::binding(
                        &mut commands,
                        &game,
                        &format!("{}.explode", src.weapon.0),
                        SoundSource::World(event.point),
                    );
                }
                let explicit = if src.goo() {
                    audio::binding(
                        &mut commands,
                        &game,
                        &format!("{}.explode", src.weapon.0),
                        SoundSource::World(event.point),
                    );
                    if event.target.is_some() {
                        sound(&mut commands, "wpn_slipgun_zombie_impact");
                    }
                    weapon
                        .effects
                        .projectile_flesh
                        .as_deref()
                        .filter(|_| event.target.is_some())
                        .or(weapon.mechanics.projectile_effect.as_deref())
                } else {
                    None
                };
                catalog.emit_explosion(
                    &mut commands,
                    weapon.mechanics.impact_type,
                    event.surface,
                    explicit,
                    event.point,
                    event.vector,
                );
                #[cfg(feature = "dev-tools")]
                {
                    playback.played.impacts += 1;
                }
            }
            Kind::Corona => {
                native_fx::dead_air::corona(
                    &mut commands,
                    event.point,
                    event.vector,
                    src.weapon.0 == crate::weapons::dead_air::SOLAR_FLARE,
                    weapon.mechanics.explosion_radius,
                );
                audio::binding(
                    &mut commands,
                    &game,
                    &format!("{}.explode", src.weapon.0),
                    SoundSource::World(event.point),
                );
                #[cfg(feature = "dev-tools")]
                {
                    playback.played.corona += 1;
                }
            }
            Kind::Arc => {
                // A lethal hop can arrive after its walker was despawned.
                // lightning_arc finalizes both world endpoints immediately.
                let target = walkers
                    .iter()
                    .find(|(_, walker)| Some(walker.id) == event.target)
                    .map_or(Entity::PLACEHOLDER, |(entity, _)| entity);
                crate::combat_effects::lightning_arc(
                    &mut commands,
                    target,
                    event.point,
                    event.vector,
                );
                #[cfg(feature = "dev-tools")]
                {
                    playback.played.arcs += 1;
                }
            }
            Kind::Kill => {
                if src.goo() {
                    sliquifier::burst(&mut commands, event.point);
                    sound(&mut commands, "wpn_slipgun_zombie_explode");
                }
                #[cfg(feature = "dev-tools")]
                {
                    playback.played.kills += 1;
                }
            }
            Kind::Slip | Kind::Step => {
                sound(&mut commands, "fly_zmb_goo_step");
                #[cfg(feature = "dev-tools")]
                {
                    playback.played.steps += 1;
                }
            }
            _ => {}
        }
    }
    for bolt in &ord.bolts {
        let Some(weapon) = game.content.weapon(&bolt.source.weapon) else {
            continue;
        };
        let flight = playback.flights.entry(bolt.source.shot).or_insert_with(|| {
            Flight::new(
                &mut commands,
                &server,
                weapon,
                bolt.position,
                bolt.velocity,
                true,
            )
        });
        if flight.pose.translation != bolt.position {
            flight.pose.translation = bolt.position;
            commands.entity(flight.proxy).try_insert(flight.pose);
        }
    }
    let mut retired = Vec::new();
    for &id in playback.flights.keys() {
        if !ord.bolts.iter().any(|b| b.source.shot == id) {
            retired.push(id);
        }
    }
    for shot in retired {
        if let Some(flight) = playback.flights.remove(&shot) {
            flight.finish(&mut commands, None);
        }
    }
    playback.marks.retain(|&id, anchor| {
        if ord.marks.iter().any(|m| m.target == id) {
            true
        } else {
            commands.entity(*anchor).try_despawn();
            false
        }
    });
    for mark in &ord.marks {
        if let Some((entity, _)) = walkers.iter().find(|(_, w)| w.id == mark.target) {
            playback.marks.entry(mark.target).or_insert_with(|| {
                if let Some((joint, _)) =
                    socket(entity, "j_spinelower").or_else(|| socket(entity, "j_spineupper"))
                {
                    return sliquifier::sizzle(&mut commands, entity, Some(joint));
                }
                let anchor = commands
                    .spawn((
                        ChildOf(entity),
                        Transform::from_translation(BODY),
                        Visibility::Inherited,
                    ))
                    .id();
                sliquifier::sizzle(&mut commands, anchor, None);
                anchor
            });
        }
    }
}
