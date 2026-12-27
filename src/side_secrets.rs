use crate::{
    GameState,
    assets::{GameDefinition, native_scene},
    audio::{self, MusicOverride, SoundSource, emit, resolve_alias},
    environment::{
        brushes::MapBrush,
        support::{EnvironmentOwner, EnvironmentalHit, ShootableEnvironment},
    },
    gameplay::{GameStep, SessionEntity},
    input::{Action, ControlSettings, GameInput},
    interactions::{InteractionFocus, InteractionSearch},
    life::{LifeState, Vitality},
    maps::MapId,
    player::Player,
    weapons::WeaponInventory,
};
use avian3d::prelude::*;
use bevy::{
    prelude::*,
    world_serialization::{WorldAssetRoot, WorldInstanceReady},
};
#[derive(Component, Clone, Copy)]
enum Object {
    Rock(usize),
    Radio(usize),
    Log(usize),
    Floor(usize),
}
use Object::*;
#[derive(Component)]
struct Hum(Entity);
#[derive(Component)]
struct Poster;
#[derive(Component)]
struct Scare;
#[derive(Component)]
struct Recording {
    index: usize,
    lines: std::collections::VecDeque<String>,
    play: Playback,
}

#[derive(Default)]
struct Playback {
    wait: f32,
    id: Option<Entity>,
}

impl Playback {
    fn retry(&mut self) {
        self.id = None;
        self.wait = 0.25
    }
    fn due(&mut self, dt: f32) -> bool {
        self.wait = (self.wait - dt).max(0.);
        self.wait == 0. && self.id.is_none()
    }
}
struct Song {
    play: Playback,
    site: Entity,
    point: Vec3,
    key: &'static str,
    started: bool,
    left: f32,
}

#[derive(Default, Resource)]
pub struct Secrets {
    pub rocks: [bool; 3],
    pub radios: [bool; 3],
    pub logs: [bool; 6],
    pub floors: [bool; 4],
    pub poster_removed: bool,
    pub scared: bool,
    damage: u32,
    aim: f32,
    flash: f32,
    held: bool,
    active: [bool; 6],
    song: Option<Song>,
    map: MapId,
}

