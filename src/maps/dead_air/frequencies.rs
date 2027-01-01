//! Station 09 vending machines. The standard purchase, bottle, perk row,
//! four-slot limit and loss rules all consume the same perk definitions.

use super::stage::exports::RigidProp;
use super::{deck, wings};
use crate::{
    GameState,
    assets::{GameDefinition, ModelLoad},
    damage::{EnemyDeath, ImpactSource},
    gameplay::GameStep,
    interactions::Usable,
    life::{LifeState, Vitality},
    origins::{
        ContentId, DamageCategory, InteractionAction, PerkDefinition, PerkFiringDefinition, PerkId,
        UiAsset,
    },
    perk_effects::CherryDefinition,
    perks::{PerkInventory, PerkMachine},
    player::Player,
    weapons::{HitRegion, WeaponInventory},
};
use avian3d::prelude::Collider;
#[cfg(feature = "renzora")]
use bevy::light as bevy_light;
use bevy::{prelude::*, render::RenderApp};

use std::f32::consts::{FRAC_PI_2, PI};

const SHORTWAVE: &str = "perk.shortwave";
const HARBOR: &str = "perk.safe_harbor";
const BRASS: &str = "perk.brass_catcher";
const SIZE: Vec3 = Vec3::new(1.24, 2.38, 0.92);

#[derive(Clone, Copy)]
struct Vendor {
    id: &'static str,
    name: &'static str,
    price: u32,
    bottle: &'static str,
    // Temporary main-map scenes until the handmade Blender exports are ready.
    cabinet_scene: &'static str,
    bottle_scene: &'static str,
    position: Vec3,
    yaw: f32,
}

const VENDORS: [Vendor; 3] = [
    Vendor {
        id: SHORTWAVE,
        name: "Shortwave Soda",
        price: 2250,
        bottle: "perk.deadshot",
        cabinet_scene: concat!(
            "embedded://",
            env!("CARGO_PKG_NAME"),
            "/maps/dead_air/art/shortwave.glb"
        ),
        bottle_scene: "model_export/t6_wpn_zmb_perk_bottle_deadshot_world_lod0.glb#Scene0",
        position: Vec3::new(-50.24, wings::RISE, 4.2),
        yaw: -FRAC_PI_2,
    },
    Vendor {
        id: HARBOR,
        name: "Safe Harbor",
        price: 2500,
        bottle: "perk.electric_cherry",
        cabinet_scene: "model_export/zombie_vending_sleight_on_lod0.glb#Scene0",
        bottle_scene: "model_export/t6_wpn_zmb_perk_bottle_cherry_world_lod0.glb#Scene0",
        position: Vec3::new(50.24, -wings::RISE, 4.2),
        yaw: FRAC_PI_2,
    },
    Vendor {
        id: BRASS,
        name: "Brass Catcher",
        price: 2000,
        bottle: "perk.double_tap",
        cabinet_scene: "model_export/zombie_vending_marathon_on_lod0.glb#Scene0",
        bottle_scene: "model_export/t6_wpn_zmb_perk_bottle_doubletap_world_lod0.glb#Scene0",
        position: deck(18., -1.55),
        yaw: PI,
    },
];

pub(super) fn sites() -> impl Iterator<Item = (&'static str, Vec3, f32)> {
    VENDORS.into_iter().map(|v| (v.id, v.position, v.yaw))
}

pub(super) fn obstacles() -> impl Iterator<Item = (Vec3, Vec3)> {
    VENDORS.into_iter().map(|v| {
        (
            v.position,
            if v.id == BRASS {
                SIZE
            } else {
                Vec3::new(SIZE.z, SIZE.y, SIZE.x)
            },
        )
    })
}

#[cfg(test)]
pub(super) fn is_custom(perk: &PerkId) -> bool {
    VENDORS.iter().any(|v| v.id == perk.0)
}

