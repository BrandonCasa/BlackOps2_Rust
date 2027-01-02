use super::Controller;
use crate::{GameState, life::Vitality, player::Player};
use avian3d::prelude::SimpleCollider;
use bevy::prelude::*;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet, VecDeque};

#[derive(Default, Serialize)]
pub(super) struct Evidence {
    pub pauses: u32,
    pub hits: u64,
    pub kills: u64,
    pub landings: u64,
    pub interactions: u32,
    pub sequence: u64,
    pub events: VecDeque<Value>,
    #[serde(skip)]
    support: Option<u64>,
}
impl Evidence {
    fn push(&mut self, session: u64, tick: u64, kind: &str, data: Value) {
        self.sequence += 1;
        if self.events.len() == 512 {
            self.events.pop_front();
        }
        self.events.push_back(
            json!({"sequence":self.sequence,"session":session,"tick":tick,"kind":kind,"data":data}),
        );
    }
}
pub(super) fn observe(
    mut controller: ResMut<Controller>,
    mut hits: MessageReader<crate::damage::DamageApplied>,
    mut deaths: MessageReader<crate::damage::EnemyDeath>,
    mut landings: MessageReader<crate::movement::Landing>,
    mut jumps: MessageReader<crate::movement::Jump>,
    players: Query<Option<&crate::movement::platforms::PlatformSupport>, With<Player>>,
    focus: Res<crate::interactions::InteractionFocus>,
) {
    let Some(session) = controller.session else {
        hits.clear();
        deaths.clear();
        landings.clear();
        jumps.clear();
        return;
    };
    let tick = controller.tick;
    let support = controller.evidence.support;
    if let Ok(platform) = players.single() {
        controller.evidence.support = platform.and_then(|p| p.entity).map(Entity::to_bits);
    }
    for jump in jumps.read() {
        controller.evidence.push(session, tick, "jump", json!({"owner":jump.owner.to_bits(),
            "platform":support,"position":jump.position.to_array(),"velocity":jump.velocity.to_array()}));
    }
    for hit in hits.read().filter(|h| players.contains(h.impact.attacker)) {
        controller.evidence.hits += 1;
        use crate::damage::ImpactSource;
        let delivery = match &hit.impact.source {
            ImpactSource::Weapon(_) => "weapon",
            ImpactSource::Projectile(_) => "projectile",
            ImpactSource::Status(_) => "status",
            _ => "other",
        };
        controller.evidence.push(session, tick, "hit", json!({
            "attacker":hit.impact.attacker.to_bits(), "target":hit.impact.target.to_bits(),
            "source":hit.impact.source.id(), "delivery":delivery, "category":hit.impact.category,
            "before":hit.before, "lethal":hit.lethal, "region":hit.impact.region,
            "amount":hit.impact.amount, "base_amount":hit.base_amount,
            "aimed_bullet":hit.aimed_bullet, "insta_kill":hit.insta_kill,
            "point":hit.impact.point.map(|p|p.to_array()),
        }));
    }
    for death in deaths
        .read()
        .filter(|d| players.contains(d.0.impact.attacker))
    {
        controller.evidence.kills += 1;
        controller.evidence.push(session,tick,"kill",json!({"attacker":death.0.impact.attacker.to_bits(),"target":death.0.impact.target.to_bits(),"source":death.0.impact.source.id(),"point":death.0.impact.point.map(|p|p.to_array())}));
    }
    for landing in landings.read() {
        controller.evidence.landings += 1;
        controller.evidence.push(session,tick,"landing",json!({"owner":landing.owner.to_bits(),"position":landing.position.to_array(),"height":landing.height}));
    }
    if focus.accepted != controller.evidence.interactions {
        controller.evidence.interactions = focus.accepted;
        controller.evidence.push(session,tick,"interaction",json!({"target":focus.target.map(Entity::to_bits),"accepted":focus.accepted,"prompt":focus.prompt}));
    }
}

