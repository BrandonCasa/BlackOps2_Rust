use super::*;
use crate::actions::{HandAction, HandReservation};
use crate::equipment::{GrenadeInventory, TacticalInventory, ThrowState};
use crate::mines::MineInventory;

const FALLING_HANDS: &str = "weapon.falling_hands_tomb_zm";
const SCREECHER_HANDS: &str = "weapon.screecher_arms_zm";
pub(crate) type Overrides<'a> = (
    Option<&'a crate::perks::PerkDrinking>,
    Option<&'a crate::crafting::BuildableInventory>,
    Option<&'a crate::robots::RobotTransit>,
    Option<&'a HandReservation>,
    Option<&'a crate::maps::DenizenHands>,
);
pub(super) type Owners<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static WeaponInventory,
        &'static GrenadeInventory,
        &'static TacticalInventory,
        &'static MineInventory,
        Overrides<'static>,
    ),
    With<Player>,
>;
pub(crate) type Inventories<'w, 's> = Query<
    'w,
    's,
    (
        &'static WeaponInventory,
        &'static GrenadeInventory,
        &'static TacticalInventory,
        &'static MineInventory,
        Overrides<'static>,
    ),
>;
pub(crate) struct Selection {
    pub(crate) weapon: WeaponId,
    pub(crate) action: WeaponAnimation,
    pub(crate) timing: Option<(f32, f32)>,
}
pub(super) fn owned(
    inventory: &WeaponInventory,
    lethal: &GrenadeInventory,
    tactical: &TacticalInventory,
    mines: &MineInventory,
    (drinking, buildables, transit, reservation, denizen): Overrides,
) -> Vec<WeaponId> {
    let mut ids: Vec<_> = inventory
        .owned()
        .map(|(_, w)| w.definition.clone())
        .collect();
    ids.push(lethal.definition.clone());
    if let Some(t) = &tactical.0 {
        ids.push(t.definition.clone());
    }
    if let Some(id) = &mines.definition {
        ids.push(id.clone());
    }
    if let Some(e) = buildables.filter(|e| e.shield_health > 0) {
        ids.push(shield_id(e));
    }
    if let Some(drink) = drinking {
        ids.push(drink.bottle.clone());
    }
    if transit.is_some_and(crate::robots::RobotTransit::falling) {
        ids.push(WeaponId(FALLING_HANDS.into()));
    }
    if denizen.is_some() {
        ids.push(WeaponId(SCREECHER_HANDS.into()));
    }
    if let Some(HandAction::Flourish(id)) = reservation.map(|r| r.action) {
        ids.push(WeaponId(id.into()));
    }
    ids.sort();
    ids.dedup();
    ids
}
pub(crate) fn selection(
    lethal: &GrenadeInventory,
    tactical: &TacticalInventory,
    mines: &MineInventory,
    (drinking, buildables, transit, reservation, denizen): Overrides,
    definition: &GameDefinition,
) -> Option<Selection> {
    if transit.is_some_and(crate::robots::RobotTransit::falling) {
        return Some(Selection {
            weapon: WeaponId(FALLING_HANDS.into()),
            action: WeaponAnimation::Idle,
            timing: None,
        });
    }
    if let Some(hands) = denizen {
        return Some(Selection {
            weapon: WeaponId(SCREECHER_HANDS.into()),
            action: hands.action,
            timing: hands.timing,
        });
    }
    if let Some(drink) = drinking {
        return Some(drink.selection());
    }
    if let Some(HandReservation {
        action: HandAction::Flourish(id),
        timing,
    }) = reservation
    {
        return Some(Selection {
            weapon: WeaponId((*id).into()),
            action: WeaponAnimation::Equip,
            timing: *timing,
        });
    }
    if let Some(shield) = buildable_selection(buildables) {
        return Some(shield);
    }
    for inventory in std::iter::once(lethal).chain(tactical.0.iter()) {
        if !inventory.busy() {
            continue;
        }
        let profile = definition
            .content
            .weapon(&inventory.definition)?
            .throwable
            .as_ref()?;
        let (action, timing) = match inventory.state {
            ThrowState::Priming { remaining } => (
                WeaponAnimation::Prime,
                Some((profile.prime_seconds, remaining)),
            ),
            ThrowState::Cooking { .. } => (WeaponAnimation::Idle, None),
            ThrowState::Releasing { remaining, .. } => (
                WeaponAnimation::Fire,
                Some((
                    profile.throw_seconds,
                    profile.throw_seconds - profile.release_delay + remaining,
                )),
            ),
            ThrowState::Recovery { remaining } => (
                WeaponAnimation::Fire,
                Some((profile.throw_seconds, remaining)),
            ),
            ThrowState::Ready => continue,
        };
        return Some(Selection {
            weapon: inventory.definition.clone(),
            action,
            timing,
        });
    }
    let (placing, remaining) = mines.presentation_phase()?;
    let id = mines.definition.as_ref()?;
    let profile = definition.content.weapon(id)?.mine.as_ref()?;
    Some(Selection {
        weapon: id.clone(),
        action: if placing {
            WeaponAnimation::Prime
        } else {
            WeaponAnimation::Fire
        },
        timing: Some((
            if placing {
                profile.place_seconds
            } else {
                profile.recovery_seconds
            },
            remaining,
        )),
    })
}
fn shield_id(equipment: &crate::crafting::BuildableInventory) -> WeaponId {
    WeaponId(
        if equipment.owned.contains("riotshield_zm") {
            "weapon.riotshield_zm"
        } else {
            "weapon.tomb_shield_zm"
        }
        .into(),
    )
}

