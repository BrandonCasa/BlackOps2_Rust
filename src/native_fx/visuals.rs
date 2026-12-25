use bevy::prelude::*;

pub(super) fn model(
    commands: &mut Commands,
    server: &AssetServer,
    entity: Entity,
    model: &str,
) -> Result<(), String> {
    let model = model.trim_start_matches(',');
    if model.is_empty() || model.contains(['/', '\\']) || model.contains("..") {
        return Err(format!(
            "Invalid required source FX model identity: {model}"
        ));
    }
    let scene = server.load(format!("model_export/{model}_lod0.glb#Scene0"));
    commands.spawn((
        ChildOf(entity),
        Transform::IDENTITY,
        Visibility::default(),
        WorldAssetRoot(scene),
    ));
    Ok(())
}