fn ragdolls(world: &mut World) -> Value {
    use avian3d::prelude::{AngularVelocity, LinearVelocity, Position, Sleeping};
    let mut limbs = world.query::<(&Position, &LinearVelocity, &AngularVelocity, Has<Sleeping>)>();
    let mut rows = Vec::new();
    let mut points = Vec::new();
    for (owner, body) in world
        .query::<(Entity, &crate::enemies::ragdoll::PhysicalRagdoll)>()
        .iter(world)
    {
        points.clear();
        let (mut speed, mut asleep) = (0., 0);
        let (mut linear, mut angular) = (0_f32, 0_f32);
        for limb in body.bodies() {
            if let Ok((position, velocity, spin, sleeping)) = limbs.get(world, limb) {
                points.push(position.0);
                speed += velocity.0.xz().length();
                linear = linear.max(velocity.0.length());
                angular = angular.max(spin.0.length());
                asleep += i32::from(sleeping);
            }
        }
        let bones = points.len();
        if bones == 0 {
            continue;
        }
        let center = points.iter().sum::<Vec3>() / bones as f32;
        let radius = points.iter().map(|p| p.distance(center)).fold(0., f32::max);
        let mut mesh_radius = None;
        let mut mesh_gap = None;
        if let Some(zombie) = world.get::<crate::enemies::Zombie>(owner)
            && let Some(profile) =
                crate::cheats::physics::profile(world.resource(), zombie, world.get(owner))
            && let Some(children) = world.get::<Children>(owner)
        {
            // A cut can leave a visible stump joint without a simulated limb.
            for (index, limb) in body.bone_bodies() {
                let (Some(bone), Ok((position, ..))) =
                    (profile.bones.get(index), limbs.get(world, limb))
                else {
                    continue;
                };
                let Some(joint) = children.iter().find_map(|e| {
                    if world.get::<Visibility>(e) == Some(&Visibility::Hidden) {
                        return None;
                    }
                    let rig = world.get::<crate::enemies::ActorRig>(e)?;
                    world.get::<GlobalTransform>(rig.joint(owner, &bone.joint)?)
                }) else {
                    continue;
                };
                if joint.affine().matrix3.determinant() == 0. {
                    continue;
                }
                let p = joint.translation();
                let gap = p.distance(position.0);
                mesh_radius = Some(f32::max(mesh_radius.unwrap_or(0.), p.distance(center)));
                mesh_gap = Some(f32::max(mesh_gap.unwrap_or(0.), gap));
            }
        }
        let vortex = world
            .get::<crate::staff_fields::VortexVictim>(owner)
            .and_then(|victim| world.get::<Transform>(victim.field));
        rows.push(
            json!({"owner":owner.to_bits(),"age":body.age(),"bones":bones,
            "vortex":vortex.is_some(),"axis":vortex.map(|t| t.translation.to_array()),
            "moving_at_death":world.get::<crate::enemies::Zombie>(owner).map(|z| z.moving_at_death),
            "asleep":asleep,"centroid":center.to_array(),"speed":speed / bones as f32,
            "max_linear":linear,"max_angular":angular,"radius":radius,
            "mesh_radius":mesh_radius,"mesh_gap":mesh_gap}),
        );
    }
    Value::Array(rows)
}

// Several input boundaries can pass within one render frame. Sample the
// weapon after the final fixed tick of each command, without acknowledging
// anything until PostUpdate physics has completed.
pub(super) fn install_weapon_trace(app: &mut App) {
    app.init_resource::<WeaponTrace>()
        .add_systems(FixedLast, sample_input.run_if(in_state(GameState::Playing)))
        .add_systems(First, sample_audio.before(super::control))
        .add_systems(Last, sample_audio);
}

#[derive(Resource, Default)]
struct WeaponTrace {
    previous: HashSet<Entity>,
    peaks: BTreeMap<String, f32>,
}

pub(super) fn reset_weapon_trace(world: &mut World) {
    if !world.contains_resource::<WeaponTrace>() {
        return;
    }
    let previous = world
        .query_filtered::<Entity, With<crate::audio::PlayingSound>>()
        .iter(world)
        .collect();
    world.insert_resource(WeaponTrace {
        previous,
        ..default()
    });
}

fn sample_audio(
    mut trace: ResMut<WeaponTrace>,
    player: Query<Entity, With<Player>>,
    voices: Query<(
        Entity,
        &crate::audio::PlayingSound,
        &crate::audio::SemanticPlayback,
    )>,
) {
    let Ok(owner) = player.single() else { return };
    for (id, sound, playback) in &voices {
        if playback.accepted
            && !trace.previous.contains(&id)
            && matches!(sound.source, crate::audio::SoundSource::Entity { entity, .. } if entity == owner)
        {
            let peak = playback.rendered_peak();
            if peak > trace.peaks.get(&sound.alias).copied().unwrap_or(0.) {
                trace.peaks.insert(sound.alias.clone(), peak);
            }
        }
    }
}

// The range probe samples already-submitted mixer controls, never PCM.
fn audio_probe(world: &mut World) -> Value {
    use crate::audio::{Channel, PlayingSound, SemanticPlayback, SoundFade, SoundSource};
    let listener = world
        .query_filtered::<&GlobalTransform, (
            With<crate::rendering::GameCamera>,
            With<bevy::audio::SpatialListener>,
        )>()
        .single(world)
        .ok()
        .map(GlobalTransform::translation);
    let mut loops = 0;
    let mut voices = Vec::new();
    let mut query = world.query::<(
        Entity,
        &PlayingSound,
        &SemanticPlayback,
        &Transform,
        Option<&SoundFade>,
    )>();
    for (entity, sound, playback, pose, fade) in query.iter(world) {
        if playback.accepted && sound.looping {
            loops += 1;
        }
        if sound.channel != Channel::Music
            && !matches!(
                sound.alias.as_str(),
                "zmb_spawn_powerup"
                    | "zmb_spawn_powerup_loop"
                    | "zmb_double_point_loop"
                    | "zmb_points_loop_off"
            )
        {
            continue;
        }
        let owner = match sound.source {
            SoundSource::Entity { entity, .. } => Some(entity.to_bits()),
            SoundSource::World(_) => None,
        };
        #[cfg(not(feature = "renzora"))]
        let mix = playback.voice_snapshot();
        #[cfg(feature = "renzora")]
        let mix: Option<Value> = None;
        voices.push(json!({
            "id":entity.to_bits(), "alias":sound.alias, "owner":owner,
            "accepted":playback.accepted, "looping":sound.looping, "mix":mix,
            "position":pose.translation.to_array(),
            "fade":fade.map(|f| json!({"out":f.out, "remaining":f.remaining, "duration":f.duration})),
        }));
    }
    let effects = world.resource::<crate::powerups::PowerupEffects>();
    json!({
        "listener":listener.map(|p|p.to_array()), "voices":voices, "accepted_loops":loops,
        "room":world.resource::<crate::environment::weather::Weather>().ambient_room,
        "exclusive":world.resource::<crate::audio::MusicOverride>().0.map(Entity::to_bits),
        "fire_sale":effects.fire_sale, "double_points":effects.double_points
    })
}

