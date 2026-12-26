//! Use the normal weapon socket and hand rig. The grab is an offhand
//! presentation and never changes the contents of a weapon slot.
use super::*;
use crate::origins::content::WeaponAnimation;

pub(super) fn install(app: &mut App) {
    app.add_systems(
        FixedUpdate,
        update
            .after(GameStep::Damage)
            .before(GameStep::Rewards)
            .run_if(in_state(GameState::Playing)),
    );
}

// Lengths from viewmodel_zomb_s_arms_pullout and _putaway, sampled at 30 Hz.
const PULL_OUT: f32 = 25. / 30.;
const PUT_AWAY: f32 = 24. / 30.;

fn update(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut players: Query<(Entity, Has<DenizenAttack>, Option<&mut DenizenHands>), With<Player>>,
) {
    for (owner, attached, state) in &mut players {
        let Some(mut hands) = state else {
            if attached {
                commands.entity(owner).insert(DenizenHands {
                    action: WeaponAnimation::Equip,
                    timing: Some((PULL_OUT, PULL_OUT)),
                });
            }
            continue;
        };
        if attached && hands.action == WeaponAnimation::Unequip {
            hands.action = WeaponAnimation::Equip;
            hands.timing = Some((PULL_OUT, PULL_OUT));
        } else if !attached && hands.action != WeaponAnimation::Unequip {
            hands.action = WeaponAnimation::Unequip;
            hands.timing = Some((PUT_AWAY, PUT_AWAY));
        }
        if let Some((_, remaining)) = hands.timing.as_mut() {
            *remaining -= time.delta_secs();
            if *remaining <= 0. {
                if attached {
                    hands.action = WeaponAnimation::Idle;
                    hands.timing = None;
                } else {
                    commands.entity(owner).remove::<DenizenHands>();
                }
            }
        }
    }
}
