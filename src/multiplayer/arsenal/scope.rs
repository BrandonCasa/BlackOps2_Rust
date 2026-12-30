use crate::{
    life::Vitality,
    multiplayer::combat::{LocalPlayer, Soldier, Throw, health},
    weapons::WeaponInventory,
};
use bevy::prelude::*;

#[derive(Component)]
pub(super) struct Scope;

#[derive(Component)]
pub(super) struct Reticle(Option<String>);

pub(super) fn spawn(mut commands: Commands) {
    commands
        .spawn((
            Scope,
            Name::new("Scope"),
            GlobalZIndex(18),
            Visibility::Hidden,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100.),
                height: percent(100.),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
        ))
        .with_children(|parent| {
            let edge = || {
                (
                    Node {
                        flex_grow: 1.,
                        height: percent(100.),
                        ..default()
                    },
                    BackgroundColor(Color::BLACK),
                )
            };
            parent.spawn(edge());
            parent.spawn((
                Reticle(None),
                ImageNode::default(),
                Node {
                    width: Val::Vh(100.),
                    height: Val::Vh(100.),
                    flex_shrink: 0.,
                    ..default()
                },
            ));
            parent.spawn(edge());
        });
}

fn sight<'a>(inventory: &WeaponInventory, soldier: &'a Soldier) -> Option<&'a str> {
    let definition = inventory.definition(&soldier.weapons)?;
    inventory.ads_overlay(definition)?.0.strip_prefix("ui.")
}

pub(super) fn scoped(inventory: &WeaponInventory, soldier: &Soldier) -> bool {
    inventory.ads >= 0.96 && sight(inventory, soldier).is_some()
}

pub(super) fn update(
    server: Res<AssetServer>,
    local: Query<(&Soldier, &WeaponInventory, &Vitality, Option<&Throw>), With<LocalPlayer>>,
    mut overlay: Query<&mut Visibility, With<Scope>>,
    mut texture: Query<(&mut Reticle, &mut ImageNode)>,
) {
    let Ok(mut visible) = overlay.single_mut() else {
        return;
    };
    let mut next = Visibility::Hidden;
    if let Ok((soldier, inventory, life, throwing)) = local.single()
        && !soldier.remote_camera()
        && health(life) > 0
        && !throwing.is_some_and(Throw::busy)
        && let Some(name) = sight(inventory, soldier)
        && let Ok((mut loaded, mut image)) = texture.single_mut()
    {
        if loaded.0.as_deref() != Some(name) {
            image.image = server.load(format!("library://multiplayer/arsenal/scopes/{name}.dds"));
            loaded.0 = Some(name.to_owned());
        }
        // A newly selected overlay can still be decoding when ADS finishes.
        // Keep the view clear until the actual mask is available.
        if inventory.ads >= 0.96 && server.is_loaded_with_dependencies(image.image.id()) {
            next = Visibility::Inherited;
        }
    }
    visible.set_if_neq(next);
}

#[test]
fn full_aim_only_reveals_the_scope_after_the_mask_loads() {
    use crate::multiplayer::{arsenal::Gun, combat::tests::fixture};
    let (mut game, [player, _]) = fixture();
    let mut assets = App::new();
    assets
        .add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Image>();
    let server = assets.world().resource::<AssetServer>().clone();
    let mask = server.add(Image::default());
    let world = game.world_mut();
    world.insert_resource(server);
    let mut gun = Gun::new("dsr50_mp");
    gun.attachments.push("vzoom".into());
    let weapon = gun.definition().unwrap();
    let mut inventory = WeaponInventory::default();
    inventory.grant(&weapon).unwrap();
    inventory.ads = 1.;
    world.get_mut::<Soldier>(player).unwrap().weapons = vec![weapon];
    world.entity_mut(player).insert((LocalPlayer, inventory));
    let scope = world.spawn((Scope, Visibility::Hidden)).id();
    world.spawn((
        Reticle(Some("scope_overlay_vzoom".into())),
        ImageNode::new(mask),
    ));
    let visibility = |world: &mut World| {
        world.run_system_cached(update).unwrap();
        *world.get::<Visibility>(scope).unwrap()
    };
    assert_eq!(visibility(world), Visibility::Hidden);
    assets.update();
    assert_eq!(visibility(world), Visibility::Inherited);
    world.get_mut::<WeaponInventory>(player).unwrap().ads = 0.95;
    assert_eq!(visibility(world), Visibility::Hidden);
}