fn sample_mobility(value: &mut Value, motion: Option<&crate::movement::Mobility>) {
    if let Some(motion) = motion {
        value["diving"] = json!(motion.dive.is_some());
        value["sliding"] = json!(motion.dive.is_some_and(|d| d.slide_remaining.is_some()));
        value["recovery"] = json!(motion.recovery);
        value["since_dive"] = json!(motion.since_dive);
    }
}

fn sample_input(
    mut controller: ResMut<Controller>,
    player: Query<(
        &crate::weapons::WeaponInventory,
        &Player,
        &Transform,
        &Vitality,
        &crate::movement::SprintState,
        &crate::environment::TerrainMotion,
        Option<&crate::movement::platforms::PlatformSupport>,
        Option<&crate::movement::Mobility>,
    )>,
    game: Option<Res<crate::assets::GameDefinition>>,
    session: Res<crate::gameplay::Session>,
) {
    let Some((request, 0)) = controller.active.as_ref() else {
        return;
    };
    let key = (request.session, request.id);
    let (Some(game), Ok((inventory, player, pose, life, sprint, terrain, support, motion))) =
        (game, player.single())
    else {
        return;
    };
    let Some(mut firing) = firing_state(&game, inventory) else {
        return;
    };
    firing["shots"] = json!(session.shots);
    let tick = controller.tick;
    if let Some(receipt) = controller.receipts.get_mut(&key) {
        let feet = pose.translation - Vec3::Y * (player.height * 0.5);
        receipt.after = json!({
            "tick": tick, "weapon": firing["weapon"], "firing": firing,
            "player": {
                "health": life.current(), "max_health": life.maximum(),
                "feet": feet.to_array(), "grounded": player.grounded,
                "crouched": player.crouched, "prone": player.prone,
                "height": player.height, "eye_height": player.eye_height, "yaw": player.yaw,
                "velocity": player.velocity.to_array(), "sprinting": sprint.sprinting,
                "goo_contact": terrain.goo_contact && player.grounded,
                "platform": support.and_then(|s| s.entity).map(Entity::to_bits),
                "muddy": terrain.muddy, "slick": terrain.slick,
                "terrain_scale": terrain.scale,
                "sprint_remaining": sprint.remaining,
            }
        });
        sample_mobility(&mut receipt.after["player"], motion);
    }
}

fn shot_aliases<'a>(game: &'a crate::assets::GameDefinition, id: &str) -> Vec<&'a str> {
    match id {
        "weapon.jetgun_zm" | "weapon.jetgun_upgraded_zm" => {
            vec!["wpn_jetgun_fire_plr_start", "wpn_jetgun_fire_plr_loop"]
        }
        "weapon.slowgun_zm" | "weapon.slowgun_upgraded_zm" => vec![
            "wpn_paralyzer_fire_start_plr",
            "wpn_paralyzer_fire_loop_plr",
        ],
        _ => ["shot", "last_shot", "start_fire"]
            .into_iter()
            .filter_map(|name| game.audio.bindings.get(&format!("{id}.{name}")))
            .map(String::as_str)
            .collect(),
    }
}

fn firing_state(
    game: &crate::assets::GameDefinition,
    inventory: &crate::weapons::WeaponInventory,
) -> Option<Value> {
    let weapon = inventory.definition(&game.content.weapons)?;
    let cycle = weapon.mechanics.rechamber;
    let scale = inventory.firing.interval_scale;
    let rechamber = cycle.map_or(0., |cycle| cycle.seconds * scale);
    let mut interval = weapon.fire_interval * scale;
    if cycle.is_some_and(|cycle| cycle.shots == 1) {
        interval += rechamber;
    }
    Some(json!({
        "weapon": weapon.id.0,
        "ads_enabled": weapon.mechanics.ads_enabled && weapon.dual_weapon.is_none(),
        "interval": interval,
        "rechamber_seconds": rechamber,
        "rechambering": inventory.signal == crate::weapons::WeaponSignal::Rechamber,
        "automatic": matches!(weapon.mechanics.fire, crate::origins::content::FirePattern::Automatic),
        "aim_seconds": weapon.mechanics.ads_seconds[0],
        "ads": inventory.ads,
        "ads_fov": inventory.effective_ads_fov(weapon),
        "attachment": inventory.attachment(),
        "left_magazine": inventory.active()?.left_magazine,
        "action": format!("{:?}", inventory.action),
        "ready": inventory.fire_ready(),
        "magazine": inventory.active()?.magazine,
        "reserve": inventory.reserve(weapon),
        "charge": inventory.charge_level,
    }))
}

