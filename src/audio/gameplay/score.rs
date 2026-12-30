//! Scripted encounters and one-shot location events. The native mixer owns
//! ducking and the voice clock, including a paused or late-starting decoder.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fight {
    Ghost,
    Mech,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cue {
    GhostStart,
    GhostLoop,
    GhostOver,
    Mech,
}

impl Cue {
    fn alias(self) -> &'static str {
        match self {
            Self::GhostStart => "mus_ghost_round_start",
            Self::GhostLoop => "mus_ghost_round_loop",
            Self::GhostOver => "mus_ghost_round_over",
            Self::Mech => "mus_mechz_fight_loop",
        }
    }
}

#[derive(Default, Resource)]
pub(super) struct MapScore {
    fight: Option<Fight>,
    active: Option<(Cue, Entity)>,
    power: bool,
    escaped: bool,
    queue: VecDeque<&'static str>,
    stinger: Option<Entity>,
    sale: f32,
}

impl MapScore {
    pub(super) fn sale_active(&self) -> bool {
        self.sale > 0.
    }

    fn advance_sale(&mut self, dt: f32, applied: f32, collected: f32) {
        // Buried can also grant a permanent discount without a pickup.
        // Only an actual collection owns music, for its declared lifetime.
        self.sale = ((self.sale - dt).max(0.) + collected).min(applied);
    }

    pub(super) fn ghost_round(&self) -> bool {
        self.active.is_some_and(|(cue, _)| cue != Cue::Mech)
    }

    fn next(&self, fight: Option<Fight>, alive: bool) -> Option<Cue> {
        match (fight, self.active.map(|(cue, _)| cue)) {
            (Some(Fight::Mech), Some(Cue::Mech)) if alive => Some(Cue::Mech),
            (Some(Fight::Ghost), Some(Cue::GhostStart)) if !alive => Some(Cue::GhostLoop),
            (Some(Fight::Ghost), Some(cue @ (Cue::GhostStart | Cue::GhostLoop))) if alive => {
                Some(cue)
            }
            (None, Some(Cue::GhostStart | Cue::GhostLoop)) => Some(Cue::GhostOver),
            (None, Some(Cue::GhostOver)) if alive => Some(Cue::GhostOver),
            // A lost loop must not turn into a new request every fixed tick.
            (Some(event), _) if self.fight != fight => Some(match event {
                Fight::Ghost => Cue::GhostStart,
                Fight::Mech => Cue::Mech,
            }),
            _ => None,
        }
    }

    fn transition(
        &mut self,
        commands: &mut Commands,
        music: &mut MusicOverride,
        audio: &AudioDefinition,
        fight: Option<Fight>,
        exists: impl Fn(Entity) -> bool,
    ) {
        let alive = self.active.is_some_and(|(_, id)| exists(id));
        let reserved = music
            .0
            .is_some_and(|id| self.active != Some((Cue::Mech, id)));
        // The quest can reach this point during a secret song. Wait for its
        // owner to release the override and recheck that the fight still exists.
        let next = if reserved {
            None
        } else {
            self.next(fight, alive)
        };
        self.fight = if reserved { None } else { fight };
        if next == self.active.map(|(cue, _)| cue) {
            return;
        }
        if let Some((_, entity)) = self.active.take() {
            if music.0 == Some(entity) {
                music.0 = None;
            }
            if alive {
                commands.entity(entity).try_despawn();
            }
        }
        let Some(cue) = next.filter(|cue| playable(audio, cue.alias())) else {
            return;
        };
        let origin = SoundSource::World(Vec3::ZERO);
        let entity = match cue {
            Cue::GhostStart | Cue::GhostOver => emit(commands, cue.alias(), origin),
            Cue::GhostLoop | Cue::Mech => emit_loop(commands, cue.alias(), origin),
        };
        if cue == Cue::Mech {
            music.0 = Some(entity);
            const SNAPSHOT: &str = "mus_zmb_egg_snapshot_loop";
            if playable(audio, SNAPSHOT) {
                let snapshot = emit_loop(commands, SNAPSHOT, origin);
                commands.entity(snapshot).insert(ChildOf(entity));
            }
        }
        self.active = Some((cue, entity));
    }

    fn observe_buried(&mut self, power: bool, escaped: bool) {
        for (rose, alias) in [
            (power && !self.power, "mus_event_poweron"),
            (escaped && !self.escaped, "mus_event_sloth_breakout"),
        ] {
            if rose && !self.queue.contains(&alias) {
                self.queue.push_back(alias);
            }
        }
        self.power = power;
        self.escaped = escaped;
    }
}

