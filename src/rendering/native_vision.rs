use super::native_film::{NativeFilmControls, NativeFilmEffects, NativeFilmSettings};
use crate::{
    assets::LaunchOptions,
    environment::weather::{Weather, WeatherKind},
    maps::{
        Blackout, BuriedVision, Electrified, LavaBurn, MapId, Power, ReactorGrade, WhosWhoVision,
    },
    session::{SessionClock, SessionId},
};
use bevy::{image::ImageLoaderSettings, prelude::*};
use std::path::Path;

const TRANSIT: [&str; 13] = [
    "base",
    "cornfield",
    "depot_ext",
    "depot_int",
    "diner_ext",
    "diner_int",
    "farm_ext",
    "farm_int",
    "power_ext",
    "power_int",
    "town_ext",
    "town_int",
    "tunnel",
];
const POWER_INTERIOR_OFF: usize = 9 * 2;
const POWER_FLUCTUATE: usize = TRANSIT.len() * 2;

fn read_vision(root: &Path, name: &str) -> Result<NativeFilmControls, String> {
    let path = root.join("vision").join(format!("{name}.vision"));
    let source = std::fs::read_to_string(&path)
        .map_err(|error| format!("Read {}: {error}", path.display()))?;
    NativeFilmControls::parse_source(&source).map_err(|e| format!("{}: {e}", path.display()))
}

struct VisionSources(Vec<NativeFilmControls>);
impl VisionSources {
    fn load(root: &Path, map: MapId) -> Result<Self, String> {
        let names = match map {
            MapId::Origins | MapId::DeadAir => ["zm_tomb", "zm_tomb_rain", "zm_tomb_snow"],
            MapId::DieRise => ["zm_highrise_off", "zm_highrise_on", "zm_whos_who"],
            MapId::Buried => ["zm_buried", "zm_buried_maxis", "cheat_bw"],
            MapId::TranZit => {
                let mut controls = Vec::with_capacity(POWER_FLUCTUATE + 1);
                for district in TRANSIT {
                    for power in ["off", "on"] {
                        controls.push(read_vision(
                            root,
                            &format!("zm_transit_{district}_{power}"),
                        )?);
                    }
                }
                controls.push(read_vision(root, "zm_transit_power_int_fluctuate")?);
                return Ok(Self(controls));
            }
        };
        names
            .into_iter()
            .map(|name| read_vision(root, name))
            .collect::<Result<_, _>>()
            .map(Self)
    }

    fn controls(&self, index: usize) -> NativeFilmControls {
        self.0[index]
    }
}

fn selection(
    map: MapId,
    weather: Option<&Weather>,
    power: Option<&Power>,
    script_id: u32,
) -> (usize, i32) {
    let powered = usize::from(power.is_some_and(|p| p.on));
    match map {
        MapId::DeadAir => (1, 1000),
        MapId::Origins => (
            match weather.expect("Origins weather").vision {
                WeatherKind::Clear => 0,
                WeatherKind::Rain => 1,
                WeatherKind::Snow => 2,
            },
            1000,
        ),
        // Both highrise fog groups share the two installed power grades.
        MapId::DieRise => (powered, 2000),
        MapId::Buried => (0, 2000),
        MapId::TranZit => {
            let (district, duration) = match script_id {
                0..=12 => (script_id, 2000),
                501 | 510 => (script_id - 500, 5000),
                502 | 504 | 506 | 508 => (script_id - 500, 8000),
                id => panic!("Unregistered TranZit fog script ID {id}"),
            };
            (district as usize * 2 + powered, duration)
        }
    }
}

#[derive(Clone, Copy)]
struct Transition {
    from: NativeFilmControls,
    began: i32,
    sampled: i32,
    duration: i32,
}

