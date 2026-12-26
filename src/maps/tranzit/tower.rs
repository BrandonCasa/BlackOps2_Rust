//! Tower of Babble. Both stories observe ordinary gameplay events, with the
//! power switch selecting which unfinished path is listening.
use super::*;
use crate::{
    damage::EnemyDeath,
    equipment::{GrenadeInventory, TacticalInventory},
    life::{LifeState, Vitality},
};
use avogadro::Avogadro;
use fog::{Lamp, LampMode};
use std::collections::VecDeque;

mod effects;
mod radio;

const KILLS: u8 = 25;
const RANGE: f32 = 420. * INCH;
const EMP_TIME: f32 = 5.;
const EMP: &str = "weapon.emp_grenade_zm";

pub(super) fn install(app: &mut App) {
    app.add_systems(
        OnEnter(GameState::StartingSession),
        setup.in_set(SessionSetup::World),
    )
    .add_systems(
        FixedUpdate,
        (
            (prompts, radio::prompts)
                .after(GameStep::Movement)
                .before(crate::interactions::SelectInteraction),
            (plant, radio::operate).in_set(UseMap),
            (advance, effects::show, effects::travel, effects::temptation)
                .chain()
                .after(GameStep::Rewards)
                .before(GameStep::Zombies),
        )
            .run_if(in_state(GameState::Playing)),
    );
}

#[derive(Default)]
struct Maxis {
    sources: [Option<Vec3>; 2],
    charged: f32,
    grace: f32,
    ready: bool,
    trapped: bool,
    lights: Vec<usize>,
    nearby: bool,
    far: bool,
    stabbed: bool,
    shot: bool,
}
#[derive(Default)]
struct Richtofen {
    crafted: bool,
    cold: bool,
    resonating: bool,
    kills: u8,
    rejected: u32,
    disabled: Vec<usize>,
    time: f32,
    missed: u32,
    armed: [Option<Entity>; 8],
    spent: u32,
    lure: bool,
    light_hint: bool,
    failed_jet: bool,
    intro: f32,
}
#[derive(Component)]
pub(super) struct Tower {
    area: Volume,
    inside: bool,
    cycled: bool,
    power: bool,
    table: bool,
    intro: bool,
    maxis: Maxis,
    rich: Richtofen,
    owner: Option<Side>,
    pub complete: Option<Side>,
    lamps: Vec<usize>,
    lines: VecDeque<Line>,
    wait: f32,
    last: &'static str,
}
struct Line {
    name: &'static str,
    point: Option<Vec3>,
    gap: f32,
}
impl Tower {
    fn say(&mut self, name: &'static str, point: Option<Vec3>, gap: f32) {
        if self.last == name || self.lines.iter().any(|line| line.name == name) {
            return;
        }
        self.lines.push_back(Line { name, point, gap });
    }
    fn maxis(&mut self, name: &'static str, point: Vec3) {
        self.say(name, Some(point), 10.);
    }
    pub(super) fn turbine_hint(&mut self) -> bool {
        if !self.cycled || self.power || self.complete.is_some() || self.owner == Some(Side::Maxis)
        {
            return false;
        }
        self.maxis("vox_maxi_build_complete_0", inches(-6848., 5056., 56.));
        true
    }
    fn rich(&mut self, name: &'static str) {
        self.say(name, None, 45.);
    }
    fn finish(&mut self, side: Side, profile: &mut Profile) {
        self.complete = Some(side);
        self.owner = Some(side);
        self.lamps = if side == Side::Maxis {
            self.maxis.lights.clone()
        } else {
            self.rich.disabled.clone()
        };
        self.lines.clear();
        self.wait = 0.;
        profile.complete(MapId::TranZit, side);
    }
    fn switch(&mut self, on: bool, commands: &mut Commands) {
        if self.power == on {
            return;
        }
        self.power = on;
        self.lines.clear();
        self.wait = 0.;
        let point = inches(12072., 8496., -704.);
        if on {
            self.maxis = default();
            if !self.intro {
                self.wait = 2.;
                self.intro = true;
                self.maxis("vox_maxi_power_on_0", point);
            } else {
                self.say("vox_zmba_sidequest_emp_off_0", None, 7.);
                self.maxis("vox_maxi_emp_off_0", point);
            }
        } else {
            self.cycled = true;
            for id in self.rich.armed.iter().flatten() {
                commands.entity(*id).try_despawn();
            }
            self.rich = default();
            self.say("vox_maxi_power_off_0", Some(point), 7.);
            self.say("vox_zmba_sidequest_power_off_0", None, 15.);
        }
    }
}
#[derive(Component)]
struct Socket(usize);