fn mech_fight(
    quest: &crate::quests::MainQuest,
    progress: Option<&crate::main_quest::QuestProgress>,
) -> bool {
    quest.enabled
        && quest.stage == crate::quests::QuestStage::PanzerEncounter
        && progress.is_some_and(|p| p.drone_consumed && p.encounter_killed < 8)
}

pub(super) fn update(
    mut commands: Commands,
    game: Res<GameDefinition>,
    mut score: ResMut<MapScore>,
    mut music: ResMut<MusicOverride>,
    quest: Res<crate::quests::MainQuest>,
    progress: Option<Res<crate::main_quest::QuestProgress>>,
    mansion: Option<Res<crate::maps::BuriedVision>>,
    power: Option<Res<crate::maps::Power>>,
    access: Res<crate::access::ZoneAccess>,
    exists: Query<()>,
    playing: Query<(Entity, &PlayingSound, &SemanticPlayback)>,
    time: Res<Time<Fixed>>,
    effects: Res<crate::powerups::PowerupEffects>,
    mut pickups: MessageReader<crate::powerups::PowerupCollected>,
) {
    let collected = pickups
        .read()
        .filter(|item| item.0.0 == "powerup.fire_sale")
        .filter_map(|item| game.content.powerups.iter().find(|p| p.id == item.0))
        .map(|p| p.duration)
        .sum();
    score.advance_sale(time.delta_secs(), effects.fire_sale, collected);
    let fight = match game.map {
        MapId::Origins if mech_fight(&quest, progress.as_deref()) => Some(Fight::Mech),
        MapId::Buried => {
            score.observe_buried(
                power.is_some_and(|p| p.on),
                access.flags.contains("jail_door1"),
            );
            mansion
                .is_some_and(|m| m.ghost_round)
                .then_some(Fight::Ghost)
        }
        _ => None,
    };
    score.transition(&mut commands, &mut music, &game.audio, fight, |id| {
        exists.contains(id)
    });
    let round =
        |v: &PlayingSound| v.channel == Channel::Music && v.alias.starts_with("mus_zombie_");
    if score.ghost_round()
        && let Some((_, owner)) = score.active
        && playing.get(owner).is_ok_and(|(_, _, voice)| voice.accepted)
    {
        for (entity, sound, _) in &playing {
            if round(sound) {
                commands.entity(entity).try_insert(RetiringSound);
            }
        }
    }
    // Buried's event group yields to round music. Keep queued one-shots
    // separate from the override that gates player-activated secret songs.
    if !score.queue.is_empty()
        && score.active.is_none()
        && music.0.is_none()
        && score.stinger.is_none_or(|id| !exists.contains(id))
        && !playing.iter().any(|(_, sound, _)| round(sound))
        && let Some(alias) = score.queue.pop_front()
        && playable(&game.audio, alias)
    {
        score.stinger = Some(emit(&mut commands, alias, SoundSource::World(Vec3::ZERO)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn advance(
        world: &mut World,
        score: &mut MapScore,
        music: &mut MusicOverride,
        audio: &AudioDefinition,
        fight: Option<Fight>,
    ) -> Option<Entity> {
        let alive = score
            .active
            .is_some_and(|(_, id)| world.get_entity(id).is_ok());
        score.transition(&mut world.commands(), music, audio, fight, |_| alive);
        world.flush();
        score.active.map(|(_, id)| id)
    }

    #[test]
    fn mech_cue_is_bounded_by_drone_consumption_and_the_final_encounter_kill() {
        let mut quest = crate::quests::MainQuest::default();
        quest.enabled = true;
        let mut progress = crate::main_quest::QuestProgress::default();
        assert!(!mech_fight(&quest, Some(&progress)));
        quest.stage = crate::quests::QuestStage::PanzerEncounter;
        assert!(!mech_fight(&quest, Some(&progress)));
        progress.drone_consumed = true;
        assert!(mech_fight(&quest, Some(&progress)));
        progress.encounter_killed = 8;
        assert!(!mech_fight(&quest, Some(&progress)));
    }

    #[test]
    fn mech_music_waits_for_override_and_retires_its_duck_with_its_owner() {
        let audio = &crate::test_support::AUDIO.audio;
        let mut world = World::new();
        let mut score = MapScore::default();
        let foreign = world.spawn_empty().id();
        let mut music = MusicOverride(Some(foreign));
        let fight = Some(Fight::Mech);
        assert!(advance(&mut world, &mut score, &mut music, audio, fight).is_none());
        assert_eq!(music.0, Some(foreign));
        music.0 = None;
        let owner = advance(&mut world, &mut score, &mut music, audio, fight).unwrap();
        assert_eq!(music.0, Some(owner));
        let duck = world.get::<Children>(owner).unwrap()[0];
        let layer = world.get::<SoundRequest>(duck).unwrap();
        assert!(layer.looping);
        assert_eq!(layer.alias, "mus_zmb_egg_snapshot_loop");
        let profile = &audio.ducks[&audio.aliases[&layer.alias].native[0].duck.unwrap()];
        for group in [15, 23, 31] {
            assert_eq!(profile.attenuation[group], 0.);
        }
        assert_eq!(profile.attenuation[14], 1.);
        assert_eq!(
            advance(&mut world, &mut score, &mut music, audio, fight),
            Some(owner)
        );
        assert!(advance(&mut world, &mut score, &mut music, audio, None).is_none());
        assert!(music.0.is_none());
        assert!(world.get_entity(owner).is_err() && world.get_entity(duck).is_err());
        advance(&mut world, &mut score, &mut music, audio, fight);
        music.0 = Some(foreign);
        assert!(advance(&mut world, &mut score, &mut music, audio, fight).is_none());
        assert_eq!(music.0, Some(foreign));
    }

    #[test]
    fn ghost_opening_hands_off_once_and_a_short_round_also_plays_the_exit() {
        let mut audio = AudioDefinition::default();
        let round = &crate::test_support::AUDIO.audio.aliases["mus_zombie_round_start"];
        for cue in [Cue::GhostStart, Cue::GhostLoop, Cue::GhostOver] {
            audio.aliases.insert(cue.alias().into(), round.clone());
        }
        let mut world = World::new();
        let mut score = MapScore::default();
        let mut music = MusicOverride::default();
        for short in [false, true] {
            let active = Some(Fight::Ghost);
            let first = advance(&mut world, &mut score, &mut music, &audio, active).unwrap();
            assert_eq!(score.active, Some((Cue::GhostStart, first)));
            assert!(!world.get::<SoundRequest>(first).unwrap().looping);
            let old = if short {
                first
            } else {
                world.despawn(first);
                let body = advance(&mut world, &mut score, &mut music, &audio, active).unwrap();
                assert_eq!(score.active, Some((Cue::GhostLoop, body)));
                assert!(world.get::<SoundRequest>(body).unwrap().looping);
                assert_eq!(
                    advance(&mut world, &mut score, &mut music, &audio, active),
                    Some(body)
                );
                body
            };
            let end = advance(&mut world, &mut score, &mut music, &audio, None).unwrap();
            assert!(world.get_entity(old).is_err());
            assert_eq!(score.active, Some((Cue::GhostOver, end)));
            assert!(score.ghost_round());
            world.despawn(end);
            assert!(advance(&mut world, &mut score, &mut music, &audio, None).is_none());
            assert!(!score.ghost_round());
        }
    }

    #[test]
    fn only_collected_sales_own_music_and_stacked_lifetimes_end_on_expiry() {
        let mut score = MapScore::default();
        score.advance_sale(0.1, 1., 0.);
        assert!(!score.sale_active());
        score.advance_sale(0.1, 31., 30.);
        score.advance_sale(29.5, 1.5, 0.);
        assert!(score.sale_active());
        score.advance_sale(0., 31.5, 30.);
        score.advance_sale(30., 1.5, 0.);
        assert!(score.sale_active());
        score.advance_sale(0.5, 1., 0.);
        assert!(!score.sale_active());
        score.advance_sale(0., 30., 30.);
        score.advance_sale(0.1, 0., 0.);
        assert!(!score.sale_active());
    }

    #[test]
    fn buried_power_and_barricade_are_edges_and_not_per_tick_requests() {
        let mut score = MapScore::default();
        score.observe_buried(true, false);
        score.observe_buried(true, true);
        score.observe_buried(true, true);
        assert_eq!(score.queue.pop_front(), Some("mus_event_poweron"));
        assert_eq!(score.queue.pop_front(), Some("mus_event_sloth_breakout"));
        score.observe_buried(true, true);
        assert!(score.queue.is_empty());
    }
}
