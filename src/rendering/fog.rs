use super::native::NativeWorldScene;
use bevy::prelude::*;
use serde::Deserialize;

#[derive(Resource, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WorldFogDefinition {
    sun: Sun,
    fog_transition_time: f32,
    init_world_fog: WorldFog,
    world_fog_volumes: Vec<FogVolume>,
    world_fog_volume_planes: Vec<[f32; 4]>,
    world_fog_modifier_volumes: Vec<FogModifier>,
    world_fog_modifier_volume_planes: Vec<[f32; 4]>,
    exposure_volumes: Vec<ExposureVolume>,
    exposure_volume_planes: Vec<[f32; 4]>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Sun {
    angles: [f32; 3],
    sun_cd: [f32; 4],
    exposure: f32,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WorldFog {
    base_dist: f32,
    half_dist: f32,
    base_height: f32,
    half_height: f32,
    sun_fog_pitch: f32,
    sun_fog_yaw: f32,
    sun_fog_inner: f32,
    sun_fog_outer: f32,
    fog_color: [f32; 3],
    fog_opacity: f32,
    sun_fog_color: [f32; 3],
    sun_fog_opacity: f32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FogVolume {
    control: u32,
    control_ex: u32,
    fog_transition_time: f32,
    volume_world_fog: WorldFog,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FogModifier {
    control: u32,
    transition_time: f32,
    depth_scale: f32,
    height_scale: f32,
    color_adjust: [f32; 4],
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExposureVolume {
    control: u32,
    exposure: f32,
    feather_range: f32,
    feather_adjust: f32,
}

impl WorldFogDefinition {
    pub(super) fn sky_exposure(&self) -> f32 {
        2.0_f32.powf(self.sun.exposure + 2.)
    }

    pub(crate) fn initial_sun_light(&self) -> super::native_water::SunLightDefinition {
        super::native_water::SunLightDefinition::from_world_sun(
            Vec3::from_array(self.sun.angles),
            Vec4::from_array(self.sun.sun_cd),
        )
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        require_export!(
            !self.world_fog_volumes.is_empty(),
            "Missing authored world fog volumes"
        );
        for volume in &self.world_fog_volumes {
            require_export!(
                plane_range(volume.control).end <= self.world_fog_volume_planes.len(),
                "Invalid fog plane slice"
            );
        }
        for volume in &self.world_fog_modifier_volumes {
            require_export!(
                plane_range(volume.control).end <= self.world_fog_modifier_volume_planes.len(),
                "Invalid fog modifier slice"
            );
        }
        for volume in &self.exposure_volumes {
            require_export!(
                plane_range(volume.control).end <= self.exposure_volume_planes.len()
                    && volume.exposure.is_finite(),
                "Invalid source exposure volume"
            );
            require_export!(
                (volume.feather_range, volume.feather_adjust) == (0., 0.),
                "Unsupported feathered exposure volume"
            );
        }
        Ok(())
    }

    fn exposure(&self, eye: Vec3) -> f32 {
        self.exposure_volumes
            .iter()
            .find(|volume| contains(volume.control, &self.exposure_volume_planes, eye))
            .map_or(self.sun.exposure, |volume| volume.exposure)
    }

    fn fog(&self, index: Option<usize>) -> (WorldFog, f32) {
        index.map_or((self.init_world_fog, self.fog_transition_time), |index| {
            let volume = &self.world_fog_volumes[index];
            (volume.volume_world_fog, volume.fog_transition_time)
        })
    }

    fn modifier(&self, index: Option<usize>) -> ModifierFactors {
        index.map_or(ModifierFactors::IDENTITY, |index| {
            let modifier = &self.world_fog_modifier_volumes[index];
            ModifierFactors {
                depth_scale: modifier.depth_scale,
                height_scale: modifier.height_scale,
                color_adjust: Vec4::from_array(modifier.color_adjust),
            }
        })
    }
}

fn plane_range(control: u32) -> std::ops::Range<usize> {
    let first = (control >> 16) as usize;
    let count = ((control >> 8) & 255) as usize + 1;
    first..first + count
}

fn contains(control: u32, planes: &[[f32; 4]], eye: Vec3) -> bool {
    planes[plane_range(control)]
        .iter()
        .all(|p| p[0] * eye.x + p[1] * eye.y + p[2] * eye.z + p[3] <= 0.)
}

fn transition(now_ms: i32, start_ms: i32, rate: f32) -> f32 {
    // The authored rate is per millisecond.
    let t = (now_ms.wrapping_sub(start_ms) as f32 * rate).min(1.);
    (3. - 2. * t) * t * t
}

impl WorldFog {
    fn blend(self, target: Self, weight: f32) -> Self {
        let blend = |a: f32, b: f32| a * (1. - weight) + b * weight;
        Self {
            base_dist: blend(self.base_dist, target.base_dist),
            half_dist: blend(self.half_dist, target.half_dist),
            base_height: blend(self.base_height, target.base_height),
            half_height: blend(self.half_height, target.half_height),
            sun_fog_pitch: blend(self.sun_fog_pitch, target.sun_fog_pitch),
            sun_fog_yaw: blend(self.sun_fog_yaw, target.sun_fog_yaw),
            sun_fog_inner: blend(self.sun_fog_inner, target.sun_fog_inner),
            sun_fog_outer: blend(self.sun_fog_outer, target.sun_fog_outer),
            fog_color: std::array::from_fn(|i| blend(self.fog_color[i], target.fog_color[i])),
            fog_opacity: blend(self.fog_opacity, target.fog_opacity),
            sun_fog_color: std::array::from_fn(|i| {
                blend(self.sun_fog_color[i], target.sun_fog_color[i])
            }),
            sun_fog_opacity: blend(self.sun_fog_opacity, target.sun_fog_opacity),
        }
    }

    fn write_scene(self, modifier: ModifierFactors, eye: Vec3, scene: &mut NativeWorldScene) {
        let depth = (self.half_dist * modifier.depth_scale).max(1.).recip();
        let height = (self.half_height * modifier.height_scale).max(1.).recip();
        let density = 1.0_f32.min(depth * 100.).max(depth);
        let ln2 = std::f32::consts::LN_2;
        let at_eye = (depth / density).ln() - height * (eye.z - self.base_height) * ln2;
        scene.fog_consts = Vec4::new(
            at_eye,
            -density * ln2,
            self.base_dist * depth,
            -height * ln2,
        );
        scene.fog_consts2 = Vec4::new(
            if at_eye < 0. {
                at_eye.exp()
            } else {
                at_eye + 1.
            },
            0.,
            0.,
            0.,
        );
        scene.fog_color =
            Vec3::from_array(self.fog_color).extend(self.fog_opacity) * modifier.color_adjust;
        scene.sun_fog_color = Vec3::from_array(self.sun_fog_color).extend(self.sun_fog_opacity)
            * modifier.color_adjust;
        let pitch = self.sun_fog_pitch * 0.017453292;
        let yaw = self.sun_fog_yaw * 0.017453292;
        scene.sun_fog_dir = Vec4::new(
            pitch.cos() * yaw.cos(),
            pitch.cos() * yaw.sin(),
            -pitch.sin(),
            0.,
        );
        let inner = (self.sun_fog_inner * 0.017453292).cos();
        let outer = (self.sun_fog_outer * 0.017453292).cos();
        let scale = if inner == outer {
            1e7
        } else {
            (inner - outer).recip()
        };
        scene.sun_fog = Vec4::new(-outer * scale, scale, 0., 0.);
    }
}

#[derive(Clone, Copy)]
struct ModifierFactors {
    depth_scale: f32,
    height_scale: f32,
    color_adjust: Vec4,
}

impl ModifierFactors {
    const IDENTITY: Self = Self {
        depth_scale: 1.,
        height_scale: 1.,
        color_adjust: Vec4::ONE,
    };

    fn blend(self, target: Self, weight: f32) -> Self {
        Self {
            depth_scale: self.depth_scale * (1. - weight) + target.depth_scale * weight,
            height_scale: self.height_scale * (1. - weight) + target.height_scale * weight,
            color_adjust: self.color_adjust * (1. - weight) + target.color_adjust * weight,
        }
    }
}

#[derive(Component, Default)]
pub(crate) struct CameraFog(Option<FogHistory>);

struct FogHistory {
    previous_eye: Vec3,
    script_id: u32,
    fog_target: Option<usize>,
    fog_start_ms: i32,
    fog_start: WorldFog,
    fog_current: WorldFog,
    modifier_target: Option<usize>,
    modifier_start_ms: i32,
    modifier_rate: f32,
    modifier_start: ModifierFactors,
}

impl CameraFog {
    pub(super) fn script_id(&self) -> u32 {
        self.0.as_ref().map_or(0, |h| h.script_id)
    }

    pub(crate) fn write_scene(
        &mut self,
        world: &WorldFogDefinition,
        eye_native: Vec3,
        bank_mask: u16,
        now_ms: i32,
        reset: bool,
        scene: &mut NativeWorldScene,
    ) {
        let fog_target = world.world_fog_volumes.iter().position(|volume| {
            volume.control & u32::from(bank_mask) != 0
                && contains(volume.control, &world.world_fog_volume_planes, eye_native)
        });
        let modifier_target = world.world_fog_modifier_volumes.iter().position(|volume| {
            volume.control & u32::from(bank_mask & 15) != 0
                && contains(
                    volume.control,
                    &world.world_fog_modifier_volume_planes,
                    eye_native,
                )
        });
        let (fog, fog_rate) = world.fog(fog_target);
        let script_id = fog_target.map_or(0, |index| world.world_fog_volumes[index].control_ex);
        let modifier = world.modifier(modifier_target);
        let snap = reset
            || self.0.as_ref().is_none_or(|history| {
                eye_native.distance_squared(history.previous_eye) > 1024. * 1024.
            });
        if snap {
            self.0 = Some(FogHistory {
                previous_eye: eye_native,
                script_id,
                fog_target,
                fog_start_ms: now_ms,
                fog_start: fog,
                fog_current: fog,
                modifier_target,
                modifier_start_ms: now_ms,
                modifier_rate: modifier_target.map_or(1., |index| {
                    world.world_fog_modifier_volumes[index].transition_time
                }),
                modifier_start: modifier,
            });
        }
        let history = self.0.as_mut().expect("Camera fog initialized above");
        history.previous_eye = eye_native;
        history.script_id = script_id;

        let modifier_current = history.modifier_start.blend(
            world.modifier(history.modifier_target),
            transition(now_ms, history.modifier_start_ms, history.modifier_rate),
        );
        if modifier_target != history.modifier_target {
            history.modifier_target = modifier_target;
            history.modifier_start_ms = now_ms;
            history.modifier_start = modifier_current;
            // On exit, the previous volume still controls the transition rate.
            if let Some(index) = modifier_target {
                history.modifier_rate = world.world_fog_modifier_volumes[index].transition_time;
            }
        }

        if fog_target != history.fog_target {
            history.fog_target = fog_target;
            history.fog_start_ms = now_ms;
            history.fog_start = history.fog_current;
        }
        history.fog_current = history
            .fog_start
            .blend(fog, transition(now_ms, history.fog_start_ms, fog_rate));
        history
            .fog_current
            .write_scene(modifier_current, eye_native, scene);

        let exposure = 2.0_f64.powf(f64::from(world.exposure(eye_native) + 2.)) as f32;
        scene.hdr_control0 = Vec4::new(exposure.recip(), 0., exposure, exposure);
    }
}
