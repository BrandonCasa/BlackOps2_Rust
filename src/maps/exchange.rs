//! The three solo maps share the cash box and one-weapon locker rules.
use super::*;
use crate::{
    audio,
    environment::support::{EnvironmentOwner, EnvironmentalHit, ShootableEnvironment},
    gameplay::Session,
    interactions::{InteractionFocus, InteractionRejection},
    life::{LifeState, Vitality},
    origins::{WeaponDefinition, WeaponDelivery},
    player::Player,
    weapons::{AmmoSnapshot, WeaponAction, WeaponInventory},
};
use avian3d::prelude::{CollisionLayers, Sensor};

pub(super) struct Plugin;
impl bevy::app::Plugin for Plugin {
    fn build(&self, app: &mut App) {
        if is_origins(app) {
            return;
        }
        app.init_resource::<Account>()
            .add_systems(
                OnEnter(GameState::StartingSession),
                (
                    crate::session::reset::<Account>.in_set(SessionSetup::Prepare),
                    setup.in_set(SessionSetup::World),
                ),
            )
            .add_systems(
                FixedUpdate,
                (
                    (prompts, transfer).chain().in_set(UseMap),
                    teller
                        .after(GameStep::Combat)
                        .in_set(GameStep::Rewards)
                        .run_if(in_state(GameState::Playing)),
                ),
            );
    }
}

const UNIT: u32 = 1000;
const LIMIT: u32 = 250_000;
const FEE: u32 = 100;

#[derive(Resource, Default)]
pub(super) struct Account {
    pub(super) balance: u32,
    pub(super) locker: Option<AmmoSnapshot>,
    lockout: f32,
    teller: bool,
    pub(super) accessed: bool,
    cash: u32,
    drop: Option<Entity>,
    remaining: f32,
}

#[derive(Component)]
enum Station {
    Deposit,
    Withdraw,
    Locker,
    Transfer(Vec3),
}
#[derive(Component)]
struct Teller;

fn setup(
    mut commands: Commands,
    game: Res<GameDefinition>,
    profile: Res<Profile>,
    mut account: ResMut<Account>,
) {
    account.balance = profile.balance.min(LIMIT);
    account.locker = profile.locker.clone();
    let native = |x: f32, y: f32, z: f32| Vec3::new(x, z, -y) * INCH;
    let [deposit, withdraw, locker] = match game.map {
        MapId::TranZit => [
            native(588., 402., 6.),
            native(588., 496., 6.),
            native(8236., -6844., 144.),
        ],
        MapId::DieRise => [
            native(2247., 553., 1326.),
            native(2280., 611., 1330.),
            native(2159., 610., 1343.),
        ],
        MapId::Buried => ["bank_deposit", "bank_withdraw", "weapons_locker"]
            .map(|key| game.site(key).pose.translation),
        _ => return,
    };
    for (pos, kind) in [
        (deposit, Station::Deposit),
        (withdraw, Station::Withdraw),
        (locker, Station::Locker),
    ] {
        commands.spawn((
            SessionEntity,
            Transform::from_translation(pos),
            kind,
            UseSite::new("").disabled(),
        ));
    }
    if let Some(site) = game
        .sites
        .iter()
        .find(|s| s.named("bank_teller_tazer_trig"))
    {
        let trigger = game.site(site.get("target"));
        let spot = game.site(trigger.get("target")).pose.translation - Vec3::Y * 40. * INCH;
        commands.spawn((
            SessionEntity,
            Transform::from_translation(trigger.pose.translation - Vec3::X * 25. * INCH),
            Station::Transfer(spot),
            UseSite::new("").disabled(),
        ));
        commands.spawn((
            SessionEntity,
            site.pose,
            Teller,
            site.collider.clone().expect("bank teller damage brush"),
            Sensor,
            CollisionLayers::NONE,
            EnvironmentOwner::Quest,
            ShootableEnvironment,
        ));
    }
}

fn can_store(definition: &WeaponDefinition) -> bool {
    matches!(
        definition.mechanics.delivery,
        WeaponDelivery::Hitscan | WeaponDelivery::Projectile
    ) && !matches!(
        definition.id.0.as_str(),
        "weapon.slowgun_zm"
            | "weapon.slowgun_upgraded_zm"
            | "weapon.slipgun_zm"
            | "weapon.slipgun_upgraded_zm"
            | "weapon.jetgun_zm"
            | "weapon.jetgun_upgraded_zm"
            | "weapon.bouncingbetty_zm"
            | "weapon.time_bomb_zm"
    )
}