fn setup(
    mut commands: Commands,
    game: Res<GameDefinition>,
    profile: Res<Profile>,
    difficulty: Res<crate::frontend::Difficulty>,
) {
    if !difficulty.quests_enabled() {
        return;
    }
    let area = Volume::new(game.site("sq_common_area"));
    commands.spawn((
        SessionEntity,
        Tower {
            area,
            inside: false,
            cycled: false,
            power: false,
            table: false,
            intro: false,
            maxis: default(),
            rich: default(),
            owner: profile.tower(MapId::TranZit),
            complete: None,
            lamps: Vec::new(),
            lines: VecDeque::new(),
            wait: 0.,
            last: "",
        },
        effects::Show::new(&game),
    ));
    for site in game.sites.iter().filter(|s| s.named("screecher_escape")) {
        let i = fog::AREAS
            .iter()
            .position(|&k| k == site.get("script_noteworthy"))
            .unwrap();
        let mut socket = UseSite::new("").disabled();
        socket.reach = 112. * INCH;
        socket.offset = Vec3::Y * 35. * INCH;
        commands.spawn((SessionEntity, site.pose, socket, Socket(i)));
    }
    radio::setup(&mut commands);
}

fn prompts(
    towers: Query<&Tower>,
    mut sockets: Query<(&Socket, &mut UseSite)>,
    lamps: Query<&Lamp>,
    players: Query<&TacticalInventory, With<Player>>,
) {
    let (Ok(t), Ok(stock)) = (towers.single(), players.single()) else {
        return;
    };
    let emp = stock
        .0
        .as_ref()
        .is_some_and(|s| s.definition.0 == EMP && s.count > 0 && !s.busy());
    let count = t.rich.armed.iter().flatten().count();
    for (Socket(i), mut site) in &mut sockets {
        site.enabled = false;
        if !t.power
            || t.complete.is_some()
            || t.rich.kills != KILLS
            || !lamps.iter().any(|l| l.index == *i && l.powered)
        {
            continue;
        }
        if t.rich.armed[*i].is_some() {
            site.hint("EMP grenade primed");
        } else if count >= 3 {
            site.hint("throw an EMP grenade to detonate the linked charges");
        } else if emp {
            site.prompt("prime an EMP grenade", 1.);
        } else {
            site.hint("an EMP grenade is required");
        }
    }
}
fn plant(
    mut commands: Commands,
    mut towers: Query<&mut Tower>,
    sockets: Query<(&Socket, &Transform)>,
    mut players: Query<(&mut TacticalInventory, &GrenadeInventory), With<Player>>,
    mut uses: MessageReader<Activated>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
) {
    let (Ok(mut t), Ok((mut tactical, grenade))) = (towers.single_mut(), players.single_mut())
    else {
        return;
    };
    if t.complete.is_some() || !t.power || t.rich.kills < KILLS || grenade.busy() {
        return;
    }
    for used in uses.read() {
        let Ok((Socket(i), pose)) = sockets.get(used.0) else {
            continue;
        };
        let Some(stock) = tactical
            .0
            .as_mut()
            .filter(|s| s.definition.0 == EMP && !s.busy() && s.count > 0)
        else {
            return;
        };
        if t.rich.armed[*i].is_some() || t.rich.armed.iter().flatten().count() >= 3 {
            continue;
        }
        stock.count -= 1;
        let mut planted = *pose;
        planted.translation.y += 2. * INCH;
        let e = prop(
            &mut commands,
            &game,
            &server,
            "t6_wpn_grenade_emp_world",
            planted,
        );
        t.rich.armed[*i] = Some(e);
        t.rich.spent += 1;
        sound(
            &mut commands,
            "zmb_buildable_piece_add",
            planted.translation,
        );
    }
}

