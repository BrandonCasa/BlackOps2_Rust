//! Negotiation links in the native path graph use raised origin markers.
//! Sloth has a separate set of jump clips, including equipment variants.
use super::*;
use crate::navigation::TraversalStep;

#[derive(Clone, Copy)]
pub(super) struct Jump {
    start: Vec3,
    end: Vec3,
    clip: &'static str,
    unsling: Option<&'static str>,
    state: Section,
}

#[derive(Clone, Copy)]
enum Section {
    Sling,
    Move,
    Unsling,
}

fn animation(link: &str, carrying: bool) -> &'static str {
    match link {
        "zm_jump_across_120" => "jump_across_120",
        "zm_jump_down_48" => "jump_down_48",
        "zm_jump_down_72" => "jump_down_72",
        "zm_jump_down_96" => "jump_down_96",
        "zm_jump_down_127" => "jump_down_127",
        "zm_jump_down_154" if carrying => "jump_down_154_equip",
        "zm_jump_down_176" if carrying => "jump_down_176_equip",
        "zm_jump_down_190" if carrying => "jump_down_190_equip",
        "zm_jump_down_222" if carrying => "jump_down_222_equip",
        "zm_jump_down_240" if carrying => "jump_down_240_equip",
        "zm_jump_down_176" => "jump_down_176",
        "zm_jump_down_190" => "jump_down_190",
        "zm_jump_down_222" => "jump_down_222",
        "zm_jump_down_240" => "jump_down_240",
        "zm_jump_down_startrailing" => "jump_down_startrailing",
        "zm_jump_up_grabbed_48" | "zm_jump_up_48" => "jump_up_48",
        "zm_jump_up_96" => "jump_up_96",
        "zm_jump_up_127" => "jump_up_127",
        "zm_jump_up_154" => "jump_up_154",
        "zm_jump_up_222" => "jump_up_222",
        _ => "traverse_v1",
    }
}

pub(super) fn link(
    nav: &mut Navigation,
    access: &ZoneAccess,
    here: Vec3,
    waypoint: Vec3,
    goal: Vec3,
) -> Option<TraversalStep> {
    if let Some(step) = nav.traversal(here, waypoint, access) {
        return Some(step);
    }
    // At the jail window the return marker on the other side of the ledge
    // is closer to our feet than the launch marker. Look ahead from the
    // actual waypoint once we stand beneath it, preserving graph blockers.
    let approach = waypoint - here;
    if approach.xz().length_squared() > 0.8_f32.powi(2) || !(0.0..=72. * INCH).contains(&approach.y)
    {
        return None;
    }
    let next = nav.walk_destination(waypoint, goal, None, access);
    nav.traversal(waypoint, next, access)
}

pub(super) fn begin(actor: &mut Sloth, pose: &mut Transform, step: TraversalStep, end: Vec3) {
    let sequence = if actor.captive.is_some() {
        Some(if actor.inside {
            ("crawlerhold_sling_hunched", "crawlerhold_unsling_hunched")
        } else {
            ("crawlerhold_sling", "crawlerhold_unsling")
        })
    } else if actor.clip == "run_holding_magicbox" {
        Some(("sling_magicbox", "unsling_magicbox"))
    } else if !actor.carry.is_empty() {
        Some(("sling_equipment", "unsling_equipment"))
    } else {
        None
    };
    let clip = animation(&step.alias, !actor.carry.is_empty());
    pose.rotation = Quat::from_rotation_y(step.yaw);
    actor.jump = Some(Jump {
        start: pose.translation,
        end,
        clip,
        unsling: sequence.map(|(_, after)| after),
        state: if sequence.is_some() {
            Section::Sling
        } else {
            Section::Move
        },
    });
    actor.play(sequence.map_or(clip, |(before, _)| before), false);
    actor.goal = None;
    actor.frame = 0.;
    actor.next = 0.;
    actor.vertical = 0.;
    actor.stuck = 0.;
}

pub(super) fn advance(
    actor: &mut Sloth,
    pose: &mut Transform,
    game: &GameDefinition,
    town: &Town,
) -> bool {
    let Some(mut jump) = actor.jump else {
        return false;
    };
    let track = town.clip(game, actor.clip);
    let fraction = (actor.frame / track.seconds).clamp(0., 1.);
    if matches!(jump.state, Section::Move) {
        let mut point = jump.start.lerp(jump.end, fraction);
        if let Some(motion) = &track.root_motion
            && !motion.translation.is_empty()
        {
            // Retain the authored arc and lateral movement, correcting only
            // the difference between the clip's endpoints and the level.
            let at = |time| Vec3::from_array(motion.translation_at(time));
            let line = at(0.).lerp(at(motion.seconds), fraction);
            point += pose.rotation * (at(actor.frame) - line);
        }
        pose.translation = point;
    }
    if fraction >= 1. {
        match jump.state {
            Section::Sling => {
                jump.state = Section::Move;
                actor.play(jump.clip, false);
            }
            Section::Move if jump.unsling.is_some() => {
                pose.translation = jump.end;
                jump.state = Section::Unsling;
                actor.play(jump.unsling.unwrap(), false);
            }
            _ => {
                pose.translation = jump.end;
                actor.jump = None;
                actor.waypoint = jump.end;
                actor.progress = jump.end;
                actor.delay = 0.;
                actor.idle("idle");
                return true;
            }
        }
        actor.jump = Some(jump);
    }
    true
}
