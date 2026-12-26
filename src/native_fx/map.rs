use super::*;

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
    emit(
        commands,
        &placement.name,
        Transform::from_translation(native(placement.origin))
            .with_rotation(rotation(placement.angles)),
    )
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
            let entity = play(&mut commands, placement);
            let start = placement.start_time;
            commands
                .entity(entity)
                .entry::<Emitter>()
                .and_modify(move |mut emitter| {
                    emitter.elapsed = -start;
                    emitter.start_ms = Some((start * 1000.) as i32 as u32);
                });
        }
    }
}

pub(super) fn activate(
    mut commands: Commands,
    catalog: Res<Catalog>,
    generators: Res<crate::generators::Generators>,
    portals: Res<crate::portals::Portals>,
    game: Res<GameDefinition>,
    mut exploders: Query<&mut Exploder>,
) {
    // Reopening a preview replaces the map but keeps the gameplay resources.
    if !catalog.is_added() && !generators.is_changed() && !portals.is_changed() {
        return;
    }
    for mut state in &mut exploders {
        let placement = &catalog.map_effects[state.placement];
        let active = match placement.exploder.unwrap() {
            id @ 5001..=5006 => !generators.powered(
                &game
                    .content
                    .generators
                    .iter()
                    .find(|generator| u32::from(generator.number) == id - 5000)
                    .expect("Original generator exploder number")
                    .id,
            ),
            222 => portals.excavation_open,
            // Source effect 333 has no activation in ordinary play.
            333 => false,
            id => panic!("Unsupported original CreateFX exploder {id}"),
        };
        if active && state.emitter.is_none() && (!state.played || placement.exploder != Some(222)) {
            state.emitter = Some(play(&mut commands, placement));
            state.played = true;
        } else if !active && let Some(entity) = state.emitter.take() {
            stop(&mut commands, entity);
        }
    }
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
