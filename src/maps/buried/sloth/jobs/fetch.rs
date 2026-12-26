//! Fetch is selected ahead of box and crawler jobs. A powered resonator
//! calls for a replacement turbine. A single machine needs its other half.
use super::*;

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Pickup,
    Kick,
    Wait,
    Drop,
}

#[derive(Clone, Copy)]
pub(super) struct Delivery {
    stage: Stage,
    recipe: Recipe,
    destination: Vec3,
    replace: Option<Entity>,
}

pub(super) fn choose(here: Vec3, assembly: &Assembly, near: &Nearby) -> Option<Job> {
    let fetch = |recipe, destination, replace| {
        if !assembly.built(recipe) || assembly.equipment == Some(recipe) {
            return None;
        }
        let (_, table, _) = near.benches.iter().find(|(_, _, b)| b.recipe == recipe)?;
        let delivery = Delivery {
            stage: Stage::Pickup,
            recipe,
            destination,
            replace,
        };
        Some(Job::new(Task::Fetch(delivery), table.translation))
    };
    let within = |at: Vec3| here.distance_squared(at) < CONTEXT * CONTEXT;
    let speaker = near
        .devices
        .iter()
        .find(|(_, d, _)| d.recipe == Recipe::Resonator && d.remaining > 0.);
    for (entity, device, pose) in &near.devices {
        if device.recipe != Recipe::Turbine || device.remaining <= 0. {
            continue;
        }
        let turbine = pose.translation;
        if let Some((_, d, t)) = speaker {
            if d.active
                && turbine.distance_squared(t.translation) <= (335. * INCH).powi(2)
                && (within(turbine) || within(t.translation))
            {
                return fetch(Recipe::Turbine, turbine, Some(entity));
            }
        } else if within(turbine) {
            return fetch(Recipe::Resonator, turbine, None);
        }
    }
    if let Some((_, _, pose)) = speaker
        && within(pose.translation)
    {
        return fetch(Recipe::Turbine, pose.translation, None);
    }
    None
}

impl Delivery {
    pub(super) fn action(self) -> (&'static str, Option<f32>) {
        // pickup, kick, and equipdown in the supplied 30 Hz tracks.
        match self.stage {
            Stage::Pickup => ("pickup_equipment", Some(55. / 30.)),
            Stage::Kick => ("kick_old_equipment", Some(49. / 30.)),
            Stage::Wait => ("idle_holding_equipment", Some(3.)),
            Stage::Drop => ("drop_equipment", Some(48. / 30.)),
        }
    }

    pub(super) fn reach(self) -> f32 {
        match self.stage {
            Stage::Pickup => 56. * INCH,
            Stage::Kick => 100. * INCH,
            _ => 160. * INCH,
        }
    }

    pub(super) fn next(self, here: Vec3) -> Option<Job> {
        let (stage, goal) = match self.stage {
            Stage::Pickup if self.replace.is_some() => (Stage::Kick, self.destination),
            Stage::Pickup => (Stage::Drop, self.destination),
            Stage::Kick => (Stage::Wait, here),
            Stage::Wait => (Stage::Drop, here),
            Stage::Drop => return None,
        };
        Some(Job::new(Task::Fetch(Self { stage, ..self }), goal))
    }

    pub(super) fn act(
        self,
        commands: &mut Commands,
        game: &GameDefinition,
        server: &AssetServer,
        near: &mut Nearby,
        spatial: &SpatialQuery,
        assembly: &Assembly,
        actor: &mut Sloth,
        pose: Transform,
        owner: Entity,
        town: &mut Town,
    ) -> bool {
        if assembly.equipment == Some(self.recipe) || !assembly.built(self.recipe) {
            return false;
        }
        match self.stage {
            Stage::Pickup => {
                let Some(socket) = actor.back.or(actor.hand) else {
                    return false;
                };
                let model = if self.recipe == Recipe::Turbine {
                    "p6_anim_zm_bu_turbine_sml"
                } else {
                    self.recipe.model()
                };
                let item = prop(commands, game, server, model, Transform::IDENTITY);
                commands.entity(item).insert(ChildOf(socket));
                actor.held = Some(item);
            }
            Stage::Kick => {
                if let Some(old) = self.replace
                    && let Ok((_, mut unit, _)) = near.devices.get_mut(old)
                {
                    // Let the normal device system stop audio and run the death clip.
                    unit.remaining = 0.;
                }
            }
            Stage::Wait => {}
            Stage::Drop => {
                actor.stop_holding(commands);
                let count = near
                    .devices
                    .iter()
                    .filter(|(_, d, _)| {
                        d.owner == owner && d.recipe == self.recipe && d.remaining > 0.
                    })
                    .count();
                if count >= self.recipe.limit() {
                    return false;
                }
                let Some(hand) = actor.hand.and_then(|e| near.joints.get(e).ok()) else {
                    return false;
                };
                let point = hand.translation();
                let start = point + Vec3::Y * 44. * INCH;
                let filter = crate::environment::player_solids([owner]);
                let Some(hit) = spatial.cast_ray(start, Dir3::NEG_Y, 96. * INCH, false, &filter)
                else {
                    return false;
                };
                let ground = start - Vec3::Y * (hit.distance - 0.01);
                if hit.normal.y < 0.7
                    || near.devices.iter().any(|(_, _, t)| {
                        t.translation.distance_squared(ground) < (30. * INCH).powi(2)
                    })
                {
                    return false;
                }
                let direction = (hand.rotation() * Vec3::X)
                    .with_y(0.)
                    .try_normalize()
                    .unwrap_or(pose.rotation * Vec3::X);
                let placed = Transform::from_translation(ground)
                    .with_rotation(Quat::from_rotation_y((-direction.z).atan2(direction.x)));
                devices::place(
                    commands,
                    game,
                    server,
                    owner,
                    self.recipe,
                    placed,
                    self.recipe.lifetime(),
                    None,
                );
                town.tasks.push(if self.recipe == Recipe::Turbine {
                    "fetch_turbine"
                } else {
                    "fetch_resonator"
                });
            }
        }
        true
    }
}
