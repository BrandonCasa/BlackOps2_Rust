use bevy::{
    ecs::entity::EntityHashMap,
    image::{
        ImageAddressMode, ImageFilterMode, ImageLoaderSettings, ImageSampler,
        ImageSamplerDescriptor,
    },
    prelude::*,
};
use std::collections::BTreeMap;

#[derive(Component, Clone, PartialEq)]
pub(crate) struct NativeText {
    pub value: String,
    pub size: f32,
    pub color: Color,
    pub style: &'static str,
    pub align: Justify,
}
impl NativeText {
    pub fn new(value: impl Into<String>, size: f32) -> Self {
        Self {
            value: value.into(),
            size,
            color: Color::WHITE,
            style: "small",
            align: Justify::Left,
        }
    }
    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }
    pub fn centered(mut self) -> Self {
        self.align = Justify::Center;
        self
    }
}

#[derive(Component, Default)]
pub(crate) struct NativeUiRoot;
#[derive(Component, Default)]
#[require(NativeUiRoot)]
pub(crate) struct Canvas;
#[derive(Component)]
pub(crate) struct Opacity(pub f32);
#[derive(Resource, Default)]
struct FadeCache(EntityHashMap<[(Vec4, Vec4); 6]>);
#[derive(Component)]
pub(crate) struct SafeAnchor {
    pub x: f32,
    pub side: f32,
}
impl SafeAnchor {
    pub fn left(x: f32) -> Self {
        Self { x, side: -1. }
    }
    pub fn right(x: f32) -> Self {
        Self { x, side: 1. }
    }
}
#[derive(Component)]
struct Glyph;
#[derive(Component)]
struct Rendered {
    label: NativeText,
    auto_width: Option<f32>,
    auto_height: Option<f32>,
}
#[derive(Component)]
struct FontAtlas {
    style: &'static str,
    image: Handle<Image>,
}

pub(crate) fn install(app: &mut App) {
    // Renzora owns .svg loading and reads the staged .svg.toml settings.
    #[cfg(not(feature = "renzora"))]
    app.init_asset_loader::<super::svg::SvgLoader>();
    app.init_resource::<FadeCache>().add_systems(
        PostUpdate,
        (resize, render, fade)
            .chain()
            .before(bevy::ui::UiSystems::Layout),
    );
}

fn fade(
    mut cache: ResMut<FadeCache>,
    ancestry: Query<(Option<&ChildOf>, Option<&Opacity>, Has<NativeUiRoot>)>,
    mut nodes: Query<(
        Entity,
        AnyOf<(&mut ImageNode, &mut BackgroundColor, &mut BorderColor)>,
    )>,
) {
    for (entity, (image, background, border)) in &mut nodes {
        let mut current = Some(entity);
        let mut alpha = 1.;
        let mut native = false;
        while let Some(entity) = current {
            let Ok((parent, opacity, root)) = ancestry.get(entity) else {
                break;
            };
            native |= root;
            if let Some(opacity) = opacity {
                alpha *= opacity.0;
            }
            current = parent.map(ChildOf::parent);
        }
        if !native {
            continue;
        }
        // Share one ancestry walk and cache lookup, but keep each color's unfaded channels.
        let colors = cache.0.entry(entity).or_default();
        let mut apply = |kind: usize, color: Color| {
            let input = color.to_linear().to_vec4();
            let (base, applied) = &mut colors[kind];
            for channel in 0..4 {
                if input[channel] != applied[channel] {
                    base[channel] = input[channel];
                }
            }
            let mut value = *base;
            value.w *= alpha;
            let packed = packed_rgba(value);
            *applied = packed;
            (input != packed).then(|| Color::linear_rgba(packed.x, packed.y, packed.z, packed.w))
        };
        if let Some(mut image) = image
            && let Some(color) = apply(0, image.color)
        {
            image.color = color;
        }
        if let Some(mut background) = background
            && let Some(color) = apply(1, background.0)
        {
            background.0 = color;
        }
        let Some(mut border) = border else { continue };
        for (kind, color) in [
            (2, border.top),
            (3, border.right),
            (4, border.bottom),
            (5, border.left),
        ] {
            if let Some(color) = apply(kind, color) {
                match kind {
                    2 => border.top = color,
                    3 => border.right = color,
                    4 => border.bottom = color,
                    _ => border.left = color,
                }
            }
        }
    }
    cache.0.retain(|entity, _| ancestry.contains(*entity));
}

