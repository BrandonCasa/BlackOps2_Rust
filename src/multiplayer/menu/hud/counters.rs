//! The score and ammunition plates share one strip of ten slanted numerals.
use super::{ENEMY, FRIEND, rect};
use bevy::prelude::*;

pub(super) enum Kind {
    Ours,
    Rival,
    Magazine,
    Reserve,
}

#[derive(Component)]
pub(super) struct Counter {
    kind: Kind,
    strip: Handle<Image>,
    height: f32,
    shown: Option<(u32, Color)>,
}

impl Kind {
    pub(super) fn spawn(
        self,
        p: &mut ChildSpawnerCommands,
        strip: &Handle<Image>,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) {
        let align = match self {
            Kind::Ours | Kind::Rival => JustifyContent::Center,
            Kind::Magazine => JustifyContent::End,
            Kind::Reserve => JustifyContent::Start,
        };
        p.spawn((
            Counter {
                kind: self,
                strip: strip.clone(),
                height,
                shown: None,
            },
            Node {
                justify_content: align,
                ..rect(x, y, width, height)
            },
        ));
    }
}

impl Counter {
    pub(super) fn value(
        &self,
        (ours, rival): (u32, u32),
        magazine: Option<u32>,
        reserve: Option<u32>,
    ) -> Option<(u32, Color)> {
        match self.kind {
            Kind::Ours if ours > rival => Some((ours, FRIEND)),
            Kind::Ours if ours < rival => Some((ours, ENEMY)),
            Kind::Ours => Some((ours, Color::WHITE)),
            Kind::Rival => Some((rival, Color::WHITE)),
            Kind::Magazine => magazine.map(|n| (n, if n == 0 { ENEMY } else { Color::WHITE })),
            Kind::Reserve => reserve.map(|n| (n, Color::WHITE)),
        }
    }

    pub(super) fn draw(
        &mut self,
        value: Option<(u32, Color)>,
        images: &Assets<Image>,
        commands: &mut Commands,
        row: Entity,
        children: Option<&Children>,
    ) {
        if self.shown == value {
            return;
        }
        let Some(strip) = images.get(&self.strip) else {
            return;
        };
        let cell = strip.size_f32() / Vec2::new(10., 1.);
        let mut slots = children.into_iter().flat_map(|c| c.iter());
        // A reload or weapon swap can make previously hidden slots visible again.
        if let Some((n, color)) = value {
            for place in (0..=n.max(1).ilog10()).rev() {
                let digit = n / 10u32.pow(place) % 10;
                let start = Vec2::new(digit as f32 * cell.x, 0.);
                let glyph = (
                    ImageNode {
                        image: self.strip.clone(),
                        image_mode: NodeImageMode::Stretch,
                        rect: Some(Rect::from_corners(start, start + cell)),
                        color,
                        ..default()
                    },
                    Node {
                        width: px(self.height * 0.7),
                        min_width: px(0.),
                        height: percent(100),
                        // Overlap the transparent corners of adjacent figures.
                        margin: UiRect::horizontal(px(-self.height * 0.09)),
                        ..default()
                    },
                );
                if let Some(slot) = slots.next() {
                    commands.entity(slot).insert(glyph);
                } else {
                    commands.entity(row).with_child(glyph);
                }
            }
        }
        for slot in slots {
            commands.entity(slot).insert(Node {
                display: Display::None,
                ..default()
            });
        }
        self.shown = value;
    }
}