#[derive(Resource)]
pub(crate) struct NativeVision {
    sources: VisionSources,
    pub settings: NativeFilmSettings,
    pub lut: Handle<Image>,
    overlay: Option<[Handle<Image>; 2]>,
    burn: Option<[Handle<Image>; 2]>,
    pub effects: NativeFilmEffects,
    selected: usize,
    session: SessionId,
    transition: Option<Transition>,
}
impl NativeVision {
    fn new(
        sources: VisionSources,
        selected: usize,
        session: SessionId,
        lut: Handle<Image>,
        overlay: Option<[Handle<Image>; 2]>,
        burn: Option<[Handle<Image>; 2]>,
    ) -> Self {
        Self {
            settings: NativeFilmSettings::ordinary(sources.controls(selected)),
            sources,
            lut,
            overlay,
            burn,
            effects: default(),
            selected,
            session,
            transition: None,
        }
    }
    pub fn overlay(&self) -> Option<&[Handle<Image>; 2]> {
        if self.effects.screen.z < 0. {
            self.burn.as_ref()
        } else {
            self.overlay.as_ref()
        }
    }
    fn needs_update(&self, selected: usize, session: SessionId, now: i32) -> bool {
        self.session != session
            || self.selected != selected
            || self
                .transition
                .is_some_and(|transition| transition.sampled != now)
    }
    fn advance(&mut self, selected: usize, duration: i32, session: SessionId, now: i32) {
        if self.session != session
            || self
                .transition
                .is_some_and(|transition| now < transition.sampled)
        {
            self.settings = NativeFilmSettings::ordinary(self.sources.controls(selected));
            self.selected = selected;
            self.session = session;
            self.transition = None;
            return;
        }
        if let Some(transition) = &mut self.transition {
            let elapsed = now - transition.began;
            if elapsed >= transition.duration {
                self.settings.controls = self.sources.controls(self.selected);
                self.transition = None;
            } else {
                let fraction = elapsed as f32 / transition.duration as f32;
                let weight = (fraction * std::f32::consts::PI * 0.5).sin();
                self.settings.controls = transition
                    .from
                    .interpolate(self.sources.controls(self.selected), weight);
                transition.sampled = now;
            }
        }
        if self.selected != selected {
            self.transition = Some(Transition {
                from: self.settings.controls,
                began: now,
                sampled: now,
                duration,
            });
            self.selected = selected;
        }
    }
}

pub(crate) struct NativeVisionPlugin;
impl Plugin for NativeVisionPlugin {
    fn build(&self, app: &mut App) {
        // The editor adds or removes LaunchOptions in PreUpdate on tab changes.
        app.add_systems(
            Update,
            load_vision
                .pipe(crate::assets::install_loaded)
                .run_if(resource_added::<LaunchOptions>),
        )
        .add_systems(
            PostUpdate,
            update_vision
                .after(super::source_camera_constants)
                .run_if(resource_exists::<NativeVision>)
                .run_if(resource_exists::<MapId>),
        );
    }
}
#[cfg(not(feature = "renzora"))]
pub(crate) fn multiplayer(
    server: &AssetServer,
    root: &Path,
    zone: &str,
) -> Result<NativeVision, String> {
    let controls = read_vision(root, zone)?;
    let image = server
        .load_builder()
        .with_settings(|settings: &mut ImageLoaderSettings| {
            settings.is_srgb = false;
        })
        .load(format!("images/{zone}_lut_win.ktx2"));
    Ok(NativeVision::new(
        VisionSources(vec![controls]),
        0,
        SessionId::default(),
        image,
        None,
        None,
    ))
}

