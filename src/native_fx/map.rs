use super::*;
use crate::maps::MapId;
use std::collections::BTreeSet;

#[derive(Resource, Default)]
pub(crate) struct Exploders {
    active: BTreeSet<u32>,
    triggers: Vec<u32>,
}

impl Exploders {
    pub(crate) fn is_active(&self, id: u32) -> bool {
        self.active.contains(&id)
    }

    pub(crate) fn set(&mut self, id: u32, active: bool) {
        if active {
            self.active.insert(id);
        } else {
            self.active.remove(&id);
        }
    }

    pub(crate) fn trigger(&mut self, id: u32) {
        self.triggers.push(id);
    }
}

#[derive(Deserialize)]
pub(super) struct MapEffect {
    name: String,
    origin: [f32; 3],
    angles: [f32; 3],
    start_time: f32,
    exploder: Option<u32>,
}

pub(super) fn rotation(angles: [f32; 3]) -> Quat {
    oriented_rotation(angles.map(f32::to_radians))
}

#[derive(Component)]
pub(super) struct Exploder {
    placement: usize,
    emitter: Option<Entity>,
    played: bool,
}

fn play(commands: &mut Commands, placement: &MapEffect) -> Entity {
    let entity = emit(
        commands,
        &placement.name,
        Transform::from_translation(native(placement.origin))
            .with_rotation(rotation(placement.angles)),
    );
    let start = placement.start_time;
    let scheduled = placement.exploder.is_none();
    if scheduled || start != 0. {
        commands
            .entity(entity)
            .entry::<Emitter>()
            .and_modify(move |mut emitter| {
                emitter.elapsed_ms = -f64::from(start * 1000.);
                if scheduled {
                    emitter.start_ms = Some((start * 1000.) as i32 as u32);
                }
            });
    }
    entity
}

pub(super) fn spawn(mut commands: Commands, catalog: Res<Catalog>) {
    for (index, placement) in catalog.map_effects.iter().enumerate() {
        if placement.exploder.is_some() {
            commands.spawn((
                SessionEntity,
                Exploder {
                    placement: index,
                    emitter: None,
                    played: false,
                },
            ));
        } else {
            play(&mut commands, placement);
        }
    }
}

pub(super) fn activate(
    mut commands: Commands,
    catalog: Res<Catalog>,
    map: Res<MapId>,
    mut controls: ResMut<Exploders>,
    generators: Option<Res<crate::generators::Generators>>,
    portals: Option<Res<crate::portals::Portals>>,
    game: Res<GameDefinition>,
    mut exploders: Query<&mut Exploder>,
) {
    // Reopening a preview replaces the map but keeps the gameplay resources.
    let origins = *map == MapId::Origins;
    if !catalog.is_added()
        && !controls.is_changed()
        && !(origins
            && (generators.as_ref().is_some_and(|g| g.is_changed())
                || portals.as_ref().is_some_and(|p| p.is_changed())))
    {
        return;
    }
    for mut state in &mut exploders {
        let placement = &catalog.map_effects[state.placement];
        let id = placement.exploder.unwrap();
        let active = match id {
            _ if !origins => {
                for _ in controls.triggers.iter().filter(|&&trigger| trigger == id) {
                    play(&mut commands, placement);
                }
                controls.is_active(id)
            }
            5001..=5006 => !generators.as_ref().expect("Origins generators").powered(
                &game
                    .content
                    .generators
                    .iter()
                    .find(|generator| u32::from(generator.number) == id - 5000)
                    .expect("Original generator exploder number")
                    .id,
            ),
            222 => portals.as_ref().expect("Origins portals").excavation_open,
            // Source effect 333 has no activation in ordinary play.
            333 => false,
            id => panic!("Unsupported original CreateFX exploder {id}"),
        };
        if active && state.emitter.is_none() && (!origins || !state.played || id != 222) {
            state.emitter = Some(play(&mut commands, placement));
            state.played = true;
        } else if !active && let Some(entity) = state.emitter.take() {
            stop(&mut commands, entity);
        }
    }
    if !controls.triggers.is_empty() {
        controls.triggers.clear();
    }
}

#[test]
fn repeated_triggers_preserve_group_delays_and_are_independent_of_persistent_groups() {
    use bevy::ecs::system::RunSystemOnce;
    use std::path::Path;
    let game: GameDefinition = crate::origins::read(Path::new("gameplay/origins/game.json"));
    let mut catalog: Catalog = crate::origins::read(Path::new("gameplay/origins/fx_catalog.json"));
    catalog.map_effects.truncate(1);
    catalog.map_effects[0].exploder = Some(902);
    catalog.map_effects[0].start_time = 1.7;
    let mut app = App::new();
    app.insert_resource(game)
        .insert_resource(catalog)
        .insert_resource(MapId::DieRise)
        .init_resource::<Exploders>()
        .add_systems(Update, activate);
    app.world_mut().run_system_once(spawn).unwrap();
    let mut controls = app.world_mut().resource_mut::<Exploders>();
    controls.set(902, true);
    controls.trigger(902);
    controls.trigger(902);
    app.update();
    app.update();
    let world = app.world_mut();
    let mut emitters = world.query::<&Emitter>();
    assert_eq!(emitters.iter(world).count(), 3);
    assert!(emitters.iter(world).all(|e| e.elapsed_ms == -1700.));
    world.resource_mut::<Exploders>().set(902, false);
    app.update();
    let world = app.world_mut();
    assert_eq!(world.query::<&Stopped>().iter(world).count(), 1);
}

#[test]
fn reloading_a_map_reactivates_generator_effects() {
    use bevy::ecs::system::RunSystemOnce;
    use std::path::Path;

    let game: GameDefinition = crate::origins::read(Path::new("gameplay/origins/game.json"));
    let mut catalog: Catalog = crate::origins::read(Path::new("gameplay/origins/fx_catalog.json"));
    catalog.map_effects.retain(|fx| fx.exploder == Some(5001));

    let mut app = App::new();
    app.insert_resource(game)
        .init_resource::<MapId>()
        .init_resource::<Exploders>()
        .init_resource::<crate::generators::Generators>()
        .init_resource::<crate::portals::Portals>()
        .add_systems(Update, activate);
    for _ in 0..2 {
        app.insert_resource(catalog);
        app.world_mut().run_system_once(spawn).unwrap();
        app.update();

        let world = app.world_mut();
        let (trigger, exploder) = world.query::<(Entity, &Exploder)>().single(world).unwrap();
        let emitter = exploder.emitter.expect("unpowered generator should emit");
        assert!(world.get::<Emitter>(emitter).is_some());
        world.despawn(trigger);
        world.despawn(emitter);
        catalog = world.remove_resource::<Catalog>().unwrap();
    }
}
