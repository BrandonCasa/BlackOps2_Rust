use super::*;
use crate::{
    achievements::{Achievements, earn},
    damage::EnemyDeath,
    interactions::InteractionFocus,
    origins::PerkId,
    perks::PerkDrinking,
    rounds::RoundStarted,
};
use std::collections::BTreeSet;

#[derive(Resource, Default)]
struct Progress {
    flung: u32,
    purchased: BTreeSet<PerkId>,
    packed: bool,
    collections: u32,
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<Progress>()
        .add_systems(
            OnEnter(GameState::StartingSession),
            crate::session::reset::<Progress>.in_set(SessionSetup::Prepare),
        )
        .add_systems(
            FixedUpdate,
            (feats, purchases)
                .after(GameStep::Rounds)
                .run_if(in_state(GameState::Playing)),
        );
}

fn feats(
    mut progress: ResMut<Progress>,
    mut awards: ResMut<Achievements>,
    mut deaths: MessageReader<EnemyDeath>,
    mut rounds: MessageReader<RoundStarted>,
    session: Res<Session>,
    power: Res<Power>,
    players: Query<(&Player, &Transform)>,
) {
    for death in deaths.read() {
        let source = death.0.impact.source.id();
        if source == "weapon.equip_springpad_zm" {
            progress.flung += 1;
            if progress.flung == 10 {
                earn(&mut awards, "ZM_DLC1_VERTIGONER", "Vertigoner");
            }
        }
    }
    if rounds.read().any(|r| r.round == 10) && !power.on {
        earn(
            &mut awards,
            "ZM_DLC1_MAD_WITHOUT_POWER",
            "Mad Without Power",
        );
    }
    if session.round >= 2 || awards.earned.contains("ZM_DLC1_FACING_THE_DRAGON") {
        return;
    }
    let Ok((player, body)) = players.single() else {
        return;
    };
    let feet = body.translation - Vec3::Y * player.height * 0.5;
    let location = Vec3::new(2209., 3200., -693.) * INCH;
    if feet.distance_squared(location) <= (350. * INCH).powi(2) {
        let dragon = Vec3::new(971., 3800., -43.) * INCH;
        let forward = Quat::from_euler(EulerRot::YXZ, player.yaw, player.pitch, 0.) * Vec3::NEG_Z;
        if (dragon - feet).normalize_or_zero().dot(forward) > 0.95 {
            earn(
                &mut awards,
                "ZM_DLC1_FACING_THE_DRAGON",
                "Facing the Dragon",
            );
        }
    }
}

fn purchases(
    mut awards: ResMut<Achievements>,
    mut progress: ResMut<Progress>,
    drinks: Query<&PerkDrinking, (With<Player>, Added<PerkDrinking>)>,
    focus: Res<InteractionFocus>,
    machines: Query<&Station>,
    stations: Res<Stations>,
) {
    if let Ok(drink) = drinks.single() {
        progress.purchased.insert(drink.perk.clone());
    }
    if progress.collections != stations.collections {
        progress.collections = stations.collections;
        if focus
            .target
            .is_some_and(|e| matches!(machines.get(e), Ok(Station::PackAPunch)))
        {
            progress.packed = true;
        }
    }
    if progress.is_changed() && progress.packed && progress.purchased.len() >= 6 {
        earn(&mut awards, "ZM_DLC1_SHAFTED", "Shafted");
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &World, result: &mut serde_json::Value) {
    if let Some(p) = world.get_resource::<Progress>() {
        let best = world.resource::<sliquifier::Goo>().best_shot;
        result["dierise_awards"] = serde_json::json!({"flung":p.flung, "one_shot":best,
            "purchased":p.purchased,"packed":p.packed});
    }
}
