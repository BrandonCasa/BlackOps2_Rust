use super::*;
use crate::hud::native;

#[derive(Component)]
pub(super) struct Scope(pub(super) ContentId);

pub(super) fn install(app: &mut App) {
    app.add_systems(
        OnEnter(GameState::StartingSession),
        setup.in_set(crate::session::SessionSetup::Player),
    );
}

fn setup(
    mut commands: Commands,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    camera: Single<Entity, With<crate::rendering::display::GameUiCamera>>,
) {
    for asset in game
        .content
        .ui_assets
        .iter()
        .filter(|a| a.id.0.starts_with("ui.scope_overlay_"))
    {
        // The original 480 x 480 overlay fills the height of the 480-line
        // interface. Keep its aperture circular and cover any extra width.
        let side = || {
            (
                Node {
                    flex_grow: 1.,
                    height: percent(100.),
                    ..default()
                },
                BackgroundColor(Color::BLACK),
                Pickable::IGNORE,
            )
        };
        commands
            .spawn((
                Scope(asset.id.clone()),
                SessionEntity,
                PlayerOverlay,
                native::NativeUiRoot,
                UiTargetCamera(*camera),
                GlobalZIndex(10),
                Visibility::Hidden,
                Pickable::IGNORE,
                Node {
                    position_type: PositionType::Absolute,
                    width: percent(100.),
                    height: percent(100.),
                    justify_content: JustifyContent::Center,
                    ..default()
                },
            ))
            .with_children(|parent| {
                parent.spawn(side());
                parent.spawn((
                    ImageNode {
                        image: native::load_image(&server, asset),
                        image_mode: NodeImageMode::Stretch,
                        ..default()
                    },
                    Node {
                        width: vh(100.),
                        height: percent(100.),
                        flex_shrink: 0.,
                        ..default()
                    },
                    Pickable::IGNORE,
                ));
                parent.spawn(side());
            });
    }
}

pub(super) fn active<'a>(
    inventory: &WeaponInventory,
    weapon: &'a WeaponDefinition,
    offhand: bool,
) -> Option<&'a ContentId> {
    if offhand || inventory.ads < 1. {
        return None;
    }
    inventory.ads_overlay(weapon)
}

#[test]
fn overlay_follows_the_selected_optic_and_releases_with_aim() {
    #[derive(serde::Deserialize)]
    struct Catalog {
        weapons: Vec<WeaponDefinition>,
        ui_assets: Vec<crate::origins::UiAsset>,
    }
    let catalog: Catalog =
        crate::origins::read(std::path::Path::new("gameplay/origins/weapons.json"));
    let lookup = |name: &str| catalog.weapons.iter().find(|w| w.id.0 == name).unwrap();
    let dsr = lookup("weapon.dsr50_upgraded_zm");
    let mut inventory = WeaponInventory::default();
    inventory.grant(dsr).unwrap();
    for (attachment, id) in [
        ("vzoom", "ui.scope_overlay_vzoom"),
        ("silencer", "ui.scope_overlay_dsr50"),
    ] {
        inventory.set_attachment(&dsr.id, Some(attachment.into()));
        inventory.ads = 1.;
        let scope = active(&inventory, dsr, false).unwrap();
        assert_eq!(scope.0, id);
        assert!(catalog.ui_assets.iter().any(|a| &a.id == scope));
        assert!(active(&inventory, dsr, true).is_none());
        inventory.ads = 0.99;
        assert!(active(&inventory, dsr, false).is_none());
    }
    inventory.ads = 1.;
    inventory.set_attachment(&dsr.id, Some("is".into()));
    assert!(active(&inventory, dsr, false).is_none());
    for name in ["weapon.c96_upgraded_zm", "weapon.ballista_zm"] {
        let weapon = lookup(name);
        let mut inventory = WeaponInventory::default();
        inventory.grant(weapon).unwrap();
        inventory.ads = 1.;
        assert!(active(&inventory, weapon, false).is_none());
    }
}