fn packed_channel(value: f32) -> u8 {
    let scaled = value * 255.;
    let biased = scaled + 0.5;
    let rounded = (biased - f32::from_bits(0x3eff_fffd)).round_ties_even();
    // CVTPS2DQ returns INT_MIN on overflow or nonfinite input.
    let integer = if !rounded.is_finite() || !(-2147483648. ..2147483648.).contains(&rounded) {
        i32::MIN
    } else {
        rounded as i32
    };
    integer.clamp(0, 255) as u8
}
pub(crate) fn packed_rgba(value: Vec4) -> Vec4 {
    Vec4::from_array(
        value
            .to_array()
            .map(|channel| f32::from(packed_channel(channel)) / 255.),
    )
}

pub(crate) fn rect(x: f32, y: f32, width: f32, height: f32) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: px(x),
        top: px(y),
        width: px(width),
        height: px(height),
        ..default()
    }
}

pub(crate) fn image(
    game: &crate::assets::GameDefinition,
    server: &AssetServer,
    name: &str,
) -> ImageNode {
    let id = format!("ui.{name}");
    let asset = game
        .content
        .ui_assets
        .iter()
        .find(|asset| asset.id.0 == id)
        .unwrap_or_else(|| panic!("required HUD image {id} is missing from the UI catalog"));
    ImageNode::new(load_image(server, asset))
}

pub(crate) fn load_image(
    server: &AssetServer,
    asset: &crate::origins::content::UiAsset,
) -> Handle<Image> {
    if asset.path.ends_with(".svg") {
        return server.load(asset.path.clone());
    }
    let Some(source) = &asset.sampler else {
        return server.load(asset.path.clone());
    };
    let material = asset
        .material
        .as_deref()
        .expect("UI sampler requires its original material identity");
    assert!(
        !matches!(
            material,
            "hud_icon_m249saw_mounted"
                | "hud_mp_firerate_auto"
                | "hud_mp_firerate_bolt"
                | "hud_mp_firerate_pump"
                | "zm_tm_wth_dog"
                | "fonts/720/gamefonts_pc_glow"
        ),
        "Add original UiMaterial shader/blend for {material} before using it"
    );
    let filter = match source.filter.as_str() {
        "nearest" => ImageFilterMode::Nearest,
        "linear" => ImageFilterMode::Linear,
        other => panic!("Unsupported original UI filter {other} for {material}"),
    };
    let (mip, max_lod) = match source.mip_map.as_str() {
        "disabled" => (ImageFilterMode::Nearest, 0.),
        "nearest" => (ImageFilterMode::Nearest, 32.),
        "linear" => (ImageFilterMode::Linear, 32.),
        other => panic!("Unsupported original UI mip sampler {other} for {material}"),
    };
    let addressing = |clamp| {
        if clamp {
            ImageAddressMode::ClampToEdge
        } else {
            ImageAddressMode::Repeat
        }
    };
    let sampler = ImageSamplerDescriptor {
        address_mode_u: addressing(source.clamp_u),
        address_mode_v: addressing(source.clamp_v),
        address_mode_w: addressing(source.clamp_w),
        mag_filter: filter,
        min_filter: filter,
        mipmap_filter: mip,
        lod_max_clamp: max_lod,
        ..default()
    };
    server
        .load_builder()
        .with_settings(move |settings: &mut ImageLoaderSettings| {
            settings.is_srgb = false;
            settings.sampler = ImageSampler::Descriptor(sampler.clone());
        })
        // The Barrett scope's source image has a literal "#0" in its filename.
        .load(std::path::PathBuf::from(&asset.path))
}

fn resize(
    cameras: Query<&Camera, With<crate::rendering::display::GameUiCamera>>,
    scale: Res<UiScale>,
    mut roots: Query<(&mut Node, &mut UiTransform), With<Canvas>>,
    mut anchors: Query<(&SafeAnchor, &mut Node), Without<Canvas>>,
) {
    let Some(size) = cameras
        .single()
        .ok()
        .and_then(Camera::logical_viewport_size)
    else {
        return;
    };
    let size = size / scale.0;
    if !size.is_finite() || size.min_element() <= 0. {
        return;
    }
    let factor = size.y / 720.;
    for (mut node, mut transform) in &mut roots {
        let left = (size.x - 1280.) * 0.5;
        let top = (size.y - 720.) * 0.5;
        node.set_if_neq(rect(left, top, 1280., 720.));
        let scale = Vec2::splat(factor);
        if transform.scale != scale {
            transform.scale = scale;
        }
    }
    let offset = (size.x / factor - 1280.) * 0.5;
    for (anchor, mut node) in &mut anchors {
        let left = px(anchor.x + anchor.side * offset);
        if node.left != left {
            node.left = left;
        }
    }
}

