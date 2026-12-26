use bevy::{
    asset::{embedded_asset, load_embedded_asset},
    core_pipeline::FullscreenShader,
    platform::collections::HashMap,
    prelude::*,
    render::{
        RenderApp, RenderStartup,
        render_resource::{
            binding_types::{sampler, texture_2d, uniform_buffer},
            *,
        },
        renderer::{RenderContext, RenderDevice, RenderQueue},
        texture::GpuImage,
    },
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct NativeFilmControls {
    pub input_black: Vec4,
    pub input_white: Vec4,
    pub input_gamma: Vec4,
    pub output_black: Vec4,
    pub output_white: Vec4,
    pub rgb_high: Vec4,
    pub rgb_low: Vec4,
    pub y_high: Vec4,
    pub y_low: Vec4,
    pub ramp_start: Vec4,
    pub ramp_end: Vec4,
    pub shadow_red: Vec4,
    pub shadow_green: Vec4,
    pub shadow_blue: Vec4,
    pub mid_red: Vec4,
    pub mid_green: Vec4,
    pub mid_blue: Vec4,
    pub high_red: Vec4,
    pub high_green: Vec4,
    pub high_blue: Vec4,
    pub film_gamma: Vec4,
    pub film_saturation: Vec4,
    pub film_blend: Vec4,
}

impl NativeFilmControls {
    pub fn parse_source(source: &str) -> Result<Self, String> {
        const NAMES: [&str; 23] = [
            "vc_LIB", "vc_LIW", "vc_LIG", "vc_LOB", "vc_LOW", "vc_RGBH", "vc_RGBL", "vc_YH",
            "vc_YL", "vc_RS", "vc_RE", "vc_SMR", "vc_SMG", "vc_SMB", "vc_MMR", "vc_MMG", "vc_MMB",
            "vc_HMR", "vc_HMG", "vc_HMB", "vc_FGM", "vc_FSM", "vc_FBM",
        ];
        let mut fields = HashMap::with_capacity(NAMES.len());
        for line in source.lines() {
            let mut words = line.split_whitespace();
            let Some(name) = words.next() else { continue };
            if !NAMES.contains(&name) {
                continue;
            }
            let value = line
                .split_once('"')
                .and_then(|(_, rest)| rest.split_once('"'))
                .map(|(value, _)| value)
                .ok_or_else(|| format!("source vision {name} requires a quoted vector"))?;
            let values = value
                .split_whitespace()
                .map(str::parse::<f32>)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| format!("source vision {name} has an invalid float"))?;
            let values: [f32; 4] = values
                .try_into()
                .map_err(|_| format!("source vision {name} requires four components"))?;
            let vector = Vec4::from_array(values);
            if !vector.is_finite() {
                return Err(format!("source vision {name} must be finite"));
            }
            fields.insert(name, vector);
        }
        let field = |name| {
            fields
                .get(name)
                .copied()
                .ok_or_else(|| format!("source vision is missing {name}"))
        };
        Ok(Self {
            input_black: field("vc_LIB")?,
            input_white: field("vc_LIW")?,
            input_gamma: field("vc_LIG")?,
            output_black: field("vc_LOB")?,
            output_white: field("vc_LOW")?,
            rgb_high: field("vc_RGBH")?,
            rgb_low: field("vc_RGBL")?,
            y_high: field("vc_YH")?,
            y_low: field("vc_YL")?,
            ramp_start: field("vc_RS")?,
            ramp_end: field("vc_RE")?,
            shadow_red: field("vc_SMR")?,
            shadow_green: field("vc_SMG")?,
            shadow_blue: field("vc_SMB")?,
            mid_red: field("vc_MMR")?,
            mid_green: field("vc_MMG")?,
            mid_blue: field("vc_MMB")?,
            high_red: field("vc_HMR")?,
            high_green: field("vc_HMG")?,
            high_blue: field("vc_HMB")?,
            film_gamma: field("vc_FGM")?,
            film_saturation: field("vc_FSM")?,
            film_blend: field("vc_FBM")?,
        })
    }

    pub fn interpolate(self, target: Self, weight: f32) -> Self {
        assert!(weight.is_finite() && (0.0..=1.0).contains(&weight));
        let mix = |a: Vec4, b: Vec4| a + (b - a) * weight;
        Self {
            input_black: mix(self.input_black, target.input_black),
            input_white: mix(self.input_white, target.input_white),
            input_gamma: mix(self.input_gamma, target.input_gamma),
            output_black: mix(self.output_black, target.output_black),
            output_white: mix(self.output_white, target.output_white),
            rgb_high: mix(self.rgb_high, target.rgb_high),
            rgb_low: mix(self.rgb_low, target.rgb_low),
            y_high: mix(self.y_high, target.y_high),
            y_low: mix(self.y_low, target.y_low),
            ramp_start: mix(self.ramp_start, target.ramp_start),
            ramp_end: mix(self.ramp_end, target.ramp_end),
            shadow_red: mix(self.shadow_red, target.shadow_red),
            shadow_green: mix(self.shadow_green, target.shadow_green),
            shadow_blue: mix(self.shadow_blue, target.shadow_blue),
            mid_red: mix(self.mid_red, target.mid_red),
            mid_green: mix(self.mid_green, target.mid_green),
            mid_blue: mix(self.mid_blue, target.mid_blue),
            high_red: mix(self.high_red, target.high_red),
            high_green: mix(self.high_green, target.high_green),
            high_blue: mix(self.high_blue, target.high_blue),
            film_gamma: mix(self.film_gamma, target.film_gamma),
            film_saturation: mix(self.film_saturation, target.film_saturation),
            film_blend: mix(self.film_blend, target.film_blend),
        }
    }

    fn bloom_constants(self, extent: UVec2) -> BloomConstants {
        let input_white = Vec4::from_array(std::array::from_fn(|i| {
            if self.input_white[i] <= self.input_black[i] {
                self.input_black[i] + 0.00006103515625
            } else {
                self.input_white[i]
            }
        }));
        let output_white = Vec4::from_array(std::array::from_fn(|i| {
            if self.output_white[i] <= self.output_black[i] {
                self.output_black[i] + 0.00006103515625
            } else {
                self.output_white[i]
            }
        }));
        let input_scale = Vec4::ONE / (input_white - self.input_black);
        BloomConstants {
            thresholds: Vec4::new(
                self.rgb_high.w - self.rgb_low.w * self.rgb_high.w,
                self.y_high.w - self.y_low.w * self.y_high.w,
                self.rgb_high.w,
                self.y_high.w,
            ),
            input_scale,
            input_bias: -(input_scale * self.input_black),
            gamma: self.input_gamma,
            output_scale: output_white - self.output_black,
            output_bias: self.output_black,
            rgb_high: self.rgb_high,
            rgb_low: self.rgb_low,
            y_high: self.y_high,
            y_low: self.y_low,
            step: Vec4::new(1.0 / extent.x as f32, 1.0 / extent.y as f32, 0.0, 0.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct NativeFilmSettings {
    pub controls: NativeFilmControls,
    pub lut_banks: [u32; 2],
    pub lut_weight: f32,
    pub color_matrix: [Vec4; 3],
}
impl NativeFilmSettings {
    pub fn ordinary(controls: NativeFilmControls) -> Self {
        Self {
            controls,
            lut_banks: [0, 0],
            lut_weight: 1.0,
            color_matrix: [Vec4::X, Vec4::Y, Vec4::Z],
        }
    }
    fn lut_constants(self) -> FilmConstants {
        let c = self.controls;
        let mut start = c.ramp_start;
        let mut end = c.ramp_end;
        if end.x <= start.x {
            end.x = start.x + 0.000244140625;
        }
        if end.y <= start.y {
            start.y = end.y - 0.000244140625;
        }
        if end.z <= start.z {
            start.z = end.z - 0.000244140625;
        }
        if start.w <= end.z {
            start.w = end.z + 0.000244140625;
        }
        if end.w <= start.w {
            end.w = start.w + 0.000244140625;
        }
        let ramp_a = Vec4::ONE
            / Vec4::new(
                start.x - end.x,
                end.y - start.y,
                end.z - start.z,
                start.w - end.w,
            );
        let ramp_b = -(ramp_a * Vec4::new(end.x, start.y, start.z, end.w));
        let sum = c.film_saturation.x + c.film_saturation.y + c.film_saturation.z;
        FilmConstants {
            ramp_a,
            ramp_b,
            red_rows: [c.shadow_red, c.mid_red, c.high_red],
            green_rows: [c.shadow_green, c.mid_green, c.high_green],
            blue_rows: [c.shadow_blue, c.mid_blue, c.high_blue],
            gamma: c.film_gamma,
            saturation: (c.film_saturation.truncate() / sum).extend(c.film_saturation.w),
            blend: c.film_blend,
            banks: Vec4::new(
                self.lut_banks[0] as f32,
                self.lut_banks[1] as f32,
                self.lut_weight,
                1.0 - self.lut_weight,
            ),
            color_matrix: self.color_matrix,
        }
    }
}

#[derive(Clone, Copy, PartialEq, ShaderType)]
struct BloomConstants {
    thresholds: Vec4,
    input_scale: Vec4,
    input_bias: Vec4,
    gamma: Vec4,
    output_scale: Vec4,
    output_bias: Vec4,
    rgb_high: Vec4,
    rgb_low: Vec4,
    y_high: Vec4,
    y_low: Vec4,
    step: Vec4,
}
#[derive(Clone, Copy, PartialEq, ShaderType)]
struct FilmConstants {
    ramp_a: Vec4,
    ramp_b: Vec4,
    red_rows: [Vec4; 3],
    green_rows: [Vec4; 3],
    blue_rows: [Vec4; 3],
    gamma: Vec4,
    saturation: Vec4,
    blend: Vec4,
    banks: Vec4,
    color_matrix: [Vec4; 3],
}

/// Bloom starts at quarter resolution relative to a 720p reference. During
/// a panel resize even a valid view can yield an empty mip or exceed the GPU
/// texture limit. Clamp the top level while preserving the halving ratio.
fn bloom_extents(scene: UVec2, max_width: u32) -> [UVec2; 3] {
    assert!(scene.x > 0 && scene.y > 0);
    let width = ((scene.x as f32 / scene.y as f32) * 180.0) as u32;
    let high = UVec2::new(width.clamp(4, max_width), 180);
    [high, high / 2, high / 4]
}

#[test]
fn resizing_editor_panels_keeps_bloom_mips_within_device_limits() {
    assert_eq!(
        bloom_extents(UVec2::new(1920, 1080), 8192),
        [
            UVec2::new(320, 180),
            UVec2::new(160, 90),
            UVec2::new(80, 45)
        ]
    );
    assert_eq!(bloom_extents(UVec2::new(32, 2160), 8192)[2].x, 1);
    assert_eq!(bloom_extents(UVec2::new(3840, 32), 8192)[0].x, 8192);
}

pub(crate) struct NativeFilmPlugin;
impl Plugin for NativeFilmPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "native_film_bloom.wesl");
        embedded_asset!(app, "native_film_lut.wesl");
        embedded_asset!(app, "native_film_apply.wesl");
        let shaders = FilmShaders {
            bloom: load_embedded_asset!(app, "native_film_bloom.wesl"),
            lut: load_embedded_asset!(app, "native_film_lut.wesl"),
            apply: load_embedded_asset!(app, "native_film_apply.wesl"),
        };
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render
                .insert_resource(shaders)
                .add_systems(RenderStartup, initialize_pipeline);
        }
    }
}
#[derive(Resource)]
struct FilmShaders {
    bloom: Handle<Shader>,
    lut: Handle<Shader>,
    apply: Handle<Shader>,
}
fn initialize_pipeline(
    mut commands: Commands,
    device: Res<RenderDevice>,
    cache: Res<PipelineCache>,
    fullscreen: Res<FullscreenShader>,
    shaders: Res<FilmShaders>,
) {
    commands.insert_resource(NativeFilmPipeline::new(
        &device,
        &cache,
        &fullscreen,
        &shaders,
    ));
}