pub(super) fn snapshot(world: &mut World) -> Value {
    let (player, firing) = world.query::<(
        Entity, &Player, &Transform, &Vitality, &crate::weapons::WeaponInventory,
        Option<&crate::environment::digging::Digger>,
        Option<&crate::movement::platforms::PlatformSupport>,
    )>().single(world).ok().map(|(entity, p, t, h, inventory, digger, support)| {
        let firing = world.get_resource().and_then(|game| firing_state(game, inventory));
        let feet = t.translation - Vec3::Y * p.height * 0.5;
        let owned: Vec<_> = inventory.owned().map(|(slot, weapon)| {
            json!({"slot": slot, "id": weapon.definition.0, "magazine": weapon.magazine})
        }).collect();
        let mut player = json!({
            "entity": entity.to_bits(), "position": t.translation.to_array(),
            "feet": feet.to_array(), "eye": (feet + Vec3::Y * p.eye_height).to_array(),
            "height": p.height, "crouched": p.crouched, "prone": p.prone,
            "yaw": p.yaw, "pitch": p.pitch, "grounded": p.grounded, "velocity": p.velocity.to_array(),
            "goo_contact": p.grounded && world.get::<crate::environment::TerrainMotion>(entity).is_some_and(|t| t.goo_contact),
            "health": h.current(), "max_health": h.maximum(), "life": format!("{:?}", h.state()),
            "platform": support.and_then(|s| s.entity).map(Entity::to_bits),
            "shovel": digger.is_some_and(|d| d.shovel), "inventory": owned,
            "perks":world.get::<crate::perks::PerkInventory>(entity).map(|v| &v.owned),
            "weapon": inventory.active().map(|w| &w.definition.0),
        });
        sample_mobility(&mut player, world.get::<crate::movement::Mobility>(entity));
        if let Some(sprint) = world.get::<crate::movement::SprintState>(entity) {
            player["sprinting"] = json!(sprint.sprinting);
            player["sprint_remaining"] = json!(sprint.remaining);
        }
        (Some(player), firing)
    }).unwrap_or_default();
    let enemies:Vec<_>=world.query::<(Entity,&crate::enemies::Zombie,&Transform,&Vitality,Option<&crate::rounds::SpawnZone>,Option<&crate::generators::GeneratorDefender>,Option<&crate::hit_regions::Hitboxes>,Option<&InheritedVisibility>,Has<crate::hit_regions::SkeletalReady>)>().iter(world).map(|(e,z,t,h,zone,defender,boxes,visibility,ready)| {
        let head_offset=boxes.and_then(|boxes|boxes.volumes.iter().find(|v|v.region.head())).map(|v|v.center);
        let head=head_offset.map(|p|t.transform_point(p).to_array());
        let aim=t.transform_point(boxes.and_then(aim_point).unwrap_or(Vec3::ZERO));
        json!({"entity":e.to_bits(),"position":t.translation.to_array(),"aim":aim.to_array(),"head":head,"head_offset":head_offset.map(|p|p.to_array()),"definition":z.definition.0,"generator":defender.map(|d|&d.generator.0),"health":h.current(),"life":format!("{:?}",h.state()),"visible":visibility.is_some_and(|v|v.get()),"emerged":z.completed_emerging(),"action":format!("{:?}",z.action),"velocity":z.velocity.to_array(),"route":z.route_state(),"zone":zone.map(|z|z.0.0.clone()),"skeletal_ready":ready && head.is_some() && boxes.and_then(aim_point).is_some()})
    }).collect();
    let mut targets:Vec<_>=world.query::<(Entity,&crate::environment::digging::DigTarget,&Transform)>().iter(world).map(|(e,target,t)|json!({"entity":e.to_bits(),"target":target,"position":t.translation.to_array()})).collect();
    targets.extend(world.query::<(Entity, &crate::generators::rewards::Reward, &Transform)>().iter(world)
        .filter_map(|(e, reward, _)| reward.part().map(|(id, position)| json!({"entity":e.to_bits(),"target":{"kind":"capture_reward","value":id},"position":position.to_array()}))));
    targets.extend(
        world
            .query::<(Entity, &crate::crafting::CraftTarget, &Transform)>()
            .iter(world)
            .map(|(e, target, t)| {
                let target = match target {
                    crate::crafting::CraftTarget::Part(id) => {
                        json!({"kind":"craft_part","value":id})
                    }
                    crate::crafting::CraftTarget::Bench(index, recipe) => {
                        json!({"kind":"bench","index":index,"recipe":recipe})
                    }
                };
                json!({"entity":e.to_bits(),"target":target,"position":t.translation.to_array()})
            }),
    );
    let tray = crate::stations::pack_tray(
        world
            .get_resource::<crate::maps::MapId>()
            .copied()
            .unwrap_or_default(),
    );
    targets.extend(
        world
            .query::<(Entity, &crate::stations::Station, &Transform, &crate::animation::SceneClips)>()
            .iter(world)
            .filter(|(_, station, _, clips)| matches!(station, crate::stations::Station::PackAPunch) && clips.ready)
            .map(|(e, _, t, _)| json!({"entity":e.to_bits(),"target":{"kind":"pack_a_punch"},"position":t.transform_point(tray).to_array()})),
    );
    targets.extend(world.query::<(Entity,&crate::interactions::Usable,&Transform)>().iter(world).filter_map(|(e,u,t)| {
        let target = match &u.source.action {
            crate::origins::content::InteractionAction::Generator { generator } => json!({"kind":"generator","value":generator.0}),
            crate::origins::content::InteractionAction::Weapon { weapon, .. } => json!({"kind":"wall_weapon","value":weapon.0}),
            _ => return None,
        };
        Some(json!({"entity":e.to_bits(),"target":target,"position":t.translation.to_array()}))
    }));
    targets.extend(
        world
            .query::<(Entity, &crate::portals::Target, &Transform)>()
            .iter(world)
            .map(|(e, t, pose)| {
                let target = match t {
                    crate::portals::Target::Gramophone(i) => json!({"kind":"gramophone","value":i}),
                    crate::portals::Target::Entrance => json!({"kind":"portal_entrance"}),
                    crate::portals::Target::Return(i) => json!({"kind":"portal_return","value":i}),
                };
                json!({"entity":e.to_bits(),"target":target,"position":pose.translation.to_array()})
            }),
    );
    targets.extend(world.query::<(Entity, &crate::main_quest::Target, &Transform)>().iter(world).map(|(entity, target, pose)| {
        let (kind, index) = match target {
            crate::main_quest::Target::Staff { index, .. } => ("quest_pedestal", index),
            crate::main_quest::Target::Button(robot) => ("strike_button", robot),
        };
        json!({"entity":entity.to_bits(),"target":{"kind":kind,"value":index},"position":pose.translation.to_array()})
    }));
    targets.extend(world.query_filtered::<(Entity, &Transform), With<crate::rituals::ChallengeBox>>().iter(world)
        .map(|(e,t)| json!({"entity":e.to_bits(),"target":{"kind":"challenge_box"},"position":t.translation.to_array()})));
    targets.extend(world.query_filtered::<(Entity, &Transform), With<crate::quest_recovery::DronePickup>>().iter(world)
        .map(|(e,t)| json!({"entity":e.to_bits(),"target":{"kind":"drone_pickup"},"position":t.translation.to_array()})));
    targets.extend(world.query::<(Entity, &crate::staff_upgrades::Target, &Transform)>().iter(world)
        .map(|(e, target, pose)| {
            use crate::staff_upgrades::Target;
            let (kind, index) = match target {
                Target::Lever(i) => ("lever", i),
                Target::Charger(i) => ("charger", i),
            };
            json!({"entity":e.to_bits(),"target":{"kind":kind,"value":index},"position":target.use_point(pose).to_array()})
        }));
    targets.extend(world.query::<(Entity, &crate::staff_puzzles::Relay, &Transform)>().iter(world)
        .map(|(e, relay, pose)| json!({"entity":e.to_bits(),"target":{"kind":"relay","value":relay.0},"position":pose.translation.to_array()})));
    let trigger_names: std::collections::BTreeMap<_, _> = world
        .get_resource::<crate::assets::GameDefinition>()
        .map(|game| {
            game.environment
                .triggers
                .iter()
                .filter_map(|t| {
                    let name = t.source.get("targetname")?;
                    matches!(
                        name.as_str(),
                        "trig_use_tank"
                            | "trig_tank_station_call"
                            | "fire_sacrifice_volume"
                            | "trigger_oneinchpunch_church_birdbath"
                            | "trigger_oneinchpunch_bunker_table"
                            | "oneinchpunch_church_volume"
                            | "oneinchpunch_bunker_volume"
                            | "fire_link_damage"
                            | "pf2277_auto2"
                            | "pf2277_auto3"
                            | "pf2277_auto5"
                            | "pf2277_auto7"
                    )
                    .then(|| (t.id.clone(), name.clone()))
                })
                .collect()
        })
        .unwrap_or_default();
    targets.extend(world.query::<(Entity,&crate::environment::triggers::MapTrigger,&Transform,&avian3d::prelude::Collider)>().iter(world).filter_map(|(e,t,pose,shape)| {
        let name=trigger_names.get(&t.0)?;
        let bounds=shape.aabb(pose.translation,pose.rotation,0.);
        Some(json!({"entity":e.to_bits(),"target":{"kind":name,"value":t.0},"position":((bounds.min+bounds.max)*0.5).to_array()}))
    }));
    let c = world.resource::<Controller>();
    let session = world.resource::<crate::gameplay::Session>();
    let focus = world.resource::<crate::interactions::InteractionFocus>();
    let mut result = json!({"session":world.resource::<crate::session::SessionId>().0,"seed":c.seed,"game_state":format!("{:?}",world.resource::<State<GameState>>().get()),"ready":matches!(world.resource::<State<GameState>>().get(),GameState::Playing|GameState::Paused)&&player.is_some(),"control":{"owned":c.owns_input(),"paused":c.paused,"aborted":c.aborted,"failure":c.failure,"tick":c.tick,"simulation_seconds":c.simulation_seconds,"label":c.label,"queued":c.queue.len(),"active":c.active.as_ref().map(|(r,n)|json!({"id":r.id,"remaining":n})),"god":c.god},"player":player,"round":{"number":session.round,"pending":session.pending,"points":session.points},"interaction":{"target":focus.target.map(Entity::to_bits),"accepted":focus.accepted,"prompt":focus.prompt,"rejection":focus.rejection.map(|r|format!("{r:?}"))},"enemies":enemies,"targets":targets,"evidence":c.evidence});
    result["process_id"] = json!(std::process::id());
    result["receipt_batches"] = json!(true);
    if c.inspect_frame {
        result["control"]["capture_frames"] = json!(super::capture::FRAMES);
    }
    if let Some(mut firing) = firing {
        firing["shots"] = json!(session.shots);
        if let Some(trace) = world.get_resource::<WeaponTrace>()
            && let Some(game) = world.get_resource::<crate::assets::GameDefinition>()
            && let Some(weapon) = firing["weapon"]
                .as_str()
                .and_then(|id| game.content.weapon_named(id))
        {
            let mut aliases = shot_aliases(game, &weapon.id.0);
            let left = weapon
                .dual_weapon
                .as_ref()
                .map(|id| shot_aliases(game, &id.0))
                .unwrap_or_default();
            aliases.extend(&left);
            aliases.sort_unstable();
            aliases.dedup();
            firing["shot_aliases"] = json!(aliases);
            firing["left_shot_aliases"] = json!(left);
            firing["peaks"] = json!(trace.peaks);
        }
        firing["voices"] =
            json!(world
            .query::<(&crate::audio::PlayingSound, &crate::audio::SemanticPlayback)>()
            .iter(world)
            .filter(|(sound, playback)| playback.accepted && sound.alias.starts_with("wpn_"))
            .map(|(sound, playback)| (&sound.alias, playback.rendered_peak()))
            .collect::<Vec<_>>());
        result["firing"] = firing;
    }
    if let Ok((camera, projection)) = world
        .query_filtered::<(&Transform, Option<&Projection>), With<crate::rendering::GameCamera>>()
        .single(world)
    {
        result["camera"] = json!({"position":camera.translation.to_array(),
            "forward":camera.forward().to_array(), "up":camera.up().to_array()});
        if let Some(Projection::Perspective(lens)) = projection {
            result["camera"]["vertical_fov_degrees"] = json!(lens.fov.to_degrees());
        }
    }
    result["ragdolls"] = ragdolls(world);
    result["loaded_blades"] = crate::presentation::ballistic_knife::inspect(world);
    if super::range::audio_enabled(world) {
        result["audio_probe"] = audio_probe(world);
    }
    if world.resource::<super::Controller>().inspecting_frame() {
        result["muzzle"] = crate::native_fx::shooting::inspect(world);
    }
    if result["firing"]["weapon"]
        .as_str()
        .is_some_and(|id| id.starts_with("weapon.staff_"))
    {
        result["staff_effects"] = crate::native_fx::combat::inspect(world);
    }

    if let Some(spawning) = world.get_resource::<crate::rounds::RoundEvidence>() {
        result["spawning"] = json!({"attempts":spawning.attempts,"failed":spawning.failed_admissions,
            "last_rejection":spawning.last_rejection,"cap_waits":spawning.cap_waits,
            "retired":spawning.retired,"requeued":spawning.requeued,
            "admitted":spawning.admitted.iter().rev().collect::<Vec<_>>()});
    }
    if let Some(access) = world.get_resource::<crate::access::ZoneAccess>() {
        result["access"] =
            json!({"flags":access.flags,"active":access.active,"occupied":access.occupied});
    }
    result["buildables"] = world
        .query_filtered::<&crate::crafting::BuildableInventory, With<Player>>()
        .single(world)
        .ok()
        .map_or(
            Value::Null,
            |b| json!({"owned":b.owned,"equipped":b.equipped}),
        );
    if let Some(crafting) = world.get_resource::<crate::crafting::Crafting>() {
        let consumed: Vec<_> = world
            .get_resource::<crate::environment::parts::Parts>()
            .into_iter()
            .flat_map(|parts| &parts.pieces)
            .filter_map(|(id, state)| {
                matches!(state, crate::environment::parts::PartState::Consumed).then_some(id)
            })
            .collect();
        result["crafting"] = json!({"crafted":crafting.crafted,"consumed":consumed,
            "records":crafting.records,"gramophone":crafting.gramophone});
    }
    if let (Some(p), Some(u)) = (
        world.get_resource::<crate::staff_puzzles::StaffPuzzles>(),
        world.get_resource::<crate::staff_upgrades::StaffUpgrades>(),
    ) {
        result["staffs"] = json!({
            "first":p.first, "second":p.second, "chords":p.chords, "relays":p.relays,
            "wind":p.wind_rings, "smoke":p.smoke, "ice_value":p.ice_value, "remaining":p.ice_remaining,
            "frozen":p.frozen_stones, "broken":p.broken_stones, "sacrifices":p.sacrifices,
            "torches":p.fire_torches, "lit":p.lit_torches, "rings":u.rings,
            "shot":u.orb_shot, "unlocked":u.unlocked, "inserted":u.inserted,
            "charged":u.charged, "souls":u.souls,
            "keys":crate::staff_puzzles::source::KEYS, "church":crate::staff_puzzles::source::TORCHES
        });
        result["staffs"]["tiles"] = json!(
            world
                .query::<(&crate::staff_puzzles::IceTile, &Transform)>()
                .iter(world)
                .map(|(tile, t)| (tile.0, t.translation.to_array()))
                .collect::<Vec<_>>()
        );
        result["staffs"]["stones"] = json!(
            world
                .query::<(&crate::staff_puzzles::IceStone, &Transform)>()
                .iter(world)
                .map(|(stone, t)| {
                    let center = t.transform_point(crate::staff_puzzles::IceStone::CENTER);
                    (stone.index, center.to_array())
                })
                .collect::<Vec<_>>()
        );
        result["staffs"]["incense"] = json!(
            world
                .query::<(&crate::staff_puzzles::Smoke, &Transform)>()
                .iter(world)
                .map(|(smoke, t)| (smoke.index, t.translation.to_array()))
                .collect::<Vec<_>>()
        );
        result["staffs"]["orbs"] = json!(world.query_filtered::<(&crate::staff_upgrades::Orb, &Transform), With<crate::environment::support::ShootableEnvironment>>().iter(world)
            .map(|(orb,t)| (orb.0,t.translation.to_array())).collect::<Vec<_>>());
    }
    if let Some(portals) = world.get_resource::<crate::portals::Portals>() {
        result["portals"] = json!({"gramophone":portals.gramophone,"entrances":portals.entrances.map(|p|format!("{p:?}")),
            "returns":portals.returns,"excavation_open":portals.excavation_open,"trips":portals.trips,
            "visited":portals.visited,"return_unlocked":portals.return_unlocked,"crystals_ready":portals.crystals_ready});
        if portals.gramophone.is_some() {
            result["portals"]["record"] = json!(
                world
                    .query::<(&crate::audio::PlayingSound, &crate::audio::SemanticPlayback)>()
                    .iter(world)
                    .find(|(sound, playback)| {
                        playback.accepted && sound.looping && sound.alias.contains("gramophone_")
                    })
                    .map(|(sound, _)| sound.alias.as_str())
            );
        }
    }
    if let Some(weather) = world.get_resource::<crate::environment::weather::Weather>() {
        result["weather"] = json!({"kind":weather.kind,"presented":weather.presented,"intensity":weather.intensity,
            "selection":weather.selection});
    }
    if let Some(navigation) = world.get_resource::<crate::navigation::Navigation>() {
        result["spawn_candidates"] = json!(navigation.spawn_candidates().map(|(i,s)|
            json!({"candidate":i,"position":s.position.to_array(),"zone":s.zone.0,"source":s.source})).collect::<Vec<_>>());
    }
    if let Some(robots) = world.get_resource::<crate::robots::Robots>() {
        result["robots"] = json!({"selection":robots.selection,"entries":robots.entries,"evacuations":robots.evacuations,
            "passes":robots.passes.map(|p|p.map(|p|json!({"delay":p.delay,"step":p.step,"clock":p.clock,
                "eligible":p.eligible,"hatch":format!("{:?}",p.hatch)}))),
            "occupancy":robots.occupancy.map(|o|json!({"robot":o.robot,"remaining":o.remaining,"exit":o.exit.to_array()}))});
    }
    result["robot_feet"] = json!(world.query::<(Entity,&crate::robots::Foot,&GlobalTransform)>().iter(world)
        .map(|(e,f,t)|json!({"entity":e.to_bits(),"robot":f.robot,"side":f.side,"position":t.translation().to_array(),
            "openable":world.get_resource::<crate::robots::Robots>().is_some_and(|r|r.passes[f.robot].is_some_and(|p|p.openable(f.side)))
        })).collect::<Vec<_>>());
    let blood = world
        .get_resource::<crate::powerups::PowerupEffects>()
        .is_some_and(|p| p.zombie_blood > 0.);
    result["planes"] = json!(world.query::<(Entity, &crate::quest_recovery::Plane, &Transform)>().iter(world)
        .filter(|(_,p,_)| !p.quest || blood)
        .map(|(e,p,t)|json!({"entity":e.to_bits(),"quest":p.quest,"position":t.translation.to_array()})).collect::<Vec<_>>());
    if let Some(game) = world.get_resource::<crate::assets::GameDefinition>() {
        if let Some(digging) = &game.environment.digging {
            for target in result["targets"].as_array_mut().unwrap() {
                if target["target"]["kind"] == "mound"
                    && let Some(site) = target["target"]["value"]
                        .as_u64()
                        .and_then(|i| digging.mounds.get(i as usize))
                {
                    target["zone"] = json!(site.zone);
                }
            }
        }
        let tuning = &game.tuning;
        result["movement"] = json!({"walk_speed":tuning.walk_speed,"sprint_speed":tuning.sprint_speed,
            "gravity":tuning.gravity,"jump_speed":tuning.jump_speed,"radius":tuning.radius,
            "height":tuning.standing_height,"friction":tuning.physics.friction,
            "stop_speed":tuning.physics.stop_speed,"acceleration":tuning.physics.ground_acceleration,
            "step_down":tuning.physics.step_down,"step_height":tuning.step_height,
            "sprint_toggle":world.resource::<crate::input::ControlSettings>().sprint_mode == crate::input::PressMode::Toggle});
    }
    result["speed"] = json!(world.resource::<Time<Virtual>>().relative_speed_f64());
    if let Some(movie) = world.get_resource::<super::cinematic::Playback>() {
        result["cinematic"] = serde_json::to_value(&movie.report).unwrap();
    }
    if let Some(physics) = world.get_resource::<Time<avian3d::prelude::Physics>>() {
        result["physics_seconds"] = json!(physics.elapsed_secs_f64());
    }
    if let Some(quest) = world.get_resource::<crate::quests::MainQuest>() {
        result["quest"] = json!({"stage":quest.stage,"upgraded":quest.upgraded,"placed":quest.placed,"authorized":quest.strike_authorized()});
    }
    if let Some(rituals) = world.get_resource::<crate::rituals::Rituals>() {
        result["chests"] = json!({"souls":rituals.souls,"complete":rituals.complete});
    }
    if let Ok((tablet, fists)) = world
        .query_filtered::<(&crate::tablets::Tablet, &crate::rituals::IronFists), With<Player>>()
        .single(world)
    {
        result["tablet"] = json!({"stage":tablet.stage,"souls":tablet.souls});
        result["fists"] =
            json!({"unlocked":fists.unlocked,"souls":fists.souls,"upgraded":fists.upgraded});
    }
    result["fist_reward"] = json!(
        world
            .query_filtered::<&Transform, With<crate::finale::FistReward>>()
            .single(world)
            .ok()
            .map(|t| t.translation.to_array())
    );
    if let Some(progress) = world.get_resource::<crate::main_quest::QuestProgress>() {
        result["encounter"] = json!({"seal":progress.seal_open,"drone":progress.drone_consumed,"killed":progress.encounter_killed});
    }
    result["blood"] = json!(blood);
    if blood {
        result["pilot"] = json!(
            world
                .query_filtered::<Entity, (
                    With<crate::quest_recovery::Pilot>,
                    Without<crate::quest_recovery::PilotLanding>
                )>()
                .single(world)
                .ok()
                .map(Entity::to_bits)
        );
    }
    let mut pickups = world.query::<(&crate::powerups::Pickup, &Transform)>();
    if let Some(game) = world.get_resource::<crate::assets::GameDefinition>() {
        result["blood_pickups"] = json!(
            pickups
                .iter(world)
                .filter(|(p, _)| game.content.powerups[p.definition].id.0 == "powerup.zombie_blood")
                .map(|(_, t)| t.translation.to_array())
                .collect::<Vec<_>>()
        );
    }
    if let Some(finale) = world.get_resource::<crate::finale::Finale>() {
        result["finale"] = json!({"souls":finale.souls,"active":finale.portal_active,"open":finale.portal_open,"drone":finale.drone_entered,"success":finale.successful});
    }
    if let Some(parts) = world.get_resource::<crate::environment::parts::Parts>() {
        result["parts"] = serde_json::to_value(parts).unwrap();
    }
    if let Some(generators) = world.get_resource::<crate::generators::Generators>() {
        result["generators"] = json!({"activations":generators.activations,"completions":generators.completions,"defenders_admitted":generators.defenders_admitted,"sites":generators.sites.iter().map(|(id,s)|(&id.0,json!({"state":format!("{:?}",s.state),"progress":s.progress}))).collect::<std::collections::BTreeMap<_,_>>()});
    }
    if let Some(tank) = world.get_resource::<crate::tank::Tank>() {
        let pose = tank.entity.and_then(|e| world.get::<Transform>(e));
        let model_scale = tank
            .entity
            .and_then(|e| world.get::<Children>(e))
            .and_then(|children| {
                children.iter().find_map(|child| {
                    world.get::<WorldAssetRoot>(child)?;
                    let imported_root = *world.get::<Children>(child)?.first()?;
                    world
                        .get::<GlobalTransform>(imported_root)
                        .map(|pose| pose.to_scale_rotation_translation().0.to_array())
                })
            });
        result["tank"] = json!({"entity":tank.entity.map(Entity::to_bits),"phase":format!("{:?}",tank.phase),"station":tank.station,"trips":tank.trips,"timer":tank.timer,"position":pose.map(|p|p.translation.to_array()),"rotation":pose.map(|p|p.rotation.to_array()),"model_scale":model_scale});
    }
    crate::maps::inspect(world, &mut result);
    super::devices::inspect(world, &mut result);
    result["renderer"] = crate::rendering::hybrid::inspect();
    result
}