fn render(
    mut commands: Commands,
    game: Option<Res<crate::assets::GameDefinition>>,
    server: Res<AssetServer>,
    images: Res<Assets<Image>>,
    mut labels: Query<
        (
            Entity,
            &NativeText,
            &mut Node,
            Option<&mut Rendered>,
            Option<&Children>,
            Option<&FontAtlas>,
        ),
        Without<Glyph>,
    >,
    glyphs: Query<(), With<Glyph>>,
    mut glyph_nodes: Query<(&mut Node, &mut ImageNode), With<Glyph>>,
) {
    let Some(game) = game else { return };
    if !labels
        .iter()
        .any(|(_, label, _, rendered, _, _)| rendered.is_none_or(|r| r.label != *label))
    {
        return;
    }
    let mut fonts = BTreeMap::new();
    for (entity, label, mut node, mut rendered, children, atlas) in &mut labels {
        if rendered.as_deref().is_some_and(|r| r.label == *label) {
            continue;
        }
        if let Some(rendered) = rendered.as_deref_mut()
            && rendered.label.value == label.value
            && rendered.label.size == label.size
            && rendered.label.style == label.style
            && rendered.label.align == label.align
        {
            for child in children.into_iter().flat_map(|children| children.iter()) {
                if let Ok((_, mut image)) = glyph_nodes.get_mut(child)
                    && image.color != label.color
                {
                    image.color = label.color;
                }
            }
            rendered.label.color = label.color;
            continue;
        }
        let (asset, font, metrics) = fonts.entry(label.style).or_insert_with(|| {
            let font_id = format!("ui.font.{}", label.style);
            let asset = game
                .content
                .ui_assets
                .iter()
                .find(|asset| asset.id.0 == font_id)
                .unwrap_or_else(|| {
                    panic!("required HUD font {font_id} is missing from the UI catalog")
                });
            let font = asset.font.as_ref().expect("required HUD font metrics");
            let metrics: BTreeMap<_, _> = font
                .glyphs
                .iter()
                .filter_map(|glyph| char::from_u32(glyph.codepoint).map(|letter| (letter, glyph)))
                .collect();
            (asset, font, metrics)
        });
        let texture = if let Some(atlas) = atlas.filter(|atlas| atlas.style == label.style) {
            atlas.image.clone()
        } else {
            let image = server.load(asset.path.clone());
            commands.entity(entity).insert(FontAtlas {
                style: label.style,
                image: image.clone(),
            });
            image
        };
        let Some(atlas) = images.get(&texture) else {
            continue;
        };
        let atlas_scale = atlas.size_f32() / Vec2::from_array(font.atlas);
        let auto_width = node.width == Val::Auto
            || rendered
                .as_deref()
                .and_then(|r| r.auto_width)
                .is_some_and(|width| node.width == px(width));
        let auto_height = node.height == Val::Auto
            || rendered
                .as_deref()
                .and_then(|r| r.auto_height)
                .is_some_and(|height| node.height == px(height));
        let factor = label.size / font.height;
        let advance = |text: &str| {
            text.chars()
                .filter_map(|c| metrics.get(&c).or_else(|| metrics.get(&'?')))
                .map(|g| g.advance * factor)
                .sum::<f32>()
        };
        let mut lines = Vec::<String>::new();
        for source in label.value.lines() {
            if let Val::Px(width) = node.width
                && !auto_width
                && advance(source) > width
            {
                let mut line = String::new();
                for word in source.split_whitespace() {
                    let previous_len = line.len();
                    if previous_len > 0 {
                        line.push(' ');
                    }
                    line.push_str(word);
                    if advance(&line) > width && previous_len > 0 {
                        let next = line.split_off(previous_len + 1);
                        line.truncate(previous_len);
                        lines.push(std::mem::replace(&mut line, next));
                    }
                }
                lines.push(line);
            } else {
                lines.push(source.into());
            }
        }
        let widths: Vec<f32> = lines.iter().map(|line| advance(line)).collect();
        let width = if let Val::Px(width) = node.width
            && !auto_width
        {
            width
        } else {
            widths.iter().copied().fold(0., f32::max)
        };
        if auto_width && node.width != px(width) {
            node.width = px(width);
        }
        let height = label.size * lines.len().max(1) as f32;
        if auto_height && node.height != px(height) {
            node.height = px(height);
        }
        let mut existing = children
            .into_iter()
            .flat_map(|children| children.iter())
            .filter(|child| glyphs.contains(*child));
        commands.entity(entity).with_children(|parent| {
            for (line, text) in lines.iter().enumerate() {
                let mut x = match label.align {
                    Justify::Center => (width - widths[line]) * 0.5,
                    Justify::Right => width - widths[line],
                    _ => 0.,
                };
                for letter in text.chars() {
                    let Some(glyph) = metrics.get(&letter).or_else(|| metrics.get(&'?')) else {
                        continue;
                    };
                    if glyph.size[0] > 0. && glyph.size[1] > 0. {
                        let left = x + glyph.offset[0] * factor;
                        let top =
                            (font.height + glyph.offset[1]) * factor + line as f32 * label.size;
                        let node = rect(left, top, glyph.size[0] * factor, glyph.size[1] * factor);
                        let image = ImageNode {
                            image: texture.clone(),
                            color: label.color,
                            rect: Some(Rect::new(
                                glyph.rect[0] * atlas_scale.x,
                                glyph.rect[1] * atlas_scale.y,
                                glyph.rect[2] * atlas_scale.x,
                                glyph.rect[3] * atlas_scale.y,
                            )),
                            ..default()
                        };
                        if let Some(child) = existing.next() {
                            let (mut current_node, mut current_image) =
                                glyph_nodes.get_mut(child).unwrap();
                            current_node.set_if_neq(node);
                            if current_image.image != image.image
                                || current_image.color != image.color
                                || current_image.rect != image.rect
                            {
                                *current_image = image;
                            }
                        } else {
                            parent.spawn((Glyph, Pickable::IGNORE, node, image));
                        }
                    }
                    x += glyph.advance * factor;
                }
            }
        });
        for child in existing {
            commands.entity(child).despawn();
        }
        commands.entity(entity).insert((
            Rendered {
                label: label.clone(),
                auto_width: auto_width.then_some(width),
                auto_height: auto_height.then_some(height),
            },
            Pickable::IGNORE,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_fade_preserves_each_color_across_parent_opacity_changes() {
        let mut world = World::new();
        world.init_resource::<FadeCache>();
        let mut schedule = Schedule::default();
        schedule.add_systems(fade);
        let root = world.spawn((NativeUiRoot, Opacity(0.5))).id();
        let node = world
            .spawn((
                ChildOf(root),
                Opacity(0.5),
                ImageNode::default(),
                BackgroundColor(Color::linear_rgba(1., 0., 0., 0.8)),
                BorderColor {
                    top: Color::linear_rgba(0., 1., 0., 0.4),
                    right: Color::linear_rgba(0., 0., 1., 0.6),
                    ..default()
                },
            ))
            .id();
        let other = world.spawn((Opacity(0.5), ImageNode::default())).id();
        schedule.run(&mut world);
        assert_eq!(world.resource::<FadeCache>().0.len(), 1);
        assert_eq!(world.get::<ImageNode>(other).unwrap().color.alpha(), 1.);
        assert_eq!(
            world.get::<ImageNode>(node).unwrap().color.alpha(),
            64. / 255.
        );
        assert_eq!(world.get::<BackgroundColor>(node).unwrap().0.alpha(), 0.2);

        // Change just one edge while faded. The others must recover their original alpha.
        world.get_mut::<BorderColor>(node).unwrap().bottom = Color::WHITE;
        world.get_mut::<Opacity>(root).unwrap().0 = 1.;
        schedule.run(&mut world);
        let border = world.get::<BorderColor>(node).unwrap();
        assert_eq!(border.top, Color::linear_rgba(0., 1., 0., 0.2));
        assert_eq!(border.right, Color::linear_rgba(0., 0., 1., 76. / 255.));
        assert_eq!(border.bottom.alpha(), 128. / 255.);
        assert_eq!(border.left.alpha(), 0.);
        assert_eq!(world.get::<BackgroundColor>(node).unwrap().0.alpha(), 0.4);
        world.despawn(root);
        schedule.run(&mut world);
        assert!(world.resource::<FadeCache>().0.is_empty());
    }
}