fn prompts(
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    mut account: ResMut<Account>,
    players: Query<&WeaponInventory, With<Player>>,
    session: Res<Session>,
    mut sites: Query<(&Station, &mut UseSite)>,
    mut previous: Local<Option<(u32, u32, bool, usize, bool, bool)>>,
) {
    let Ok(inventory) = players.single() else {
        return;
    };
    if account.lockout > 0. {
        account.lockout = (account.lockout - time.delta_secs()).max(0.);
    }
    let active = inventory.definition(&game.content.weapons);
    let valid = active.is_some_and(can_store);
    let count = inventory.owned().count();
    let state = (
        session.points,
        account.balance,
        valid,
        count,
        account.lockout > 0.,
        inventory.action == WeaponAction::Ready,
    );
    if previous.as_ref() == Some(&state) && !account.is_changed() {
        return;
    }
    *previous = Some(state);
    for (kind, mut site) in &mut sites {
        match kind {
            Station::Deposit if account.balance >= LIMIT => site.hint("Account full"),
            Station::Deposit if session.points < UNIT => {
                site.hint("1,000 points required to deposit")
            }
            Station::Deposit => site.prompt(
                format!("deposit 1,000 points  •  Balance {}", account.balance),
                0.,
            ),
            Station::Withdraw if account.balance < UNIT => site.hint("Account empty"),
            Station::Withdraw => site.prompt(
                format!(
                    "withdraw 1,000 points for a 100 point fee  •  Balance {}",
                    account.balance
                ),
                0.,
            ),
            Station::Transfer(_) if !account.teller => site.enabled = false,
            Station::Transfer(_) if session.points < UNIT + FEE => {
                site.hint("1,100 points required")
            }
            Station::Transfer(_) => site.prompt("transfer 1,000 points for a 100 point fee", 0.),
            Station::Locker if account.lockout > 0. || inventory.action != WeaponAction::Ready => {
                site.enabled = false
            }
            Station::Locker
                if !valid && (account.locker.is_none() || count >= inventory.capacity()) =>
            {
                site.hint("This weapon cannot be stored")
            }
            Station::Locker if account.locker.is_none() => site.prompt("store weapon", 0.),
            Station::Locker => site.prompt(
                if count >= inventory.capacity() {
                    "swap weapon"
                } else {
                    "retrieve weapon"
                },
                0.,
            ),
        }
    }
}

fn swap(
    inventory: &mut WeaponInventory,
    locker: &mut Option<AmmoSnapshot>,
    weapons: &[WeaponDefinition],
) -> bool {
    if inventory.action != WeaponAction::Ready {
        return false;
    }
    let current = inventory.definition(weapons);
    if let Some(stored) = locker.as_ref() {
        let Some(weapon) = weapons.iter().find(|w| w.id == stored.weapon.definition) else {
            return false;
        };
        if !can_store(weapon) {
            return false;
        }
        let same = |id: &crate::origins::WeaponId| {
            *id == weapon.id
                || weapon.upgraded.as_ref() == Some(id)
                || weapons
                    .iter()
                    .any(|w| w.id == *id && w.upgraded.as_ref() == Some(&weapon.id))
        };
        if inventory
            .owned()
            .any(|(slot, w)| slot != inventory.active_slot() && same(&w.definition))
        {
            return false;
        }
        let exchange = inventory.owned().count() >= inventory.capacity()
            || current.is_some_and(|w| same(&w.id));
        let outgoing = if exchange {
            let Some(def) = current.filter(|w| can_store(w)) else {
                return false;
            };
            let snapshot = inventory.ammo_snapshot(def);
            if inventory.replace(inventory.active_slot(), weapon).is_err() {
                return false;
            }
            snapshot
        } else {
            if inventory.receive(weapon).is_err() {
                return false;
            }
            None
        };
        inventory.restore_received(weapon, stored);
        inventory.set_attachment(&weapon.id, stored.weapon.attachment.clone());
        *locker = outgoing;
    } else {
        let Some(def) = current.filter(|w| can_store(w)) else {
            return false;
        };
        let Some(fallback) = weapons.iter().find(|w| w.id.0 == "weapon.zombie_fists_zm") else {
            return false;
        };
        let snapshot = inventory.ammo_snapshot(def);
        if inventory.deposit_active().is_err() {
            return false;
        }
        *locker = snapshot;
        if let Some(next) = inventory.definition(weapons) {
            inventory.equip_new(next);
        } else {
            let _ = inventory.receive(fallback);
        }
    }
    true
}