pub(super) fn aim_point(boxes: &crate::hit_regions::Hitboxes) -> Option<Vec3> {
    use crate::weapons::HitRegion;
    [HitRegion::UpperTorso, HitRegion::MidTorso, HitRegion::Torso]
        .into_iter()
        .find_map(|region| {
            boxes
                .volumes
                .iter()
                .find(|v| v.region == region)
                .map(|v| v.center)
        })
}
#[derive(Component)]
pub(super) struct Overlay;
pub(super) fn overlay(
    mut commands: Commands,
    controller: Res<Controller>,
    map: Res<crate::maps::MapId>,
    cameras: Query<Entity, With<crate::rendering::display::GameUiCamera>>,
    mut text: Query<&mut Text, With<Overlay>>,
    mut previous: Local<String>,
) {
    let label = format!(
        "{} PLAYTHROUGH  |  session {}\n{}{}",
        map.title().to_uppercase(),
        controller.session.unwrap_or_default(),
        controller.label,
        if controller.paused {
            "\nPAUSED  |  BRP resume / step / abort"
        } else {
            "\nESC pause  |  F12 abort"
        }
    );
    if *previous == label && !text.is_empty() {
        return;
    }
    if let Ok(mut text) = text.single_mut() {
        text.0 = label.clone();
    } else if let Ok(camera) = cameras.single() {
        // Station 09 uses both upper corners for its live objective panels.
        let (left, width, max_width) = if *map == crate::maps::MapId::DeadAir {
            (percent(28.), px(422.), percent(44.))
        } else {
            (px(12.), Val::Auto, Val::Auto)
        };
        commands.spawn((
            Overlay,
            Text::new(label.clone()),
            TextFont {
                font_size: 18.0.into(),
                ..default()
            },
            TextColor(Color::WHITE),
            UiTargetCamera(camera),
            GlobalZIndex(120),
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                top: px(12.),
                left,
                width,
                max_width,
                padding: UiRect::all(px(8.)),
                ..default()
            },
            BackgroundColor(Color::srgba(0., 0., 0., 0.8)),
        ));
    }
    *previous = label;
}