fn load_vision(
    options: Res<LaunchOptions>,
    server: Res<AssetServer>,
    map: Res<MapId>,
    weather: Option<Res<Weather>>,
    power: Option<Res<Power>>,
    session: Res<SessionId>,
) -> Result<NativeVision, String> {
    let sources = VisionSources::load(&options.asset_root, *map)?;
    let (selected, _) = selection(*map, weather.as_deref(), power.as_deref(), 0);
    let lut_file = match *map {
        MapId::Origins | MapId::DeadAir => "images/zm_tomb_lut_win.ktx2",
        MapId::TranZit => "images/zm_lut_win.ktx2",
        MapId::DieRise => "images/zm_highrise_lut_win.ktx2",
        MapId::Buried => "images/zm_buried_lut_win.ktx2",
    };
    let load = |name: &'static str| {
        server
            .load_builder()
            .with_settings(|settings: &mut ImageLoaderSettings| {
                settings.is_srgb = false;
            })
            .load(name)
    };
    let overlay = match *map {
        MapId::DieRise => Some([
            "images/zm_whoswho_warpblur.ktx2",
            "images/zm_whoswho_mask.ktx2",
        ]),
        MapId::TranZit => Some([
            "images/fullscreen_electric_shock.ktx2",
            "images/electrocution_fx_distortion_heat.ktx2",
        ]),
        MapId::Buried => Some([
            "images/zm_afterlife_alcatraz_vignette_noise.ktx2",
            "images/zm_al_concrete_bare_g.ktx2",
        ]),
        _ => None,
    }
    .map(|files| files.map(load));
    let burn = (*map == MapId::TranZit).then(|| {
        [
            "images/fullscreen_fire.ktx2",
            "images/flamethrower_fx_distortion_heat.ktx2",
        ]
        .map(load)
    });
    Ok(NativeVision::new(
        sources,
        selected,
        *session,
        load(lut_file),
        overlay,
        burn,
    ))
}
fn update_vision(
    mut vision: ResMut<NativeVision>,
    map: Res<MapId>,
    weather: Option<Res<Weather>>,
    power: Option<Res<Power>>,
    buried: Option<Res<BuriedVision>>,
    whos_who: Option<Res<WhosWhoVision>>,
    reactor: Option<Res<ReactorGrade>>,
    electrified: Query<&Electrified>,
    burning: Query<&LavaBurn>,
    mut overlay_fade: Local<Option<(SessionId, f32, i32)>>,
    blackout: Query<&Blackout>,
    cameras: Query<(&Camera, &super::fog::CameraFog), With<super::GameCamera>>,
    clock: Res<SessionClock>,
    session: Res<SessionId>,
    time: Res<Time<Virtual>>,
) {
    let now = clock.milliseconds(&time);
    let script_id = cameras
        .iter()
        .find(|(camera, _)| camera.is_active)
        .map_or(0, |(_, fog)| fog.script_id());
    let (mut selected, mut duration) =
        selection(*map, weather.as_deref(), power.as_deref(), script_id);
    let mut effects = NativeFilmEffects::default();
    if let Some(status) = buried.as_deref().filter(|_| *map == MapId::Buried) {
        selected = if status.noir {
            2
        } else {
            usize::from(status.maxis)
        };
        if status.noir || vision.selected == 2 {
            duration = 1000;
        }
        effects.screen.w = status.flash.clamp(0., 1.);
        if status.stink > 0. {
            effects.screen.x = status.stink.clamp(0., 1.);
            effects.screen.y = now as f32 * 0.001;
        }
        let amount = status.time_bomb;
        if amount > 0. {
            use std::f32::consts::{PI, TAU};
            // Time Bomb selects the second pulse of the native poison pass.
            let t = now as f32 * 0.001;
            let offset = if (t * 0.5) as i32 & 1 == 0 {
                3.75 * (t * PI * 0.5).sin()
            } else {
                0.
            };
            effects.warp = Vec4::new(
                0.2 * (t * TAU * 0.2).sin(),
                -0.15 * (t * TAU * 0.2366864).cos(),
                1.5 * (1. + (t * PI * (2.5 / 3.)).sin()),
                offset + 1.25 * (t * TAU / 12.).cos(),
            ) * amount;
        }
    } else if *map == MapId::DieRise {
        if whos_who.is_some_and(|state| state.active) {
            selected = 2;
            effects.screen.x = -1.;
            effects.screen.y = now as f32 * 0.001;
        }
        if selected == 2 || vision.selected == 2 {
            duration = 1000;
        }
    } else if *map == MapId::TranZit {
        // Both overlays share the 4x4 flame shader. The Avogadro's
        // electrification takes priority over lava while both are active.
        let active = if electrified.single().is_ok_and(|status| status.0 > 0.) {
            Some(1.)
        } else if burning.single().is_ok_and(|status| status.0 > 0.) {
            Some(-1.)
        } else {
            None
        };
        if let Some(sign) = active {
            *overlay_fade = Some((*session, sign, now));
        }
        if let Some((id, sign, last)) = *overlay_fade {
            let age = now - last;
            if id == *session && (0..500).contains(&age) {
                effects.screen.y = now as f32 * 0.001;
                effects.screen.z = sign * (1. - age as f32 / 500.);
            } else {
                *overlay_fade = None;
            }
        }
        if let Ok(fade) = blackout.single() {
            effects.screen.w = -fade.0.clamp(0., 1.);
        }
    }
    if effects != vision.effects {
        vision.effects = effects;
    }
    if *map == MapId::TranZit
        && let Some(weight) = reactor.and_then(|state| state.0)
    {
        // Script slot 7 supplies its own timed blend. The district transition
        // resumes from the last sampled frame when the override is released.
        let controls = vision
            .sources
            .controls(POWER_INTERIOR_OFF)
            .interpolate(vision.sources.controls(POWER_FLUCTUATE), weight);
        if vision.session != *session
            || vision.selected != POWER_FLUCTUATE
            || vision.settings.controls != controls
        {
            vision.settings.controls = controls;
            vision.selected = POWER_FLUCTUATE;
            vision.session = *session;
            vision.transition = None;
        }
    } else if vision.needs_update(selected, *session, now) {
        vision.advance(selected, duration, *session, now);
    }
}

#[test]
fn zombie_vision_keeps_district_and_power_selection() {
    let mut power = Power::default();
    for (on, off) in [(false, 0), (true, 1)] {
        power.on = on;
        for (id, district, duration) in
            [(0, 0, 2000), (12, 12, 2000), (501, 1, 5000), (508, 8, 8000)]
        {
            assert_eq!(
                selection(MapId::TranZit, None, Some(&power), id),
                (district * 2 + off, duration),
            );
        }
        assert_eq!(
            selection(MapId::DieRise, None, Some(&power), 0),
            (off, 2000)
        );
        assert_eq!(selection(MapId::Buried, None, Some(&power), 0), (0, 2000));
    }
}