impl Secrets {
    pub(crate) fn logs_playing(&self, robot: usize) -> bool {
        self.active.get(robot + 3) == Some(&true)
    }
    fn steps(&self) -> usize {
        self.floors.iter().filter(|&&v| v).count()
    }
    fn allowed(&self, o: Object, prone: bool, busy: bool) -> bool {
        match o {
            Log(i) => !self.active[i],
            _ if busy => false,
            Rock(i) => !self.rocks[i],
            Radio(i) => !self.radios[i],
            Floor(i) => {
                prone
                    && !self.floors[i]
                    && self.steps() < 3
                    && (i < 2 || self.floors[..2] == [true, true])
            }
        }
    }
    fn mark(&mut self, o: Object) -> Option<(&'static str, f32)> {
        match o {
            Log(i) => {
                self.active[i] = true;
                self.logs[i] = true;
                None
            }
            Floor(i) => {
                self.floors[i] = true;
                (self.steps() == 3).then_some(("mus_zmb_secret_song_aether", 135.))
            }
            Radio(i) => {
                self.radios[i] = true;
                (self.radios == [true; 3]).then_some(("mus_zmb_secret_song_a7x", 352.))
            }
            Rock(i) => {
                self.rocks[i] = true;
                let length = match self.map {
                    MapId::Buried => 363.,
                    MapId::TranZit => f32::INFINITY,
                    MapId::Origins => 310.,
                    MapId::DieRise => 190.,
                };
                (self.rocks == [true; 3]).then_some(("mus_zmb_secret_song", length))
            }
        }
    }
}
#[cfg(feature = "dev-tools")]
pub(crate) fn inspect_collectibles(world: &mut World, result: &mut serde_json::Value) {
    use serde_json::json;
    let mut q = world.query::<(Entity, &Object, &Transform)>();
    let Some(r) = world.get_resource::<Secrets>() else {
        return;
    };
    let found = r.rocks.iter().filter(|&&v| v).count();
    let activated = r.song.as_ref().is_some_and(|s| s.started);
    result["collectibles"] = json!({"activated":activated,"found":found});
    if r.map == MapId::TranZit {
        let info = &mut result["tranzit"]["world"];
        info["activated"] = activated.into();
        info["teddies"] = found.into();
    }
    let prompt = if r.map == MapId::Buried {
        "activate bottle"
    } else {
        "activate teddy bear"
    };
    for (id, o, t) in q.iter(world) {
        let Rock(i) = *o else { continue };
        if !r.rocks[i]
            && let Some(array) = result["map_interactions"].as_array_mut()
        {
            array.push(json!({"enabled":true,"hint":false,"prompt":prompt,"seconds":0.,"reach":null,
                        "position":t.translation.to_array(),"bench":null,"part":null,"entity":id.to_bits()}));
        }
    }
}
pub struct SecretPlugin;
impl Plugin for SecretPlugin {
    fn build(&self, a: &mut App) {
        a.init_resource::<Secrets>()
            .add_systems(
                OnEnter(GameState::StartingSession),
                place.in_set(crate::session::SessionSetup::World),
            )
            .add_systems(
                FixedUpdate,
                offer.in_set(crate::interactions::SelectInteraction),
            )
            .add_systems(
                FixedUpdate,
                (
                    (
                        ambient,
                        play,
                        (tag, damage).chain().run_if(crate::maps::origins_only),
                    )
                        .in_set(GameStep::Rewards),
                    use_site
                        .after(crate::side_rewards::collect)
                        .in_set(GameStep::Interactions),
                )
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

fn image(g: &GameDefinition) -> Option<&str> {
    for v in &g.content.ui_assets {
        if v.path.contains("zm_tm_wth_dog") || v.id.0 == "ui.zm_tm_wth_dog" {
            return Some(&v.path);
        }
    }
    None
}

fn place(
    mut c: Commands,
    map: Option<Res<MapId>>,
    mut r: ResMut<Secrets>,
    g: Res<GameDefinition>,
    server: Res<AssetServer>,
) {
    *r = Secrets {
        map: map.map(|v| *v).unwrap_or_default(),
        ..default()
    };
    let sites = match r.map {
        MapId::TranZit => Some([
            [-7562., -19., -4570.],
            [7914., 269., 6557.],
            [1864., -19., 7.],
        ]),
        MapId::Buried => Some([
            [-1215.63, 291.89, 499.975],
            [552.009, 27.3921, 342.824],
            [2827.28, 92.783, -306.468],
        ]),
        MapId::DieRise => Some([
            [2724., 1347., -300.],
            [2639., 1359., -1831.],
            [1230., 3249., -1846.],
        ]),
        MapId::Origins => None,
    };
    if let Some(points) = sites {
        for (i, p) in points.into_iter().enumerate() {
            c.spawn((
                Rock(i),
                SessionEntity,
                Transform::from_translation(Vec3::from(p) * 0.0254),
            ));
        }
        return;
    }
    for (kind, x, y, z) in [
        (Log(4), -162.840162, 4.0132, 167.189658),
        (Log(3), -166.955724, 4.0005, 166.742872),
        (Log(5), -149.065234, 4.0132, 163.519612),
        (Log(1), 62.516766, -8.636, -131.839716),
        (Log(0), 55.78475, -6.81355, -115.539266),
        (Log(2), -17.872202, -6.2992, -59.365388),
        (Radio(0), -140.779246, 3.8227, 163.552632),
        (Radio(1), 243.573808, -11.7729, 206.118968),
        (Radio(2), 3.340608, -12.7127, -4.72313),
        (Rock(0), 68.128642, -7.679741, -113.18621),
        (Rock(1), 18.314492, 7.264044, 2.227753),
        (Rock(2), -17.120819, -2.857068, -64.431418),
        (Floor(0), 55.0672, -7.3406, -117.2718),
        (Floor(1), 55.118, -7.3406, -125.8062),
        (Floor(2), -62.4586, 6.1722, -4.4704),
        (Floor(3), -70.9168, 6.1722, -4.445),
    ] {
        let mut t = Transform::from_xyz(x, y, z);
        if let Radio(i) = kind {
            t.rotation = Quat::from_rotation_y([215f32, 9.99998, 272.6][i].to_radians())
        }
        let mut e = c.spawn((kind, SessionEntity, t));
        if matches!(kind, Radio(_)) {
            if let Some(path) = native_scene(&g, "p6_zm_tm_radio_01") {
                e.insert(WorldAssetRoot(server.load(path.clone())))
                    .observe(panel);
            } else {
                warn!("Hidden radio is missing its original p6_zm_tm_radio_01 model");
            }
        }
    }
    if image(&g).is_none() {
        warn!("Church jumpscare is missing the original zm_tm_wth_dog UI image");
    }
}

fn panel(
    e: On<WorldInstanceReady>,
    mut c: Commands,
    g: Res<GameDefinition>,
    server: Res<AssetServer>,
    children: Query<&Children>,
    names: Query<&Name>,
) {
    for child in children.iter_descendants(e.entity) {
        if !names.get(child).is_ok_and(|n| n.as_str() == "tag_j_cover") {
            continue;
        }
        if let Some(path) = native_scene(&g, "p6_zm_tm_radio_01_panel2_blood") {
            let pose = Transform::from_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2));
            c.spawn((
                pose,
                ChildOf(child),
                WorldAssetRoot(server.load(path.clone())),
            ));
        } else {
            warn!("Hidden radio is missing its original blood-covered panel model");
        }
        return;
    }
    warn!("Hidden radio model is missing its original tag_j_cover attachment");
}

fn ambient(mut c: Commands, g: Res<GameDefinition>, sites: Query<(Entity, &Object), Without<Hum>>) {
    let alias = "zmb_meteor_loop";
    if resolve_alias(&g, alias).is_none() {
        return;
    }
    for (id, o) in &sites {
        if matches!(o, Rock(_)) {
            let sound = audio::emit_loop(&mut c, alias, SoundSource::attached(id));
            c.entity(id).insert(Hum(sound));
        }
    }
}

fn offer(
    s: Res<InteractionSearch>,
    space: SpatialQuery,
    r: Res<Secrets>,
    music: Res<MusicOverride>,
    q: Query<(Entity, &Object, &Transform), Without<Recording>>,
    people: Query<(&Player, &Transform)>,
) {
    let Ok((p, t)) = people.get(s.owner) else {
        return;
    };
    let feet = t.translation - Vec3::Y * (p.height * 0.5);
    let forward = s.forward.xz().normalize_or_zero();
    for (id, &o, at) in &q {
        if !r.allowed(o, p.prone, music.0.is_some()) {
            continue;
        }
        let point = at.translation;
        let d = point - feet;
        let score = if matches!(o, Rock(_) | Floor(_)) {
            if d.length_squared() >= 1.6256f32.powi(2)
                || forward.dot(d.xz().normalize_or_zero()) <= 0.9
            {
                continue;
            }
            s.score(point)
        } else {
            let range = if matches!(o, Radio(_)) { 50f32 } else { 36. };
            if d.xz().length_squared() >= (range * 0.0254).powi(2)
                || d.y <= -1.6256
                || d.y >= p.height
            {
                continue;
            }
            let Some(score) = s.visible(&space, point, f32::INFINITY, 0.8, 0.1) else {
                continue;
            };
            score
        };
        s.offer(id, score, !matches!(o, Log(_)));
    }
}

fn use_site(
    mut c: Commands,
    keys: Res<GameInput>,
    controls: Res<ControlSettings>,
    mut r: ResMut<Secrets>,
    mut f: ResMut<InteractionFocus>,
    mut music: ResMut<MusicOverride>,
    g: Res<GameDefinition>,
    q: Query<(Entity, &Object, &Transform, Option<&Hum>), Without<Player>>,
    people: Query<(Entity, &Vitality), (With<Player>, With<Transform>)>,
) {
    r.held &= keys.use_held;
    let Ok((owner, h)) = people.single() else {
        return;
    };
    if h.state() != LifeState::Standing {
        return;
    }
    let Some((id, &o, t, hum)) = f.target.and_then(|id| q.get(id).ok()) else {
        return;
    };
    f.prompt = if matches!(o, Log(_)) {
        format!(
            "Press {} to play Maxis audio log",
            controls.label(Action::Interact)
        )
    } else {
        String::new()
    };
    if r.held || !keys.use_held {
        return;
    }
    r.held = true;
    if let Log(index) = o {
        let n = index + 1;
        let count = if matches!(n, 2 | 6) { 2 } else { 3 };
        let mut seq = Recording {
            index,
            play: default(),
            lines: default(),
        };
        for i in 1..=count {
            let name = format!("vox_maxi_audio_log_{n}_{i}_0");
            if resolve_alias(&g, &name).is_none() {
                warn!(
                    "Maxis audio log {} is missing a required original voice line",
                    n
                );
                return;
            }
            seq.lines.push_back(name);
        }
        c.entity(id).insert(seq);
    } else {
        emit(&mut c, "zmb_meteor_activate", SoundSource::attached(owner));
    }
    if let Some(sound) = hum {
        audio::fade_out(&mut c, sound.0, 1.);
    }
    f.accepted += 1;
    if let Some((key, left)) = r.mark(o) {
        let point = if matches!(o, Radio(_)) {
            Vec3::ZERO
        } else {
            t.translation
        };
        r.song = Some(Song {
            key,
            left,
            point,
            site: id,
            started: false,
            play: Playback { wait: 1., id: None },
        });
        music.0 = Some(id);
    }
}

fn play(
    mut c: Commands,
    time: Res<Time<Fixed>>,
    g: Res<GameDefinition>,
    server: Res<AssetServer>,
    zone: Res<crate::access::CurrentZone>,
    keys: Res<GameInput>,
    mut r: ResMut<Secrets>,
    mut music: ResMut<MusicOverride>,
    mut events: MessageReader<audio::PlaybackEvent>,
    mut logs: Query<(Entity, &Transform, &mut Recording)>,
    sounds: Query<(Entity, &audio::PlayingSound)>,
    players: Query<(Entity, &Player, &Transform, &WeaponInventory)>,
    cameras: Query<Entity, With<crate::rendering::display::GameUiCamera>>,
    scares: Query<Entity, With<Scare>>,
) {
    use audio::PlaybackStatus::*;
    let dt = time.delta_secs();
    for e in events.read() {
        for (id, _, mut seq) in &mut logs {
            if seq.play.id != Some(e.entity) {
                continue;
            }
            match e.status {
                Accepted => continue,
                Rejected => {
                    seq.play.retry();
                    continue;
                }
                Completed => {
                    seq.play.id = None;
                    seq.lines.pop_front();
                    if !seq.lines.is_empty() {
                        continue;
                    }
                }
                Cancelled => {}
            }
            r.active[seq.index] = false;
            c.entity(id).remove::<Recording>();
        }
        if let Some(song) = r.song.as_mut().filter(|s| s.play.id == Some(e.entity)) {
            match e.status {
                Rejected => song.play.retry(),
                Cancelled => song.left = 0.,
                _ => {}
            }
        }
    }
    for (_, t, mut seq) in &mut logs {
        if seq.play.due(dt)
            && let Some(name) = seq.lines.front().cloned()
        {
            seq.play.id = Some(emit(&mut c, name, SoundSource::World(t.translation)))
        }
    }
    if let Some(song) = &mut r.song {
        if song.play.due(dt) {
            for (id, s) in &sounds {
                if s.alias.starts_with("mus_zombie_") && s.channel == audio::Channel::Music {
                    c.entity(id).insert(audio::RetiringSound);
                }
            }
            song.started = true;
            song.play.id = Some(emit(&mut c, song.key, SoundSource::World(song.point)));
        }
        if song.started {
            song.left = (song.left - dt).max(0.)
        }
        if song.left == 0. {
            if let Some(id) = song.play.id {
                c.entity(id).try_despawn();
            }
            if music.0 == Some(song.site) {
                music.0 = None
            }
            r.song = None;
        }
    }
    if r.map != MapId::Origins {
        return;
    }
    let Ok((owner, p, t, inv)) = players.single() else {
        return;
    };
    let scoped = aiming_with_dsr_scope(&keys, inv);
    if r.flash > 0. {
        r.flash -= dt;
        if !scoped || r.flash <= 0. {
            r.flash = 0.;
            for e in &scares {
                c.entity(e).despawn();
            }
        }
    }
    if r.scared {
        return;
    }
    r.aim = if scoped { r.aim + dt } else { 0. };
    if r.aim < 1.25 || inv.ads != 1. || !zone.0.as_ref().is_some_and(|z| z.0.ends_with("nml_18")) {
        return;
    }
    let dir = Quat::from_euler(EulerRot::YXZ, p.yaw, p.pitch, 0.) * Vec3::NEG_Z;
    let sound = "zmb_easteregg_scarydog";
    if dir.dot((Vec3::new(30.0228, 25.4, 59.5884) - p.eye(t)).normalize_or_zero()) <= 0.998
        || resolve_alias(&g, sound).is_none()
    {
        return;
    }
    r.flash = 0.25;
    r.scared = true;
    emit(&mut c, sound, SoundSource::attached(owner));
    if let (Ok(camera), Some(path)) = (cameras.single(), image(&g)) {
        let layout = Node {
            width: percent(100.),
            height: percent(100.),
            position_type: PositionType::Absolute,
            ..default()
        };
        c.spawn((
            Scare,
            SessionEntity,
            layout,
            GlobalZIndex(1000),
            UiTargetCamera(camera),
            ImageNode::new(server.load(path.to_owned())),
        ));
    }
}

fn tag(mut c: Commands, q: Query<(Entity, &MapBrush), Added<MapBrush>>) {
    for (id, b) in &q {
        if b.id == "brush.4423f73c.58b0fe1348ff1365bedbfb88.0" {
            c.entity(id)
                .insert((EnvironmentOwner::Quest, ShootableEnvironment, Poster));
        }
    }
}

fn damage(
    mut c: Commands,
    mut r: ResMut<Secrets>,
    mut shots: MessageReader<EnvironmentalHit>,
    q: Query<(), With<Poster>>,
) {
    if r.poster_removed {
        return;
    }
    for shot in shots.read() {
        if !q.contains(shot.target) {
            continue;
        }
        r.damage = r.damage.saturating_add(shot.amount);
        if r.damage < 1000 {
            continue;
        }
        r.poster_removed = true;
        let layers = CollisionLayers::new(1, LayerMask::ALL);
        c.entity(shot.target)
            .remove::<(Sensor, ShootableEnvironment)>()
            .insert((layers, RigidBody::Dynamic));
        return;
    }
}

fn aiming_with_dsr_scope(
    input: &crate::input::GameInput,
    inventory: &crate::weapons::WeaponInventory,
) -> bool {
    input.ads
        && inventory
            .active()
            .is_some_and(|w| w.definition.0.contains("dsr50"))
        && inventory.attachment() != "is"
}

#[test]
fn church_scare_uses_the_aim_toggle_and_requires_a_scope() {
    #[derive(serde::Deserialize)]
    struct Catalog {
        weapons: Vec<crate::origins::WeaponDefinition>,
    }
    let Catalog { weapons } =
        crate::origins::read(std::path::Path::new("gameplay/origins/weapons.json"));
    let dsr = weapons
        .iter()
        .find(|w| w.id.0 == "weapon.dsr50_upgraded_zm")
        .unwrap();
    let mut inventory = crate::weapons::WeaponInventory::default();
    inventory.grant(dsr).unwrap();
    let mut input = crate::input::GameInput::default();
    assert!(!aiming_with_dsr_scope(&input, &inventory));
    input.ads = true;
    assert!(aiming_with_dsr_scope(&input, &inventory));
    inventory.set_attachment(&dsr.id, Some("is".into()));
    assert!(!aiming_with_dsr_scope(&input, &inventory));
}
