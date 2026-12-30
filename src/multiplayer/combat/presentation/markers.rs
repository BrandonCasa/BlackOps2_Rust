use super::{CombatCamera, Item, LocalPlayer, Prop, ReplicaProps, Soldier, health};
use crate::{
    input::{Action, ControlSettings, menu::MenuFont},
    life::Vitality,
    multiplayer::{
        LevelReady,
        arsenal::catalog,
        combat::{equipment::hostile, players::feet},
        menu::{HudLayer, InputBlocked},
        rules::{MatchRules, Phase},
    },
    player::Player,
};
use bevy::{prelude::*, text::FontSize};

#[derive(Component)]
struct Marker;

#[derive(Component)]
struct Crosshair;

#[derive(Component)]
struct Interaction;

#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd)]
enum Hint {
    Weapon(usize),
    Package,
    Grenade,
    Return,
}

impl Hint {
    fn label(self, controls: &ControlSettings) -> String {
        let key = controls.label(Action::Interact);
        match self {
            Self::Weapon(index) => catalog()
                .weapons
                .get(index)
                .map(|weapon| format!("[{key}]   PICK UP {}", weapon.name.to_uppercase()))
                .unwrap_or_default(),
            Self::Package => format!("[{key}]   COLLECT CARE PACKAGE"),
            Self::Grenade => "GRENADE".to_owned(),
            Self::Return => format!("[{key}]   THROW BACK"),
        }
    }
}

pub(super) fn install(app: &mut App) {
    app.add_systems(Startup, setup).add_systems(
        PostUpdate,
        update
            .after(TransformSystems::Propagate)
            .before(bevy::ui::UiSystems::Layout)
            .run_if(resource_exists::<LevelReady>),
    );
}

fn setup(mut commands: Commands, server: Res<AssetServer>, face: Res<MenuFont>) {
    commands
        .spawn((
            HudLayer,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                ..default()
            },
            GlobalZIndex(28),
            Pickable::IGNORE,
        ))
        .with_children(|root| {
            root.spawn((
                Interaction,
                Text::new(""),
                TextFont::from_font_size(FontSize::Px(20.)).with_font(face.0.clone()),
                TextColor(Color::WHITE),
                TextLayout::justify(Justify::Center),
                TextShadow {
                    offset: Vec2::splat(1.),
                    ..default()
                },
                Node {
                    position_type: PositionType::Absolute,
                    width: percent(100),
                    top: percent(56),
                    ..default()
                },
                Pickable::IGNORE,
            ));
            root.spawn((
                Crosshair,
                ImageNode::new(server.load("library://multiplayer/ui/reticle.svg")),
                Node {
                    position_type: PositionType::Absolute,
                    width: px(48),
                    height: px(48),
                    left: percent(50),
                    top: percent(50),
                    margin: UiRect::all(px(-24)),
                    ..default()
                },
                Visibility::Hidden,
                Pickable::IGNORE,
            ));
            let icon = server.load("library://multiplayer/ui/target.svg");
            for _ in 0..16 {
                root.spawn((
                    Marker,
                    ImageNode::new(icon.clone()),
                    Node {
                        position_type: PositionType::Absolute,
                        width: px(25),
                        height: px(25),
                        ..default()
                    },
                    Visibility::Hidden,
                    Pickable::IGNORE,
                ));
            }
        });
}

fn nearby(item: Prop, center: Vec3, ground: Vec3) -> Option<Hint> {
    let distance = item.position.distance_squared(center);
    match item.kind {
        Item::Frag if item.age >= 0.15 && distance < 1.8 * 1.8 => Some(Hint::Return),
        Item::Frag | Item::Semtex if distance < 6.5 * 6.5 => Some(Hint::Grenade),
        Item::CarePackage if distance < 1.8 * 1.8 => Some(Hint::Package),
        Item::Kit if item.position.distance_squared(ground) < 1.35 * 1.35 => {
            item.loot.map(Hint::Weapon)
        }
        _ => None,
    }
}

fn update(
    camera: Query<(&Camera, &GlobalTransform), With<CombatCamera>>,
    local: Query<(&Soldier, &Vitality, &Player, &Transform), With<LocalPlayer>>,
    props: Res<ReplicaProps>,
    rules: Res<MatchRules>,
    controls: Res<ControlSettings>,
    paused: Res<InputBlocked>,
    scale: Res<UiScale>,
    mut markers: Query<(&mut Node, &mut Visibility, &mut ImageNode), With<Marker>>,
    mut sight: Query<&mut Visibility, (With<Crosshair>, Without<Marker>)>,
    mut text: Query<&mut Text, With<Interaction>>,
    mut last: Local<Option<Hint>>,
) {
    let mut next = markers.iter_mut();
    let mut hint = None;
    let mut crosshair = false;
    if !paused.0
        && rules.phase == Phase::Playing
        && let Ok((soldier, vitality, player, pose)) = local.single()
        && health(vitality) > 0
        && let Ok((camera, camera_pose)) = camera.single()
    {
        crosshair = soldier.remote_camera();
        let engineer = soldier.loadout.has_perk("engineer") && !soldier.jammed();
        let ground = feet(player, pose);
        for &item in &props.0 {
            let action = nearby(item, pose.translation, ground);
            if !crosshair {
                hint = hint.max(action);
            }
            let color = if Some(item.id) == soldier.status.locked {
                Color::srgb(1., 0.82, 0.1)
            } else if matches!(action, Some(Hint::Grenade | Hint::Return))
                || (engineer
                    && !item.in_flight
                    && !matches!(
                        item.kind,
                        Item::Kit | Item::Smoke | Item::Axe | Item::Blade | Item::Dog
                    )
                    && hostile(&rules, soldier.id, item.owner))
            {
                Color::srgb(1., 0.21, 0.09)
            } else {
                continue;
            };
            if let Ok(position) = camera.world_to_viewport(camera_pose, item.position)
                && let Some((mut node, mut visible, mut icon)) = next.next()
            {
                let center = position / scale.0;
                node.left = px(center.x - 12.5);
                node.top = px(center.y - 12.5);
                icon.color = color;
                visible.set_if_neq(Visibility::Inherited);
            }
        }
    }
    for (_, mut visible, _) in next {
        visible.set_if_neq(Visibility::Hidden);
    }
    if let Ok(mut sight) = sight.single_mut() {
        sight.set_if_neq(if crosshair {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    if (*last != hint || controls.is_changed())
        && let Ok(mut text) = text.single_mut()
    {
        text.0 = hint.map_or_else(String::new, |action| action.label(&controls));
        *last = hint;
    }
}