fn advance(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut towers: Query<&mut Tower>,
    mut profile: ResMut<Profile>,
    players: Query<(Entity, &Transform, &Vitality, &TacticalInventory), With<Player>>,
    actors: Query<&Avogadro>,
    lamps: Query<&Lamp>,
    zombies: Query<&Transform, With<Zombie>>,
    mut deaths: MessageReader<EnemyDeath>,
    mut pulses: MessageWriter<EmpPulse>,
    power: Res<Power>,
    jet: Res<jet::Jet>,
    assembly: Res<Assembly>,
    mut mode: ResMut<LampMode>,
    mut fx: ResMut<Exploders>,
    access: Res<ZoneAccess>,
) {
    let (Ok(mut t), Ok((owner, body, life, tactical)), Ok(avo)) =
        (towers.single_mut(), players.single(), actors.single())
    else {
        return;
    };
    let dt = time.delta_secs();
    let center = t.area.pose.translation;
    t.inside = t.area.contains(body.translation);
    if t.complete.is_none() {
        t.switch(power.on, &mut commands);
        if !t.table && assembly.built(Recipe::Table) {
            t.table = true;
            if t.power {
                t.rich("vox_zmba_sidequest_jet_terminal_0");
            }
        }
        if !t.power && t.owner != Some(Side::Maxis) {
            t.charge(&power, &lamps, avo, &mut profile, dt);
        } else if t.power && t.owner != Some(Side::Richtofen) {
            if t.rich.intro < 5.
                && !access.occupied.iter().any(|z| {
                    matches!(
                        z.0.as_str(),
                        "zone.trans_6"
                            | "zone.trans_7"
                            | "zone.amb_cornfield"
                            | "zone.pow_ext1"
                            | "zone.prr"
                            | "zone.pcr"
                            | "zone.pow_warehouse"
                    )
                })
            {
                t.rich.intro += dt;
                if t.rich.intro >= 5. {
                    t.say("vox_zmba_sidequest_power_on_0", None, 45.);
                }
            }
            if !t.rich.crafted && assembly.built(Recipe::JetGun) {
                t.rich.crafted = true;
                t.rich("vox_zmba_sidequest_jet_complete_0");
            }
            if !t.rich.resonating {
                if t.rich.cold && jet.exploded && t.inside {
                    t.rich.resonating = true;
                    t.rich.cold = false;
                    t.say("vox_zmba_sidequest_jet_empty_0", None, 16.);
                } else if !t.inside || !jet.equipped || life.state() != LifeState::Standing {
                    if t.rich.cold && !t.rich.failed_jet {
                        t.rich.failed_jet = true;
                        t.say("vox_zmba_sidequest_jet_low_0", None, 10.);
                    }
                    t.rich.cold = false;
                } else if jet.heat < 1. && t.rich.crafted {
                    t.rich.cold = true;
                } else if !t.rich.cold && !t.rich.failed_jet {
                    t.rich.failed_jet = true;
                    t.say("vox_zmba_sidequest_jet_low_0", None, 10.);
                }
            }
            if !t.rich.lure
                && zombies
                    .iter()
                    .filter(|p| p.translation.distance_squared(center) < (850. * INCH).powi(2))
                    .take(5)
                    .count()
                    == 5
            {
                t.rich.lure = true;
                t.rich("vox_zmba_sidequest_zom_lure_0");
            }
            for death in deaths.read() {
                let hit = &death.0.impact;
                let Ok(zombie) = zombies.get(hit.target) else {
                    continue;
                };
                if zombie.translation.distance_squared(center) >= RANGE * RANGE {
                    continue;
                }
                if hit.category != DamageCategory::Explosive
                    && !matches!(hit.source, ImpactSource::Projectile(_))
                {
                    t.rich.rejected += 1;
                    continue;
                }
                if !t.rich.resonating {
                    t.rich("vox_zmba_sidequest_blow_mag_0");
                } else if t.rich.kills < KILLS {
                    t.rich.kills += 1;
                    if t.rich.kills == KILLS {
                        t.rich("vox_zmba_sidequest_blow_nomag_0");
                    }
                }
            }
            if t.rich.resonating
                && !t.rich.light_hint
                && tactical.0.as_ref().is_some_and(|s| s.definition.0 == EMP)
                && lamps
                    .iter()
                    .any(|l| l.origin.distance_squared(body.translation) < (350. * INCH).powi(2))
            {
                t.rich.light_hint = true;
                t.rich("vox_zmba_sidequest_near_light_0");
            }
            t.discharge(&lamps, &mut commands, owner, &mut profile, &mut pulses, dt);
        }
    }
    *mode = if t.complete.is_some() {
        LampMode::Normal
    } else if t.power && t.rich.resonating {
        LampMode::Richtofen
    } else if !t.power && t.maxis.trapped {
        LampMode::Maxis
    } else {
        LampMode::Normal
    };
    fx.set(
        416,
        power.on && !t.maxis.trapped && t.complete != Some(Side::Maxis),
    );
    t.wait -= dt;
    if t.wait <= 0.
        && let Some(line) = t.lines.pop_front()
    {
        t.last = line.name;
        t.wait = line.gap;
        if let Some(point) = line.point {
            sound(&mut commands, line.name, point);
        } else {
            audio::emit(&mut commands, line.name, SoundSource::attached(owner));
        }
    }
}