#[derive(Resource)]
pub(crate) struct NativeFilmPipeline {
    single_layout: BindGroupLayout,
    combine_layout: BindGroupLayout,
    lut_layout: BindGroupLayout,
    apply_layout: BindGroupLayout,
    sampler: Sampler,
    pipelines: [CachedRenderPipelineId; 7],
}
impl NativeFilmPipeline {
    fn new(
        device: &RenderDevice,
        cache: &PipelineCache,
        fullscreen: &FullscreenShader,
        shaders: &FilmShaders,
    ) -> Self {
        let single = BindGroupLayoutDescriptor::new(
            "native bloom image and controls",
            &BindGroupLayoutEntries::sequential(
                ShaderStages::FRAGMENT,
                (
                    texture_2d(TextureSampleType::Float { filterable: true }),
                    sampler(SamplerBindingType::Filtering),
                    uniform_buffer::<BloomConstants>(false),
                ),
            ),
        );
        let mut combined = single.entries.to_vec();
        combined.push(
            texture_2d(TextureSampleType::Float { filterable: true })
                .build(3, ShaderStages::FRAGMENT),
        );
        let combine = BindGroupLayoutDescriptor::new("native bloom high and low", &combined);
        let lut = BindGroupLayoutDescriptor::new(
            "native authored LUT and film controls",
            &BindGroupLayoutEntries::sequential(
                ShaderStages::FRAGMENT,
                (
                    texture_2d(TextureSampleType::Float { filterable: false }),
                    uniform_buffer::<FilmConstants>(false),
                ),
            ),
        );
        let apply = BindGroupLayoutDescriptor::new(
            "native bloom/shoulder/LUT apply",
            &BindGroupLayoutEntries::sequential(
                ShaderStages::FRAGMENT,
                (
                    texture_2d(TextureSampleType::Float { filterable: true }),
                    sampler(SamplerBindingType::Filtering),
                    texture_2d(TextureSampleType::Float { filterable: true }),
                    texture_2d(TextureSampleType::Float { filterable: true }),
                    uniform_buffer::<NativeFilmEffects>(false),
                    texture_2d(TextureSampleType::Float { filterable: true }),
                    texture_2d(TextureSampleType::Float { filterable: true }),
                ),
            ),
        );
        let entries = [
            "downsample",
            "convolution",
            "blur_y",
            "blur_x",
            "combine",
            "generate",
            "apply",
        ];
        let pipelines = std::array::from_fn(|i| {
            let (layout, shader, format) = match i {
                4 => (&combine, &shaders.bloom, TextureFormat::Rgba16Float),
                5 => (&lut, &shaders.lut, TextureFormat::Rgb10a2Unorm),
                6 => (&apply, &shaders.apply, TextureFormat::Rgba8Unorm),
                _ => (&single, &shaders.bloom, TextureFormat::Rgba16Float),
            };
            cache.queue_render_pipeline(RenderPipelineDescriptor {
                label: Some(format!("native film {}", entries[i]).into()),
                layout: vec![layout.clone()],
                vertex: fullscreen.to_vertex_state(),
                fragment: Some(FragmentState {
                    shader: shader.clone(),
                    entry_point: Some(entries[i].into()),
                    targets: vec![Some(ColorTargetState {
                        format,
                        blend: None,
                        write_mask: ColorWrites::ALL,
                    })],
                    ..default()
                }),
                ..default()
            })
        });
        Self {
            single_layout: cache.get_bind_group_layout(&single),
            combine_layout: cache.get_bind_group_layout(&combine),
            lut_layout: cache.get_bind_group_layout(&lut),
            apply_layout: cache.get_bind_group_layout(&apply),
            pipelines,
            sampler: device.create_sampler(&SamplerDescriptor {
                label: Some("native code sampler0x62"),
                address_mode_u: AddressMode::ClampToEdge,
                address_mode_v: AddressMode::ClampToEdge,
                address_mode_w: AddressMode::Repeat,
                mag_filter: FilterMode::Linear,
                min_filter: FilterMode::Linear,
                mipmap_filter: MipmapFilterMode::Nearest,
                lod_min_clamp: 0.0,
                lod_max_clamp: 0.0,
                ..default()
            }),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType)]
pub(crate) struct NativeFilmEffects {
    pub warp: Vec4,
    pub screen: Vec4,
}

#[derive(Clone, Copy)]
pub(crate) struct FilmInputs<'a> {
    pub authored: &'a GpuImage,
    pub overlay: [&'a TextureView; 2],
    pub effects: NativeFilmEffects,
    pub settings: NativeFilmSettings,
}

#[derive(Component)]
pub(crate) struct NativeFilmView {
    scene_extent: UVec2,
    input: TextureViewId,
    authored: TextureViewId,
    settings: NativeFilmSettings,
    bloom: [TextureView; 5],
    lut: TextureView,
    passes: [BindGroup; 7],
    controls: UniformBuffer<BloomConstants>,
    film: UniformBuffer<FilmConstants>,
    effects: UniformBuffer<NativeFilmEffects>,
    overlay: [TextureViewId; 2],
    lut_group: BindGroup,
    apply_group: BindGroup,
    lut_dirty: bool,
}

impl NativeFilmView {
    pub fn new(
        device: &RenderDevice,
        queue: &RenderQueue,
        pipeline: &NativeFilmPipeline,
        input: &TextureView,
        scene_extent: UVec2,
        assets: FilmInputs<'_>,
    ) -> Result<Self, String> {
        let FilmInputs {
            authored,
            settings,
            overlay,
            ..
        } = assets;
        validate_inputs(scene_extent, authored, settings)?;
        let sizes = bloom_extents(scene_extent, device.limits().max_texture_dimension_2d);
        let bloom = std::array::from_fn(|i| {
            let size = sizes[match i {
                0 => 0,
                1 | 2 => 1,
                _ => 2,
            }];
            texture(
                device,
                size,
                TextureFormat::Rgba16Float,
                "native bloom pyramid",
            )
        });
        let lut = texture(
            device,
            UVec2::new(1024, 32),
            TextureFormat::Rgb10a2Unorm,
            "native generated film LUT",
        );
        let upload = |extent| {
            let mut buffer = UniformBuffer::from(settings.controls.bloom_constants(extent));
            buffer.write_buffer(device, queue);
            buffer
        };
        let controls = upload(scene_extent);
        // Convolution and blur only read the step for their fixed pyramid level.
        let [high, mid, low] = sizes.map(upload);
        let pass_controls = [&controls, &high, &low, &low, &controls, &mid, &mid];
        let sources = [
            input, &bloom[0], &bloom[1], &bloom[4], &bloom[1], &bloom[2], &bloom[1],
        ];
        let passes = std::array::from_fn(|i| {
            bloom_group(
                device,
                pipeline,
                sources[i],
                pass_controls[i],
                (i == 4).then_some(&bloom[3]),
            )
        });
        let mut film = UniformBuffer::from(settings.lut_constants());
        film.write_buffer(device, queue);
        let lut_group = lut_group(device, pipeline, authored, &film);
        let mut effects = UniformBuffer::from(assets.effects);
        effects.write_buffer(device, queue);
        let apply_group = apply_group(device, pipeline, input, &bloom[2], &lut, &effects, overlay);
        Ok(Self {
            scene_extent,
            input: input.id(),
            authored: authored.texture_view.id(),
            settings,
            bloom,
            lut,
            passes,
            controls,
            film,
            effects,
            overlay: overlay.map(TextureView::id),
            lut_group,
            apply_group,
            lut_dirty: true,
        })
    }

