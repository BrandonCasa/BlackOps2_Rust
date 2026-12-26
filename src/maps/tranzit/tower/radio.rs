use super::*;
use crate::input::GameInput;

#[derive(Component, Default)]
pub(super) struct Receiver {
    tuned: bool,
    pressing: bool,
    cooldown: f32,
    messages: u32,
}

pub(super) fn setup(commands: &mut Commands) {
    let mut site = UseSite::new("tune the television");
    site.seconds = 5.;
    commands.spawn((
        SessionEntity,
        site,
        Receiver::default(),
        Transform::from_translation(inches(8000., -6656., 160.)),
    ));
}

pub(super) fn prompts(
    time: Res<Time<Fixed>>,
    mut receiver: Query<(&mut Receiver, &mut UseSite, &Transform)>,
    power: Res<Power>,
    players: Query<&Transform, With<Player>>,
) {
    let (Ok((mut tv, mut site, pose)), Ok(player)) = (receiver.single_mut(), players.single())
    else {
        return;
    };
    tv.cooldown = (tv.cooldown - time.delta_secs()).max(0.);
    let near = player
        .translation
        .xz()
        .distance_squared(pose.translation.xz())
        < (35. * INCH).powi(2);
    if tv.tuned {
        if !power.on {
            site.hint("the television needs power");
        } else {
            site.prompt("listen to the distress signal", 0.);
        }
    }
    site.enabled = near && tv.cooldown <= 0.;
}

pub(super) fn operate(
    mut commands: Commands,
    mut receiver: Query<(Entity, &mut Receiver, &UseSite, &Transform)>,
    mut uses: MessageReader<Activated>,
    focus: Res<crate::interactions::InteractionFocus>,
    input: Res<GameInput>,
    power: Res<Power>,
) {
    let Ok((id, mut tv, site, pose)) = receiver.single_mut() else {
        return;
    };
    if !tv.tuned {
        let pressed = site.enabled && focus.target == Some(id) && input.use_held;
        if pressed && !tv.pressing {
            sound(&mut commands, "zmb_zombie_arc", pose.translation);
        }
        if !pressed && tv.pressing {
            sound(&mut commands, "zmb_buildable_piece_add", pose.translation);
        }
        tv.pressing = pressed;
    }
    if !uses.read().any(|a| a.0 == id) {
        return;
    }
    if !tv.tuned {
        sound(&mut commands, "zmb_weap_wall", pose.translation);
        tv.tuned = true;
        tv.cooldown = 1.;
        return;
    }
    if power.on {
        let line = match tv.messages {
            1 => "vox_radi_distress_message_0",
            2 => "vox_radi_distress_message_1",
            3 => "vox_radi_distress_message_2",
            4 => "vox_radi_distress_message_3",
            _ => "vox_maxi_tv_distress_0",
        };
        sound(&mut commands, line, pose.translation);
        tv.messages += 1;
        tv.cooldown = 60.;
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    if let Ok((r, t)) = world.query::<(&Receiver, &Transform)>().single(world) {
        result["television"] = serde_json::json!({"position":t.translation.to_array(),"tuned":r.tuned,"messages":r.messages,"cooldown":r.cooldown});
    }
}