pub(super) fn configure(game: &mut GameDefinition) {
    for vendor in VENDORS {
        let drink = game
            .content
            .perk(&PerkId(vendor.bottle.into()))
            .and_then(|p| p.drink.clone())
            .expect("station bottle in Origins catalog");
        let icon = ContentId(format!("ui.{}", vendor.id));
        game.content.ui_assets.push(UiAsset {
            id: icon.clone(),
            path: format!(
                "embedded://{}/maps/dead_air/frequencies/{}.svg",
                env!("CARGO_PKG_NAME"),
                &vendor.id[5..]
            ),
            material: None,
            sampler: None,
            font: None,
        });
        let harbor = vendor.id == HARBOR;
        game.content.perks.push(PerkDefinition {
            id: PerkId(vendor.id.into()),
            name: vendor.name.into(),
            price: vendor.price,
            icon: Some(icon),
            drink: Some(drink),
            generator: None,
            bump_trigger: None,
            path_bounds_radius: None,
            presentation: None,
            off_presentation: None,
            collision: vec![],
            machine_shape: Some(Collider::compound(vec![(
                Vec3::Y * (SIZE.y * 0.5),
                Quat::IDENTITY,
                Collider::cuboid(SIZE.x, SIZE.y, SIZE.z),
            )])),
            maximum_health: None,
            sprint: None,
            third_weapon: false,
            dive: None,
            reload_duration_scale: (vendor.id == BRASS).then_some(0.85),
            firing: (vendor.id == SHORTWAVE).then_some(PerkFiringDefinition {
                interval_scale: 0.8,
                bullet_copies: 1,
                hip_spread_scale: 0.58,
            }),
            cherry: harbor.then_some(CherryDefinition {
                radius: [1.15, 4.1],
                damage: [30, 560],
                cooldown_extra: 2.6,
                stun_seconds: 3.5,
            }),
            explosive_protection: harbor,
            fall_protection: harbor,
        });
    }
}

pub(super) fn install(app: &mut App) {
    if app.get_sub_app(RenderApp).is_some() {
        bevy::asset::embedded_asset!(app, "frequencies/shortwave.svg");
        bevy::asset::embedded_asset!(app, "art/shortwave.glb");
        bevy::asset::embedded_asset!(app, "frequencies/safe_harbor.svg");
        bevy::asset::embedded_asset!(app, "frequencies/brass_catcher.svg");
        app.add_observer(mount)
            .add_systems(Update, spin.run_if(in_state(GameState::Playing)));
    }
    app.init_resource::<Salvage>()
        .add_systems(
            OnEnter(GameState::StartingSession),
            |mut progress: ResMut<Salvage>| *progress = default(),
        )
        .add_systems(
            FixedUpdate,
            collect
                .after(GameStep::Rewards)
                .before(GameStep::Zombies)
                .run_if(in_state(GameState::Playing)),
        );
}

#[derive(Component)]
struct DisplayBottle;

fn spin(time: Res<Time>, mut bottles: Query<&mut Transform, With<DisplayBottle>>) {
    for mut pose in &mut bottles {
        pose.rotate_y(time.delta_secs() * 0.57);
    }
}

fn mount(
    event: On<Add<PerkMachine>>,
    mut commands: Commands,
    machines: Query<&Usable>,
    server: Res<AssetServer>,
) {
    let Ok(usable) = machines.get(event.entity) else {
        return;
    };
    let InteractionAction::Perk { perk } = &usable.source.action else {
        return;
    };
    let Some(vendor) = VENDORS.iter().find(|v| v.id == perk.0) else {
        return;
    };
    // Cabinet feet and the dispenser niche are registered to the same base
    // as the machine's interaction shape. The bottle is part of the casting.
    if vendor.cabinet_scene.starts_with("embedded://") {
        commands
            .entity(event.entity)
            .insert((
                Name::new(vendor.name),
                RigidProp(server.load(vendor.cabinet_scene)),
            ))
            .with_child((
                bevy_light::PointLight {
                    color: Color::srgb_u8(255, 194, 128),
                    intensity: 74.,
                    range: 0.68,
                    radius: 0.036,
                    ..default()
                },
                Transform::from_xyz(-0.05, 1.30, 0.40),
            ));
        return;
    }
    // Leave the cabinet on the existing interaction and collision transform.
    // The rotating bottle and lamp travel with the power-on animation.
    commands
        .entity(event.entity)
        .insert((
            Name::new(format!("{} (temporary native cabinet)", vendor.name)),
            ModelLoad::RenderOnly.root(&server, vendor.cabinet_scene),
        ))
        .with_child((
            DisplayBottle,
            ModelLoad::RenderOnly.root(&server, vendor.bottle_scene),
            Transform::from_xyz(0., 1.092, 0.542),
            Visibility::Inherited,
        ))
        .with_child((
            bevy_light::PointLight {
                color: Color::srgb_u8(255, 188, 117),
                intensity: 145.,
                range: 0.57,
                radius: 0.047,
                ..default()
            },
            Transform::from_xyz(-0.06, 1.314, 0.609),
        ));
}