    pub fn update(
        &mut self,
        device: &RenderDevice,
        queue: &RenderQueue,
        pipeline: &NativeFilmPipeline,
        input: &TextureView,
        scene_extent: UVec2,
        assets: FilmInputs<'_>,
    ) -> Result<(), String> {
        let FilmInputs {
            authored,
            settings,
            overlay,
            effects,
        } = assets;
        if settings != self.settings
            || scene_extent != self.scene_extent
            || authored.texture_view.id() != self.authored
        {
            validate_inputs(scene_extent, authored, settings)?;
        }
        if scene_extent != self.scene_extent
            && bloom_extents(scene_extent, device.limits().max_texture_dimension_2d)[0].x
                != self.bloom[0].texture().width()
        {
            *self = Self::new(device, queue, pipeline, input, scene_extent, assets)?;
            return Ok(());
        }
        if settings.controls != self.settings.controls || scene_extent != self.scene_extent {
            let controls = settings.controls.bloom_constants(scene_extent);
            if *self.controls.get() != controls {
                self.controls.set(controls);
                self.controls.write_buffer(device, queue);
            }
        }
        if settings != self.settings {
            let film = settings.lut_constants();
            if *self.film.get() != film {
                self.film.set(film);
                self.film.write_buffer(device, queue);
                self.lut_dirty = true;
            }
        }
        if authored.texture_view.id() != self.authored {
            self.lut_group = lut_group(device, pipeline, authored, &self.film);
            self.lut_dirty = true;
        }
        if effects != *self.effects.get() {
            self.effects.set(effects);
            self.effects.write_buffer(device, queue);
        }
        if input.id() != self.input {
            self.passes[0] = bloom_group(device, pipeline, input, &self.controls, None);
        }
        if input.id() != self.input || overlay.map(TextureView::id) != self.overlay {
            self.overlay = overlay.map(TextureView::id);
            self.apply_group = apply_group(
                device,
                pipeline,
                input,
                &self.bloom[2],
                &self.lut,
                &self.effects,
                overlay,
            );
        }
        self.scene_extent = scene_extent;
        self.input = input.id();
        self.authored = authored.texture_view.id();
        self.settings = settings;
        Ok(())
    }

