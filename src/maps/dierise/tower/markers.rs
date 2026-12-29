use super::*;

const LIFTS: [&str; 4] = ["bldg1b", "bldg1d", "bldg3b", "bldg3c"];

#[derive(Component)]
pub(super) struct Symbol {
    index: usize,
    lit: bool,
    lift: bool,
    floor: Transform,
    original: Transform,
    visibility: Visibility,
}

#[derive(Component)]
pub(super) struct Plate {
    index: usize,
    pose: Transform,
    volume: Collider,
    occupied: bool,
}

pub(super) fn setup(
    mut commands: Commands,
    game: Res<GameDefinition>,
    mut session: ResMut<Session>,
    mut tower: ResMut<Tower>,
    roots: Query<(Entity, &MapBrush, &Transform, Option<&Visibility>)>,
) {
    tower.order = [0, 1, 2, 3];
    crate::economy::source_shuffle(&mut tower.order, &mut session);
    let bind = |commands: &mut Commands,
                site: &Site,
                index: usize,
                lift: bool,
                lit: bool,
                floor: Transform| {
        let key = format!("brush.native.{}", site.id);
        let (root, _, pose, visibility) = roots
            .iter()
            .find(|(_, b, ..)| b.id == key)
            .expect("dragon symbol brush");
        commands.entity(root).insert((
            Symbol {
                index,
                lit,
                lift,
                floor,
                original: *pose,
                visibility: visibility.copied().unwrap_or_default(),
            },
            if lit || lift {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            },
        ));
    };
    for icon in game.sites.named("elevator_dragon_icon") {
        let name = icon.get("script_noteworthy");
        let index = LIFTS
            .iter()
            .position(|id| *id == name)
            .expect("dragon lift");
        let lit = game
            .sites
            .named("elevator_dragon_lit")
            .find(|s| s.get("script_noteworthy") == format!("{name}_elevator_lit"))
            .expect("lit dragon lift");
        bind(&mut commands, icon, index, true, false, icon.pose);
        bind(&mut commands, lit, index, true, true, icon.pose);
    }
    let unlit: Vec<_> = game
        .sites
        .iter()
        .filter(|s| s.get("script_noteworthy") == "atd2_marker_unlit")
        .collect();
    let lit: Vec<_> = game.sites.named("atd2_marker_lit").collect();
    for (i, site) in game.sites.named("trig_atd_drg_puzzle").enumerate() {
        let at = unlit
            .iter()
            .position(|s| s.named(site.get("target")))
            .expect("floor symbol");
        bind(&mut commands, unlit[at], i, false, false, unlit[at].pose);
        bind(&mut commands, lit[at], i, false, true, unlit[at].pose);
        commands.spawn((
            SessionEntity,
            Plate {
                index: i,
                pose: site.pose,
                volume: site.collider.clone().expect("dragon floor trigger"),
                occupied: false,
            },
        ));
    }
}

pub(super) fn restore(mut commands: Commands, symbols: Query<(Entity, &Symbol)>) {
    for (entity, symbol) in &symbols {
        commands
            .entity(entity)
            .remove::<Symbol>()
            .insert((symbol.original, symbol.visibility));
    }
}

pub(super) fn display(
    tower: Res<Tower>,
    lifts: Query<(&Shaft, &Transform)>,
    mut symbols: Query<(&Symbol, &mut Visibility, &mut Transform), Without<Shaft>>,
) {
    for (s, mut visible, mut pose) in &mut symbols {
        let lit = if s.lift {
            let Some((_, t)) = lifts.iter().find(|(car, _)| car.name == LIFTS[s.index]) else {
                continue;
            };
            let top = t.translation + Vec3::Y * 134. * INCH;
            pose.set_if_neq(t.with_translation(top));
            tower.lifts[s.index]
        } else {
            pose.set_if_neq(s.floor);
            tower.order[..tower.symbols].contains(&s.index)
        };
        visible.set_if_neq(if lit == s.lit {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

pub(super) fn touch(
    mut commands: Commands,
    mut tower: ResMut<Tower>,
    mut sequence: ResMut<signals::Sequence>,
    power: Res<Power>,
    assembly: Res<Assembly>,
    players: Query<(&Transform, &Collider, &PlatformSupport), With<Player>>,
    shafts: Query<(&Shaft, &Transform)>,
    mut plates: Query<&mut Plate>,
) {
    if tower.stage == Stage::Power && power.on && assembly.built(Recipe::Table) {
        tower.stage = Stage::Elevators;
        sequence.say("vox_zmba_sidequest_power_on_0");
    }
    let Ok((body, shape, floor)) = players.single() else {
        return;
    };
    if tower.stage == Stage::Elevators
        && let Some((shaft, car)) = floor.entity.and_then(|e| shafts.get(e).ok())
        && let Some(i) = LIFTS.iter().position(|name| *name == shaft.name)
    {
        let delta = body.translation - car.translation;
        // One local player can hold the four occupied switches in succession.
        if !tower.lifts[i] && delta.y > 125. * INCH && delta.xz().length() < 58. * INCH {
            tower.lifts[i] = true;
            sound(&mut commands, "zmb_sq_symbol_light", body.translation);
            if tower.lifts.iter().all(|v| *v) {
                tower.stage = Stage::Dragons;
                sequence.say("vox_zmba_sidequest_activ_dragons_0");
                sequence.say("vox_maxi_sidequest_activ_dragons_0");
            }
        }
    }
    if tower.stage != Stage::Dragons {
        return;
    }
    for mut plate in &mut plates {
        let touching = contact_query::intersection_test(
            shape,
            body.translation,
            body.rotation,
            &plate.volume,
            plate.pose.translation,
            plate.pose.rotation,
        )
        .unwrap_or(false);
        let entered = touching && !plate.occupied;
        plate.occupied = touching;
        if !entered || tower.order[..tower.symbols].contains(&plate.index) {
            continue;
        }
        if tower.order[tower.symbols] != plate.index {
            tower.symbols = 0;
            sound(&mut commands, "zmb_sq_symbol_fade", plate.pose.translation);
            sequence.say("vox_maxi_sidequest_sec_symbols_0");
            continue;
        }
        sound(&mut commands, "zmb_sq_symbol_light", plate.pose.translation);
        sequence.say(format!("vox_zmba_sidequest_sec_symbols_{}", tower.symbols));
        tower.symbols += 1;
        if tower.symbols == tower.order.len() {
            tower.stage = Stage::Lions;
            sequence.say("vox_maxi_sidequest_sec_symbols_1");
            break;
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, data: &mut serde_json::Value) {
    data["lift_names"] = serde_json::json!(LIFTS);
    data["plates"] = serde_json::json!(world.query::<&Plate>().iter(world)
        .map(|s| serde_json::json!({"index":s.index,"position":s.pose.translation, "occupied":s.occupied}))
        .collect::<Vec<_>>());
}