#[test]
fn paused_match_draws_scores_and_ammo_when_the_digit_strip_arrives_late() {
    use super::{
        ControlSettings, KillFeed, LevelReady, LocalPlayer, MatchConfig, MatchRules, Menu,
        MenuFont, Soldier, Vitality, WeaponInventory,
    };
    use crate::{
        input::GameInput,
        multiplayer::{Launch, Level, combat::tests::fixture, menu::InputBlocked},
    };
    use bevy::time::TimeUpdateStrategy;
    use std::time::Duration;

    let (mut battle, [me, _]) = fixture();
    let battle = battle.world_mut();
    let pawn = battle
        .entity_mut(me)
        .take::<(Soldier, WeaponInventory, Vitality)>()
        .unwrap();
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Image>()
        .insert_resource(battle.remove_resource::<Level>().unwrap())
        .insert_resource(battle.remove_resource::<MatchRules>().unwrap())
        .insert_resource(LevelReady)
        .insert_resource(Menu::new(default(), true, false, None))
        .insert_resource(MenuFont(default()))
        .init_resource::<MatchConfig>()
        .init_resource::<ControlSettings>()
        .init_resource::<InputBlocked>()
        .init_resource::<GameInput>()
        .init_resource::<KillFeed>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<UiScale>()
        .add_message::<Launch>()
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            50,
        )));
    super::install(&mut app);
    let local = app.world_mut().spawn((LocalPlayer, pawn)).id();
    app.world_mut().resource_mut::<Time<Virtual>>().pause();
    app.update();
    app.update();
    let world = app.world_mut();
    let mut rows = world.query::<(&Counter, Option<&Children>)>();
    assert_eq!(rows.iter(world).count(), 4);
    assert!(rows.iter(world).all(|(_, slots)| slots.is_none()));
    let strip = rows.iter(world).next().unwrap().0.strip.id();
    let mut image = Image::default();
    image.texture_descriptor.size.width = 1120;
    image.texture_descriptor.size.height = 160;
    world
        .resource_mut::<Assets<Image>>()
        .insert(strip, image)
        .unwrap();
    for expected in [["0", "0", "40", "120"], ["9", "14", "0", "0"]] {
        app.update();
        let world = app.world_mut();
        assert_eq!(world.resource::<Time<Virtual>>().delta(), Duration::ZERO);
        for (counter, slots) in rows.iter(world) {
            let index = match counter.kind {
                Kind::Ours => 0,
                Kind::Rival => 1,
                Kind::Magazine => 2,
                Kind::Reserve => 3,
            };
            let mut digits = String::new();
            for slot in slots.unwrap().iter() {
                if world.get::<Node>(slot).unwrap().display != Display::None {
                    let rect = world.get::<ImageNode>(slot).unwrap().rect.unwrap();
                    digits.push(char::from(b'0' + (rect.min.x / 112.) as u8));
                }
            }
            assert_eq!(digits, expected[index]);
        }
        world.resource_mut::<MatchRules>().scores[..2].copy_from_slice(&[9, 14]);
        let gun = world.get::<Soldier>(local).unwrap().weapons[0].clone();
        world
            .get_mut::<WeaponInventory>(local)
            .unwrap()
            .set_ammo(&gun, 0, None, 0)
            .unwrap();
    }
}

#[test]
fn magazine_reuses_digits_through_empty_weapon_swap_and_reload() {
    use bevy::ecs::world::CommandQueue;
    let mut world = World::new();
    let row = world.spawn_empty().id();
    let mut images = Assets::default();
    let mut strip = Image::default();
    strip.texture_descriptor.size.width = 280;
    strip.texture_descriptor.size.height = 40;
    let mut ammo = Counter {
        kind: Kind::Magazine,
        strip: images.add(strip),
        height: 47.,
        shown: None,
    };
    for (count, expected) in [
        (Some(105), "105"),
        (Some(9), "9"),
        (Some(0), "0"),
        (None, ""),
        (Some(30), "30"),
    ] {
        let mut queue = CommandQueue::default();
        ammo.draw(
            ammo.value((0, 0), count, None),
            &images,
            &mut Commands::new(&mut queue, &world),
            row,
            world.get::<Children>(row),
        );
        queue.apply(&mut world);
        let slots = world.get::<Children>(row).unwrap();
        assert_eq!(slots.len(), 3);
        let mut visible = String::new();
        for slot in slots.iter() {
            if world.get::<Node>(slot).unwrap().display == Display::None {
                continue;
            }
            let glyph = world.get::<ImageNode>(slot).unwrap();
            assert_eq!(
                glyph.color,
                if count == Some(0) {
                    ENEMY
                } else {
                    Color::WHITE
                }
            );
            let cell = glyph.rect.unwrap();
            assert_eq!(cell.size(), Vec2::new(28., 40.));
            visible.push(char::from(b'0' + (cell.min.x / 28.) as u8));
        }
        assert_eq!(visible, expected);
    }
}
