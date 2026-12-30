use super::*;

#[derive(Component)]
pub(super) struct Card;
#[derive(Component)]
pub(super) struct Bar;
#[derive(Component)]
pub(super) struct Label;

pub(in super::super) fn hud(parent: &mut ChildSpawnerCommands) {
    parent
        .spawn((
            Card,
            SafeAnchor::left(24.),
            rect(24., 86., 270., 60.),
            BackgroundColor(Color::srgba(0.045, 0.012, 0.047, 0.8)),
            Pickable::IGNORE,
            Visibility::Hidden,
        ))
        .with_children(|card| {
            card.spawn((
                Label,
                NativeText::new("", 20.),
                rect(14., 6., 252., 44.),
                Pickable::IGNORE,
            ));
            card.spawn((
                Bar,
                BackgroundColor(Color::srgb_u8(251, 46, 148)),
                rect(0., 55., 270., 5.),
                Pickable::IGNORE,
            ));
        });
}

#[derive(PartialEq, Eq, Default)]
pub(super) enum View {
    #[default]
    Hidden,
    Invite(u32),
    Waiting,
    Seeking,
    Duel(u32, bool, bool),
}

pub(super) fn display(
    signal: Res<Signal>,
    trial: Res<Trial>,
    effects: Res<PowerupEffects>,
    life: Query<&Vitality, With<Zombie>>,
    mut last: Local<View>,
    mut cards: Query<&mut Visibility, With<Card>>,
    mut labels: Query<&mut NativeText, With<Label>>,
    mut bars: Query<&mut Node, With<Bar>>,
) {
    let Ok(mut card) = cards.single_mut() else {
        return;
    };
    let state = match trial.phase {
        _ if !matches!(*signal, Signal::Shield(_)) => View::Hidden,
        Phase::Dormant => View::Invite(trial.wins),
        Phase::Seeking if effects.insta_kill > 0. => View::Waiting,
        Phase::Seeking => View::Seeking,
        Phase::Duel { host, blast, .. } => {
            let Ok(v) = life.get(host) else { return };
            let percent =
                (u64::from(v.current().unwrap_or(0)) * 100).div_ceil(u64::from(v.maximum())) as u32;
            View::Duel(
                percent,
                blast.is_some(),
                blast.is_some_and(|v| v.count == 3),
            )
        }
    };
    if *last == state && !card.is_added() {
        return;
    }
    *last = state;
    let text = match *last {
        View::Hidden => {
            *card = Visibility::Hidden;
            return;
        }
        View::Invite(0) => {
            format!("THE JAMMER   /   TOWER CONSOLE\nWin for +{BOOST}% weapon damage")
        }
        View::Invite(wins) => format!(
            "JAMMER x{wins}   /   +{}% DAMAGE\nRematch at the tower for {PRIZE} pts",
            trial.bonus()
        ),
        View::Waiting => "THE JAMMER   /   STANDBY\nSpawns when Insta-Kill ends".into(),
        View::Seeking => "THE JAMMER   /   INCOMING\nLooking for a host...".into(),
        View::Duel(percent, warning, triple) => {
            let advice = if triple {
                "TRIPLE STRIKE   /   Leave the rings!"
            } else if warning {
                "LIGHTNING   /   Leave the ring!"
            } else if percent <= 50 {
                "Enraged   /   Watch for triple strikes"
            } else {
                "Target the walker with pink antennas"
            };
            format!("THE JAMMER   /   {percent}%\n{advice}")
        }
    };
    *card = Visibility::Inherited;
    if let Ok(mut label) = labels.single_mut() {
        label.value = text;
    }
    if let Ok(mut bar) = bars.single_mut() {
        bar.width = px(match *last {
            View::Duel(percent, ..) => 270. * percent as f32 / 100.,
            _ => 270.,
        });
    }
}