pub(super) fn buildable_selection(
    equipment: Option<&crate::crafting::BuildableInventory>,
) -> Option<Selection> {
    let equipment = equipment.filter(|e| e.shield_held)?;
    Some(Selection {
        weapon: shield_id(equipment),
        action: if equipment.shield_attack > 0. {
            WeaponAnimation::Melee
        } else {
            WeaponAnimation::Idle
        },
        timing: None,
    })
}
pub(super) fn select_visible(
    definition: Option<Res<GameDefinition>>,
    owners: Owners,
    portals: Query<(), With<crate::portals::Transit>>,
    rigs: Query<(Entity, &Rig, Has<crate::weapons::dead_air::Assembly>)>,
    assets: crate::rendering::animated_models::ViewmodelReadiness,
    mut views: Query<(&FirstPerson, &Children, &mut Visibility, &mut Transform)>,
    mut scopes: Query<(&scope::Scope, &mut Visibility), Without<FirstPerson>>,
    motions: Query<&crate::movement::MotionFeedback>,
    camera: Query<&Transform, (With<GameCamera>, Without<FirstPerson>)>,
    fixed: Res<Time<Fixed>>,
) {
    let Some(definition) = definition else {
        return;
    };
    for (owner, primary, lethal, tactical, mines, overrides) in &owners {
        let selected = selection(lethal, tactical, mines, overrides, &definition);
        let visible = selected
            .as_ref()
            .map(|s| &s.weapon)
            .or_else(|| primary.active().map(|w| &w.definition));
        let weapon = visible
            .filter(|_| !portals.contains(owner))
            .and_then(|id| definition.content.weapon(id));
        let overlay = weapon.and_then(|w| scope::active(primary, w, selected.is_some()));
        for (scope, mut visibility) in &mut scopes {
            visibility.set_if_neq(if overlay == Some(&scope.0) {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        }
        let feedback = motions.get(owner).map_or(Transform::IDENTITY, |motion| {
            motion.weapon_pose(
                fixed.overstep_fraction(),
                camera.single().map_or(Quat::IDENTITY, |pose| pose.rotation),
            )
        });
        for (view, children, mut visibility, mut pose) in &mut views {
            if view.owner != owner {
                continue;
            }
            // A scene can arrive after this frame's animation pass, several
            // frames before its counterpart. Reveal the assembled pose together.
            let ready = weapon.filter(|weapon| {
                overlay.is_none()
                    && weapon.id == view.weapon
                    && children
                        .iter()
                        .filter_map(|child| rigs.get(child).ok())
                        .all(|(entity, rig, assembled)| {
                            rig.knife
                                || (rig.attached
                                    && rig.playback.is_some()
                                    && if !rig.arms
                                        && crate::weapons::dead_air::is_custom(&rig.weapon)
                                    {
                                        assembled
                                    } else {
                                        *visibility != Visibility::Hidden || assets.ready(entity)
                                    })
                        })
            });
            if let Some(weapon) = ready {
                pose.translation = Vec3::from_array(weapon.view_offset) + feedback.translation;
                pose.rotation = feedback.rotation * viewmodel_basis();
                visibility.set_if_neq(Visibility::Inherited);
            } else {
                visibility.set_if_neq(Visibility::Hidden);
            }
        }
    }
}