impl Tower {
    fn charge(
        &mut self,
        power: &Power,
        lamps: &Query<&Lamp>,
        avo: &Avogadro,
        profile: &mut Profile,
        dt: f32,
    ) {
        let point = inches(7737., -416., -142.);
        let touching =
            |p: Vec3| self.area.contains(p) || self.area.contains(p + Vec3::Y * 30. * INCH);
        let near = avo.active() && avo.position.distance_squared(point) < (2000. * INCH).powi(2);
        let inside = avo.active() && touching(avo.position);
        let stun = avo.stun.is_some_and(touching);
        let mut tower = power.turbines.iter().copied().filter(|p| touching(*p));
        let next = [tower.next(), tower.next()];
        if !self.maxis.trapped {
            if near && !self.maxis.nearby {
                self.maxis.nearby = true;
                self.maxis("vox_maxi_avogadro_near_0", point);
            }
            if avo.shot && !self.maxis.shot {
                self.maxis.shot = true;
                self.maxis("vox_maxi_shoot_avogadro_0", avo.position);
            }
            if avo.stabbed && !self.maxis.stabbed {
                self.maxis.stabbed = true;
                self.maxis("vox_maxi_avogadro_stab_0", avo.position);
            }
            if self.inside && self.cycled && !near && !self.maxis.far {
                self.maxis.far = true;
                self.maxis("vox_maxi_avogadro_far_0", point);
            }
            if next != self.maxis.sources {
                self.maxis.sources = next;
                self.maxis.charged = 0.;
                if next[1].is_some() {
                    self.maxis(
                        if inside {
                            "vox_maxi_turbine_2tower_avo_0"
                        } else {
                            "vox_maxi_turbine_2tower_0"
                        },
                        point,
                    );
                } else if next[0].is_some() {
                    self.maxis("vox_maxi_turbine_1tower_0", point);
                }
            }
            if next[1].is_some() {
                self.maxis.charged += dt;
                if self.maxis.charged >= 2. {
                    self.maxis.ready = true;
                    self.maxis.grace = 2.;
                }
            } else if self.maxis.ready {
                self.maxis.grace -= dt;
                if self.maxis.grace <= 0. {
                    self.maxis.ready = false;
                    self.maxis("vox_maxi_turbines_out_0", point);
                }
            }
            if self.maxis.ready && stun {
                self.maxis.trapped = true;
                self.maxis("vox_maxi_avogadro_emp_0", point);
            }
        }
        if !self.cycled {
            return;
        }
        let mut active = Vec::with_capacity(2);
        for lamp in lamps.iter().filter(|l| l.powered) {
            if power.turbines.iter().any(|&p| lamp.near(p)) {
                active.push(lamp.index);
                if active.len() == 2 {
                    break;
                }
            }
        }
        if self.maxis.lights.len() != active.len()
            && let Some(l) = lamps.iter().find(|l| Some(&l.index) == active.last())
        {
            if active.len() == 1 {
                self.maxis("vox_maxi_turbine_1light_0", l.origin);
            } else if !self.maxis.trapped {
                self.maxis("vox_maxi_turbine_2light_off_0", l.origin);
            }
        }
        self.maxis.lights = active;
        if self.maxis.lights.len() == 2 && self.maxis.trapped {
            self.finish(Side::Maxis, profile);
            self.maxis("vox_maxi_turbine_2light_on_0", point);
        }
    }

