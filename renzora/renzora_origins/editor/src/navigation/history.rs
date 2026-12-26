//! Alpha8 restores a deleted subtree with fresh Bevy entity handles. Keep
//! the native component command, but rebind it to the restored map only.
use super::*;
use renzora_scene_api::SceneEntityId;
use renzora_shell_api::{
    DocTabKind, DocumentTabState,
    undo::{self, UndoCommand, UndoContext},
};
use renzora_undo::ComponentChangeCmd;

struct Change {
    command: ComponentChangeCmd<ZombiePaths>,
    tab: Option<(u64, Option<String>)>,
    map: SceneEntityId,
}

fn scene_tab(world: &World) -> Option<(u64, Option<String>)> {
    let tab = world.get_resource::<DocumentTabState>()?.active_tab()?;
    (tab.kind == DocTabKind::Scene).then(|| (tab.id, tab.scene_path.clone()))
}

pub(super) fn record(world: &mut World, level: Entity, before: Option<ZombiePaths>, label: &str) {
    // Unsaved maps may not have a stable ID yet. Allocate one only after
    // an edit succeeds, with the same routine the scene saver uses.
    renzora_engine::scene_io::assign_scene_entity_ids(world, &[level]);
    let change = Change {
        tab: scene_tab(world),
        map: *world.get::<SceneEntityId>(level).unwrap(),
        command: ComponentChangeCmd {
            entity: level,
            before,
            after: world.get::<ZombiePaths>(level).cloned(),
            label: label.into(),
            after_restore: None,
        },
    };
    undo::record(world, UndoContext::Scene, Box::new(change));
    undo::seal(world, &UndoContext::Scene);
}

impl Change {
    fn target(&self, world: &mut World) -> Option<Entity> {
        let tab = scene_tab(world);
        if self.tab.as_ref().map(|t| t.0) != tab.as_ref().map(|t| t.0) {
            return None;
        }
        let original = self.command.entity;
        if world.get::<LevelPreview>(original).is_some() {
            return (world.get::<SceneEntityId>(original) == Some(&self.map)).then_some(original);
        }
        // A Save As copy may reuse the ID. A replacement root is safe only
        // inside the same document and only when there is exactly one map.
        if tab.is_none() || tab != self.tab {
            return None;
        }
        let (level, id) = world
            .query_filtered::<(Entity, Option<&SceneEntityId>), With<LevelPreview>>()
            .single(world)
            .ok()?;
        (id == Some(&self.map)).then_some(level)
    }

    fn replay(&mut self, world: &mut World, undoing: bool) {
        let Some(level) = self.target(world) else {
            return warn_user(
                world,
                "The original map is unavailable. Left zombie paths unchanged.",
            );
        };
        let expected = if undoing {
            &self.command.after
        } else {
            &self.command.before
        };
        if world.get::<ZombiePaths>(level) != expected.as_ref() {
            return warn_user(
                world,
                "Zombie paths changed outside this edit. Kept the current paths.",
            );
        }
        self.command.entity = level;
        if undoing {
            self.command.undo(world);
        } else {
            self.command.execute(world);
        }
    }
}

impl UndoCommand for Change {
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
