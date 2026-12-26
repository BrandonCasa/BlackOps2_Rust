use super::*;

#[derive(Component)]
pub(super) struct ClaymoreWall;

#[derive(Component)]
pub(super) struct WallDisplay {
    model: Entity,
    sound: Vec3,
    end: Vec3,
    slide: Vec3,
    elapsed: Option<f32>,
}

// _zm_weapons.csc associates the chalk with the trigger and the weapon with
// a separate, inset script_struct. Their angles may differ (e.g. Claymores).
pub(crate) fn place(
    commands: &mut Commands,
    game: &GameDefinition,
    server: &AssetServer,
    trigger: Entity,
    placement: &str,
) {
    let id: u32 = placement
        .strip_prefix("placement.wall.")
        .and_then(|id| id.parse().ok())
        .expect("wall buy source id");
    let site = game
        .sites
        .iter()
        .find(|s| s.id == id)
        .expect("wall buy source");
    let weapon = site.get("zombie_weapon_upgrade");
    if weapon == "claymore_zm" {
        commands.entity(trigger).insert(ClaymoreWall);
    }
    let suffix = match weapon {
        "beretta93r_zm" => "berreta93r",
        "bowie_knife_zm" => "bowie",
        "rottweil72_zm" => "olympia",
        "sticky_grenade_zm" => "semtex",
        "svu_zm" => "svuas",
        "tazer_knuckles_zm" => "taseknuck",
        name => name.trim_end_matches("_zm"),
    };
    crate::native_fx::emit(
        commands,
        &format!("maps/zombie/fx_zmb_wall_buy_{suffix}"),
        site.pose,
    );
    let target = game.site(site.get("target"));
    let model = target.spawn(commands, game, server);
    commands.entity(model).insert(Visibility::Hidden);
    let yaw_offset = target
        .get("script_vector")
        .split_whitespace()
        .nth(1)
        .map_or(0., |value| value.parse::<f32>().unwrap().to_radians());
    let right = Quat::from_rotation_y(yaw_offset) * target.pose.rotation * Vec3::Z;
    commands.entity(trigger).insert(WallDisplay {
        model,
        sound: site.pose.translation,
        end: target.pose.translation,
        slide: right * (8. * INCH),
        elapsed: None,
    });
}

pub(crate) fn purchased(commands: &mut Commands, trigger: Entity) {
    commands
        .entity(trigger)
        .entry::<WallDisplay>()
        .and_modify(|mut wall| {
            wall.elapsed.get_or_insert(0.);
        });
}

pub(super) fn animate(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    owners: Query<&crate::mines::MineInventory, With<crate::player::Player>>,
    claymores: Query<(Entity, Has<Inaccessible>), With<ClaymoreWall>>,
    mut walls: Query<(Entity, &mut WallDisplay)>,
    mut models: Query<(&mut Visibility, &mut Transform)>,
) {
    // _zm_weap_claymore hides every purchase trigger while the player owns
    // the equipment, even when the current round's two mines are spent.
    if let Ok(stock) = owners.single() {
        let owned = stock
            .definition
            .as_ref()
            .is_some_and(|id| id.0 == "weapon.claymore_zm");
        for (trigger, hidden) in &claymores {
            if owned && !hidden {
                commands.entity(trigger).insert(Inaccessible);
            } else if !owned && hidden {
                commands.entity(trigger).remove::<Inaccessible>();
            }
        }
    }
    for (trigger, mut wall) in &mut walls {
        let Some(elapsed) = wall.elapsed.as_mut() else {
            continue;
        };
        *elapsed += time.delta_secs();
        let t = *elapsed - 0.05;
        if t < 0. {
            continue;
        }
        let Ok((mut visible, mut position)) = models.get_mut(wall.model) else {
            continue;
        };
        if *visible == Visibility::Hidden {
            *visible = Visibility::Inherited;
            sound(&mut commands, "zmb_weap_wall", wall.sound);
        }
        position.translation = wall.end + wall.slide * (1. - t).max(0.);
        if t >= 1. {
            commands.entity(trigger).remove::<WallDisplay>();
        }
    }
}
