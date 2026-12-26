use super::native::{self, rect};
use crate::{assets::GameDefinition, maps::BuriedVision, session::SessionClock};
use bevy::{
    asset::{load_internal_asset, uuid_handle},
    prelude::*,
    render::render_resource::{AsBindGroup, BlendState, RenderPipelineDescriptor},
    shader::ShaderRef,
    ui_render::ui_material::UiMaterialKey,
};

const SHADER: Handle<Shader> = uuid_handle!("96741a8f-cc2c-40b2-b79b-ed2931a47f43");

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub(super) struct Meter {
    #[texture(0)]
    #[sampler(1)]
    black: Handle<Image>,
    #[texture(2)]
    green: Handle<Image>,
    #[uniform(3)]
    frame: Vec2,
}

impl UiMaterial for Meter {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn specialize(descriptor: &mut RenderPipelineDescriptor, _: UiMaterialKey<Self>) {
        let fragment = descriptor.fragment.as_mut().unwrap();
        fragment.targets[0].as_mut().unwrap().blend =
            Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING);
    }
}

#[derive(Component)]
struct PerkGlow;

pub(super) fn install(app: &mut App) {
    load_internal_asset!(app, SHADER, "vulture.wgsl", Shader::from_wgsl);
    app.add_plugins(UiMaterialPlugin::<Meter>::default())
        .add_systems(Update, update.run_if(resource_exists::<BuriedVision>));
}

pub(super) fn spawn(
    parent: &mut ChildSpawnerCommands,
    game: &GameDefinition,
    server: &AssetServer,
    materials: &mut Assets<Meter>,
) {
    let meter = Meter {
        black: native::image(game, server, "zm_hud_stink_ani_black").image,
        green: native::image(game, server, "zm_hud_stink_ani_green").image,
        frame: Vec2::ZERO,
    };
    parent.spawn((
        MaterialNode(materials.add(meter)),
        rect(-18., -67., 72., 72.),
        ZIndex(-10),
        Visibility::Hidden,
    ));
    parent.spawn((
        PerkGlow,
        native::image(game, server, "specialty_vulture_zombies_glow"),
        rect(-18., -18., 72., 72.),
        Visibility::Hidden,
    ));
}

fn update(
    status: Res<BuriedVision>,
    time: Res<Time<Virtual>>,
    clock: Res<SessionClock>,
    mut materials: ResMut<Assets<Meter>>,
    mut meters: Query<(&MaterialNode<Meter>, &mut Visibility), Without<PerkGlow>>,
    mut glows: Query<(&mut ImageNode, &mut Visibility), With<PerkGlow>>,
) {
    let alpha = status.stink.clamp(0., 1.);
    let visibility = if alpha > 0. {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for (mut glow, mut visible) in &mut glows {
        visible.set_if_neq(visibility);
        if glow.color.alpha() != alpha {
            glow.color.set_alpha(alpha);
        }
    }
    // The two 32-cell strips each use frames 0 through 29 at 0.4 loops per second.
    let index = (clock.elapsed(&time).as_secs_f32() * 0.4).fract() * 30.;
    let frame = Vec2::new(index.floor(), alpha);
    for (handle, mut visible) in &mut meters {
        visible.set_if_neq(visibility);
        if alpha > 0.
            && materials
                .get(&handle.0)
                .is_some_and(|meter| meter.frame != frame)
        {
            materials.get_mut(&handle.0).unwrap().frame = frame;
        }
    }
}