    pub fn render(
        &mut self,
        context: &mut RenderContext,
        pipeline: &NativeFilmPipeline,
        cache: &PipelineCache,
        destination: &TextureView,
    ) -> bool {
        let [
            Some(down),
            Some(convolution),
            Some(blur_y),
            Some(blur_x),
            Some(combine),
            Some(generate),
            Some(apply),
        ] = pipeline.pipelines.map(|id| cache.get_render_pipeline(id))
        else {
            return false;
        };
        let programs = [down, convolution, blur_y, blur_x, combine, generate, apply];
        if self.lut_dirty {
            draw(
                context,
                &self.lut,
                programs[5],
                &self.lut_group,
                "native film LUT generation",
            );
            self.lut_dirty = false;
        }
        // The native mip 4 downsample is overwritten before its first read.
        let targets = [0, 1, 4, 3, 2, 1, 2];
        let programs_by_pass = [0, 1, 2, 3, 4, 2, 3];
        for i in 0..7 {
            draw(
                context,
                &self.bloom[targets[i]],
                programs[programs_by_pass[i]],
                &self.passes[i],
                "native source bloom",
            );
        }
        draw(
            context,
            destination,
            programs[6],
            &self.apply_group,
            "native bloom shoulder and film",
        );
        true
    }
}

fn validate_inputs(
    scene: UVec2,
    authored: &GpuImage,
    settings: NativeFilmSettings,
) -> Result<(), String> {
    if scene.min_element() == 0 {
        return Err("native film requires a nonempty source view".into());
    }
    let d = &authored.texture_descriptor;
    if d.size.width != 1024
        || !matches!(d.size.height, 64 | 96)
        || d.size.depth_or_array_layers != 1
        || d.format != TextureFormat::Rgba8Unorm
        || d.dimension != TextureDimension::D2
        || d.sample_count != 1
        || d.mip_level_count != 1
    {
        return Err(
            "native film requires a 1024-wide RGBA8_UNORM source LUT with two or three 32-row banks".into(),
        );
    }
    if settings
        .lut_banks
        .iter()
        .any(|bank| *bank >= d.size.height / 32)
        || !settings.lut_weight.is_finite()
        || !(0.0..=1.0).contains(&settings.lut_weight)
    {
        return Err("native film LUT selection is outside its source banks".into());
    }
    let c = settings.lut_constants();
    let source = settings.controls;
    let fields = [
        source.input_black,
        source.input_white,
        source.input_gamma,
        source.output_black,
        source.output_white,
        source.rgb_high,
        source.rgb_low,
        source.y_high,
        source.y_low,
        source.ramp_start,
        source.ramp_end,
        source.shadow_red,
        source.shadow_green,
        source.shadow_blue,
        source.mid_red,
        source.mid_green,
        source.mid_blue,
        source.high_red,
        source.high_green,
        source.high_blue,
        source.film_gamma,
        source.film_saturation,
        source.film_blend,
    ];
    let bloom = source.bloom_constants(scene);
    if !c.ramp_a.is_finite()
        || !c.ramp_b.is_finite()
        || !c.saturation.is_finite()
        || fields.iter().any(|field| !field.is_finite())
        || !bloom.input_scale.is_finite()
        || !bloom.output_scale.is_finite()
        || settings.color_matrix.iter().any(|row| !row.is_finite())
    {
        return Err("native film controls produce invalid required code constants".into());
    }
    Ok(())
}
fn texture(
    device: &RenderDevice,
    size: UVec2,
    format: TextureFormat,
    label: &'static str,
) -> TextureView {
    device
        .create_texture(&TextureDescriptor {
            label: Some(label),
            size: Extent3d {
                width: size.x,
                height: size.y,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            #[cfg(feature = "renzora")]
            texture_binding_view_dimension: None,
            view_formats: &[],
        })
        .create_view(&TextureViewDescriptor::default())
}
fn bloom_group(
    device: &RenderDevice,
    pipeline: &NativeFilmPipeline,
    source: &TextureView,
    controls: &UniformBuffer<BloomConstants>,
    low: Option<&TextureView>,
) -> BindGroup {
    let mut entries =
        BindGroupEntries::sequential((source, &pipeline.sampler, controls.binding().unwrap()))
            .to_vec();
    if let Some(low) = low {
        entries.push(BindGroupEntry {
            binding: 3,
            resource: BindingResource::TextureView(low),
        });
    }
    device.create_bind_group(
        "native bloom inputs",
        if low.is_some() {
            &pipeline.combine_layout
        } else {
            &pipeline.single_layout
        },
        &entries,
    )
}
fn lut_group(
    device: &RenderDevice,
    pipeline: &NativeFilmPipeline,
    authored: &GpuImage,
    film: &UniformBuffer<FilmConstants>,
) -> BindGroup {
    device.create_bind_group(
        "native authored film input",
        &pipeline.lut_layout,
        &BindGroupEntries::sequential((&authored.texture_view, film.binding().unwrap())),
    )
}
fn apply_group(
    device: &RenderDevice,
    pipeline: &NativeFilmPipeline,
    input: &TextureView,
    bloom: &TextureView,
    lut: &TextureView,
    effects: &UniformBuffer<NativeFilmEffects>,
    [layer, detail]: [&TextureView; 2],
) -> BindGroup {
    device.create_bind_group(
        "native final film inputs",
        &pipeline.apply_layout,
        &BindGroupEntries::sequential((
            input,
            &pipeline.sampler,
            bloom,
            lut,
            effects.binding().unwrap(),
            layer,
            detail,
        )),
    )
}
fn draw(
    context: &mut RenderContext,
    destination: &TextureView,
    pipeline: &RenderPipeline,
    inputs: &BindGroup,
    label: &'static str,
) {
    let attachments = [Some(RenderPassColorAttachment {
        view: destination,
        depth_slice: None,
        resolve_target: None,
        ops: Operations {
            load: LoadOp::Clear(Default::default()),
            store: StoreOp::Store,
        },
    })];
    let mut pass = context
        .command_encoder()
        .begin_render_pass(&RenderPassDescriptor {
            label: Some(label),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, inputs, &[]);
    pass.draw(0..3, 0..1);
}