    fn discharge(
        &mut self,
        lamps: &Query<&Lamp>,
        commands: &mut Commands,
        owner: Entity,
        profile: &mut Profile,
        pulses: &mut MessageWriter<EmpPulse>,
        dt: f32,
    ) {
        if self.rich.time > 0. {
            self.rich.time = (self.rich.time - dt).max(0.);
            if self.rich.time <= 0. {
                self.rich.missed += 1;
                self.rich.disabled.clear();
                self.rich("vox_zmba_sidequest_3emp_mag_0");
            }
        }
        let mut trigger = false;
        for lamp in lamps {
            if lamp.powered {
                self.rich.disabled.retain(|&i| i != lamp.index);
            }
            if !lamp.lost_power {
                continue;
            }
            if self.rich.kills < KILLS {
                self.rich("vox_zmba_sidequest_emp_nomag_0");
                continue;
            }
            if !self.rich.disabled.contains(&lamp.index) {
                self.rich.disabled.push(lamp.index);
                if self.rich.time <= 0. {
                    self.rich.time = EMP_TIME;
                }
            }
            if self.rich.armed[lamp.index].is_none() {
                trigger = true;
            }
        }
        // Solo players can leave three paid charges. All four lights still have
        // to lose power to genuine EMP blasts in the standard five-second window.
        if trigger && self.rich.armed.iter().flatten().count() == 3 {
            for lamp in lamps {
                if let Some(charge) = self.rich.armed[lamp.index].take() {
                    commands.entity(charge).try_despawn();
                    pulses.write(EmpPulse {
                        owner,
                        center: lamp.origin,
                        radius: RANGE,
                    });
                    sound(commands, "wpn_emp_explode", lamp.origin);
                    native_fx::emit(
                        commands,
                        "maps/zombie/fx_zmb_wep_emp_explo",
                        Transform::from_translation(lamp.origin),
                    );
                }
            }
        }
        if self.rich.disabled.len() >= 4 {
            self.finish(Side::Richtofen, profile);
            self.rich("vox_zmba_sidequest_4emp_mag_0");
            for charge in self.rich.armed.iter_mut().filter_map(Option::take) {
                commands.entity(charge).try_despawn();
            }
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    use serde_json::json;
    if let Ok((t, e)) = world.query::<(&Tower, &effects::Show)>().single(world) {
        result["tower"] = json!({
            "origin":t.area.pose.translation.to_array(),"inside":t.inside,"cycled":t.cycled,
            "owner":t.owner,"complete":t.complete,"table":t.table,"active_lamps":t.lamps,
            "maxis":{"sources":t.maxis.sources.map(|p|p.map(|v|v.to_array())),"charged":t.maxis.charged,
                "ready":t.maxis.ready,"trapped":t.maxis.trapped,"lights":t.maxis.lights},
            "richtofen":{"jet_built":t.rich.crafted,"cold":t.rich.cold,"resonating":t.rich.resonating,
                "kills":t.rich.kills,"rejected":t.rich.rejected,"required":KILLS,"disabled":t.rich.disabled,
                "armed":t.rich.armed.map(|s|s.is_some()),"spent":t.rich.spent,
                "seconds_left":t.rich.time,"missed":t.rich.missed},
            "voice":t.last,"lightning":e.lightning,"runners":e.runners,"rewards":e.rewards,
        });
    }
    if let Ok(position) = world.query::<&Avogadro>().single(world).map(|a| a.position)
        && let Ok(t) = world.query::<&Tower>().single(world)
    {
        result["avogadro"]["in_tower"] =
            json!(t.area.contains(position) || t.area.contains(position + Vec3::Y * 30. * INCH));
    }
    radio::inspect(world, result);
}
