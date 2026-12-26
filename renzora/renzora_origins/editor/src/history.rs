//! Alpha8 restores a deleted subtree with fresh Bevy handles. Keep its
//! native component command and rebind it only to the original object.
use bevy::prelude::*;
use renzora_origins::{LevelPreview, PlayerStart, SourceMesh};
use renzora_shell_api::{
    Toasts,
    undo::{self, UndoCommand, UndoContext},
};
use renzora_undo::{ComponentChangeCmd, SceneTargets};

struct Change<C: Component + Clone> {
    command: ComponentChangeCmd<C>,
    target: SceneTargets,
    owner: Owner,
}

#[derive(PartialEq)]
enum Owner {
    Map,
    Start,
    Mesh(SourceMesh),
}

fn owner(world: &World, entity: Entity) -> Option<Owner> {
    if world.get::<LevelPreview>(entity).is_some() {
        Some(Owner::Map)
    } else if world.get::<PlayerStart>(entity).is_some() {
        Some(Owner::Start)
    } else {
        world.get::<SourceMesh>(entity).copied().map(Owner::Mesh)
    }
}

pub(super) fn record<C: Component + Clone + PartialEq>(
    world: &mut World,
    entity: Entity,
    before: Option<C>,
    label: &str,
) {
    let change = Change {
        target: SceneTargets::capture(world, &[entity]),
        owner: owner(world, entity).expect("Origins component edit needs an authored target"),
        command: ComponentChangeCmd {
            entity,
            before,
            after: world.get::<C>(entity).cloned(),
            label: label.into(),
            after_restore: None,
        },
    };
    undo::record(world, UndoContext::Scene, Box::new(change));
    undo::seal(world, &UndoContext::Scene);
}

impl<C: Component + Clone + PartialEq> Change<C> {
    fn replay(&mut self, world: &mut World, undoing: bool) {
        let expected = if undoing {
            &self.command.after
        } else {
            &self.command.before
        };
        let Some(entity) = self
            .target
            .resolve(world)
            .and_then(|entities| entities.into_iter().next())
            .filter(|&e| owner(world, e).as_ref() == Some(&self.owner))
            .filter(|&e| world.get::<C>(e) == expected.as_ref())
        else {
            world
                .get_resource_or_insert_with(Toasts::default)
                .warning(format!(
                    "Skipped “{}”. The original object changed or is missing.",
                    self.command.label
                ));
            return;
        };
        self.command.entity = entity;
        if undoing {
            self.command.undo(world);
        } else {
            self.command.execute(world);
        }
    }
}

impl<C: Component + Clone + PartialEq> UndoCommand for Change<C> {
    fn label(&self) -> &str {
        &self.command.label
    }
    fn execute(&mut self, world: &mut World) {
        self.replay(world, false)
    }
    fn undo(&mut self, world: &mut World) {
        self.replay(world, true)
    }
}