#[derive(Resource, Default)]
struct Salvage {
    heads: u8,
    returned: u32,
}

impl Salvage {
    fn collect(
        &mut self,
        kill: &EnemyDeath,
        owner: Entity,
        game: &GameDefinition,
        inventory: &mut WeaponInventory,
    ) -> u32 {
        let hit = &kill.0.impact;
        if hit.attacker != owner
            || !kill.0.lethal
            || hit.category != DamageCategory::Bullet
            || !matches!(hit.region, HitRegion::Head | HitRegion::Helmet)
        {
            return 0;
        }
        let ImpactSource::Weapon(id) = &hit.source else {
            return 0;
        };
        let Some(weapon) = game.content.weapon(id) else {
            return 0;
        };
        if weapon.magazine == 0 || weapon.reserve == 0 {
            return 0;
        }
        self.heads += 1;
        if self.heads < 3 {
            return 0;
        }
        self.heads = 0;
        let added = inventory.add_reserve(weapon, weapon.magazine.div_ceil(4));
        self.returned = self.returned.saturating_add(added);
        added
    }
}

fn collect(
    mut commands: Commands,
    mut progress: ResMut<Salvage>,
    game: Res<GameDefinition>,
    mut deaths: MessageReader<EnemyDeath>,
    mut players: Query<(Entity, &Vitality, &PerkInventory, &mut WeaponInventory), With<Player>>,
) {
    let Ok((owner, health, perks, mut inventory)) = players.single_mut() else {
        deaths.clear();
        return;
    };
    if health.state() != LifeState::Standing || !perks.owned.iter().any(|id| id.0 == BRASS) {
        deaths.clear();
        if progress.heads != 0 || progress.returned != 0 {
            *progress = default();
        }
        return;
    }
    for kill in deaths.read() {
        if progress.collect(kill, owner, &game, &mut inventory) > 0 {
            crate::audio::emit(
                &mut commands,
                "wpn_ammo_pickup_plr",
                crate::audio::SoundSource::attached(owner),
            );
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(crate) fn inspect(world: &mut World) -> serde_json::Value {
    use serde_json::json;
    let mut cabinets = world.query::<(
        &Usable,
        &Transform,
        &PerkMachine,
        Has<bevy::world_serialization::WorldAssetRoot>,
        Has<super::stage::exports::FittedProp>,
    )>();
    let mut players = world.query_filtered::<(&PerkInventory, &WeaponInventory), With<Player>>();
    let Ok((perks, inventory)) = players.single(world) else {
        return serde_json::Value::Null;
    };
    let machines: Vec<_> = cabinets
        .iter(world)
        .filter_map(|(usable, pose, machine, native, fitted)| {
            let InteractionAction::Perk { perk } = &usable.source.action else {
                return None;
            };
            let v = VENDORS.iter().find(|v| v.id == perk.0)?;
            Some(json!({
                "id": v.id, "name": v.name, "price": v.price, "online": machine.online(),
                "mesh": if v.cabinet_scene.starts_with("embedded://") { fitted } else { native },
                "cabinet_scene": v.cabinet_scene,
                "owned": perks.owned.contains(perk), "position": pose.translation.to_array(),
                "button": crate::interactions::perk_use_point(pose).to_array(),
            }))
        })
        .collect();
    let game = world.resource::<GameDefinition>();
    let salvage = world.resource::<Salvage>();
    json!({
        "machines": machines,
        "interval_scale": inventory.firing.interval_scale,
        "hip_spread_scale": inventory.firing.hip_spread_scale,
        "reload_scale": inventory.reload_duration_scale(),
        "explosive_protection": perks.effects(game).any(|p| p.explosive_protection),
        "fall_protection": perks.effects(game).any(|p| p.fall_protection),
        "reload_pulse": perks.effects(game).any(|p| p.cherry.is_some()),
        "headshots": salvage.heads, "ammunition_returned": salvage.returned,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::damage::{DamageReceipt, Impact};

    #[test]
    fn station_bottles_fill_the_native_perk_row_and_release_effects_on_loss() {
        let mut game = crate::test_support::armed_game();
        super::super::configure(&mut game);
        let mut perks = PerkInventory::default();
        let mut weapons = crate::player::starting_weapons(&game);
        for vendor in VENDORS {
            let id = PerkId(vendor.id.into());
            let perk = game.content.perk(&id).unwrap();
            assert!(perk.has_supported_effect() && perk.machine_shape.is_some());
            assert!(crate::perks::PerkDrinking::new(perk, &weapons, &game).is_ok());
            let icon = game
                .content
                .ui_asset_named(&perk.icon.as_ref().unwrap().0)
                .unwrap();
            assert!(icon.path.ends_with(&format!("/{}.svg", &vendor.id[5..])));
            for scene in [vendor.cabinet_scene, vendor.bottle_scene] {
                if scene.starts_with("embedded://") {
                    let path = scene.rsplit('/').next().unwrap();
                    assert!(
                        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                            .join("src/maps/dead_air/art")
                            .join(path)
                            .is_file()
                    );
                    continue;
                }
                assert!(
                    game.content
                        .presentations
                        .iter()
                        .any(|p| p.scene.as_deref() == Some(scene)),
                    "unregistered temporary scene {scene}"
                );
            }
            perks.owned.insert(id);
        }
        perks.apply_to_weapons(&game, &mut weapons);
        assert_eq!(weapons.firing.interval_scale, 0.8);
        assert_eq!(weapons.firing.hip_spread_scale, 0.58);
        assert_eq!(weapons.reload_duration_scale(), 0.85);
        assert!(
            perks
                .effects(&game)
                .any(|p| p.cherry.is_some() && p.explosive_protection && p.fall_protection)
        );
        perks.owned.clear();
        perks.apply_to_weapons(&game, &mut weapons);
        assert_eq!(weapons.firing.interval_scale, 1.);
        assert_eq!(weapons.firing.hip_spread_scale, 1.);
        assert_eq!(weapons.reload_duration_scale(), 1.);
        assert_eq!(perks.effects(&game).count(), 0);
    }

    #[test]
    fn brass_catcher_requires_three_personal_head_kills_and_caps_at_reserve() {
        let game = crate::test_support::armed_game();
        let gun = game.content.weapon_named("weapon.c96_zm").unwrap();
        let mut weapons = WeaponInventory::default();
        weapons.grant(gun).unwrap();
        weapons.set_ammo(gun, 2, None, 0).unwrap();
        let mut world = World::new();
        let owner = world.spawn_empty().id();
        let target = world.spawn_empty().id();
        let mut brass = Salvage::default();
        let mut kill = EnemyDeath(DamageReceipt {
            impact: Impact {
                point: None,
                attacker: owner,
                target,
                source: ImpactSource::Weapon(gun.id.clone()),
                category: DamageCategory::Bullet,
                region: HitRegion::Torso,
                amount: 100,
            },
            base_amount: 100,
            lethal: true,
            points: 0,
            aimed_bullet: true,
            insta_kill: false,
        });
        assert_eq!(brass.collect(&kill, owner, &game, &mut weapons), 0);
        kill.0.impact.region = HitRegion::Head;
        assert_eq!(brass.collect(&kill, target, &game, &mut weapons), 0);
        for expected in [0, 0, gun.magazine.div_ceil(4)] {
            assert_eq!(brass.collect(&kill, owner, &game, &mut weapons), expected);
        }
        assert_eq!(weapons.reserve(gun), gun.magazine.div_ceil(4));
        weapons.set_ammo(gun, 2, None, gun.reserve - 1).unwrap();
        for expected in [0, 0, 1] {
            assert_eq!(brass.collect(&kill, owner, &game, &mut weapons), expected);
        }
        assert_eq!(weapons.reserve(gun), gun.reserve);
    }
}