fn transfer(
    mut commands: Commands,
    mut profile: ResMut<Profile>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut activations: MessageReader<Activated>,
    sites: Query<(&Station, &Transform)>,
    mut players: Query<&mut WeaponInventory, With<Player>>,
    mut account: ResMut<Account>,
    mut session: ResMut<Session>,
    mut focus: ResMut<InteractionFocus>,
) {
    let Ok(mut inventory) = players.single_mut() else {
        return;
    };
    for e in activations.read() {
        let Ok((station, pose)) = sites.get(e.0) else {
            continue;
        };
        let cue = match station {
            Station::Deposit if account.balance < LIMIT && session.points >= UNIT => {
                session.points -= UNIT;
                account.balance += UNIT;
                "zmb_vault_bank_deposit"
            }
            Station::Withdraw if account.balance >= UNIT => {
                session.points = session.points.saturating_add(UNIT - FEE);
                account.balance -= UNIT;
                account.accessed = true;
                "zmb_vault_bank_withdraw"
            }
            Station::Locker if account.lockout <= 0. => {
                let removing = account.locker.is_some();
                if !swap(&mut inventory, &mut account.locker, &game.content.weapons) {
                    focus.rejection = Some(InteractionRejection::Unavailable);
                    continue;
                }
                account.lockout = 0.5;
                if removing {
                    account.accessed = true;
                    "evt_fridge_locker_open"
                } else {
                    "evt_fridge_locker_close"
                }
            }
            Station::Transfer(spot) if account.teller && session.points >= UNIT + FEE => {
                session.points -= UNIT + FEE;
                account.cash = account.cash.saturating_add(UNIT);
                account.accessed = true;
                account.remaining = 30.;
                if account.drop.is_none() {
                    account.drop = Some(prop(
                        &mut commands,
                        &game,
                        &server,
                        "zombie_z_money_icon",
                        Transform::from_translation(*spot + Vec3::Y * 40. * INCH),
                    ));
                }
                "zmb_vault_bank_deposit"
            }
            _ => continue,
        };
        if !matches!(station, Station::Transfer(_)) {
            profile.balance = account.balance;
            profile.locker = account.locker.clone();
        }
        if let Some(alias) = audio::resolve_alias(&game, cue) {
            sound(&mut commands, alias, pose.translation);
        }
    }
}

fn teller(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut hits: MessageReader<EnvironmentalHit>,
    targets: Query<(), With<Teller>>,
    players: Query<(&Transform, &Vitality), With<Player>>,
    mut drops: Query<&mut Transform, Without<Player>>,
    mut account: ResMut<Account>,
    mut session: ResMut<Session>,
) {
    for hit in hits.read() {
        if targets.contains(hit.target)
            && hit.native_mod == Some(7)
            && hit.amount == 1500
            && players.contains(hit.attacker)
        {
            account.teller = true;
        }
    }
    let Some(entity) = account.drop else {
        return;
    };
    let Ok(mut pose) = drops.get_mut(entity) else {
        return;
    };
    pose.rotate_y(time.delta_secs() * 1.5);
    account.remaining -= time.delta_secs();
    let collected = players.single().is_ok_and(|(t, v)| {
        v.state() == LifeState::Standing && t.translation.distance(pose.translation) < 1.2
    });
    if collected || account.remaining <= 0. {
        if collected {
            session.award(account.cash);
            sound(&mut commands, "zmb_vault_bank_withdraw", pose.translation);
        }
        commands.entity(entity).despawn();
        account.drop = None;
        account.teller = false;
        account.cash = 0;
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    if let Some(account) = world.get_resource::<Account>() {
        result["exchange"] = serde_json::json!({
            "balance":account.balance,"stored":account.locker.as_ref().map(|a|&a.weapon.definition),
            "teller":account.teller,"pending":account.cash,
            "switch":world.get_resource::<GameDefinition>().and_then(|game|
                game.sites.iter().find(|s|s.named("bank_teller_tazer_trig")).map(|s|s.pose.translation)),
            "cash":account.drop.and_then(|entity|world.get::<Transform>(entity)).map(|pose|pose.translation)
        });
    }
}
