use super::*;
use crate::{
    equipment::GrenadeInventory,
    gameplay::Session,
    movement::{Mobility, SprintState},
    player::{Player, TickActions},
    presentation::{PresentationAnimation, PresentationPlugin},
    weapons::WeaponInventory,
};

pub(super) fn install(app: &mut App) {
    app.init_resource::<Session>()
        .init_resource::<TickActions>()
        .add_plugins((
            crate::animation::GameAnimationPlugin,
            rendering::native_weapon_view::NativeWeaponViewPlugin,
            rendering::native_rangefinder_ui::NativeRangefinderUiPlugin,
            rendering::native_sonar::NativeSonarPlugin,
            rendering::animated_models::AnimatedModelPlugin,
            PresentationPlugin,
        ))
        .add_systems(Update, (sync_owner, camera).before(PresentationAnimation));
}

// The view model and arm rigs need the same owner components as solo. This
// entity has no collider or network ID and never participates in survival.
#[derive(Component)]
struct ViewOwner;

fn sync_owner(
    mut commands: Commands,
    game: Res<GameDefinition>,
    client: Option<Res<Client>>,
    mut session: ResMut<Session>,
    mut actions: ResMut<TickActions>,
    players: Query<
        (
            &Survivor,
            &Input,
            &Transform,
            &Vitality,
            &SprintState,
            &Mobility,
        ),
        Without<ViewOwner>,
    >,
    mut owner: Query<
        (
            &mut Player,
            &mut WeaponInventory,
            &mut Transform,
            &mut Vitality,
            &mut SprintState,
            &mut Mobility,
        ),
        With<ViewOwner>,
    >,
) {
    let local = local_slot(client.as_deref());
    let Some((s, input, pose, life, running, movement)) =
        players.iter().find(|(s, ..)| Some(s.id) == local)
    else {
        return;
    };
    session.character = s.id as usize;
    let control = input.0;
    actions.suspended = life.state() != LifeState::Standing;
    actions.sprint = running.sprinting;
    actions.fire = control.fire;
    actions.fire_held = control.fire;
    actions.ads = control.ads;
    actions.melee = control.melee;
    actions.reload = control.reload;
    let player = Player {
        yaw: control.yaw,
        pitch: control.pitch,
        velocity: s.player.velocity,
        height: s.player.height,
        grounded: s.player.grounded,
        crouched: s.player.crouched,
        prone: s.player.prone,
        eye_height: s.player.eye_height,
    };
    if let Ok((mut view, mut inventory, mut position, mut health, mut sprint, mut mobility)) =
        owner.single_mut()
    {
        *view = player;
        *position = *pose;
        *health = *life;
        // Holding sprint after exhaustion, or during a dive, is not a running pose.
        sprint.sprinting = running.sprinting;
        mobility.dive = movement.dive;
        let authoritative = &s.inventory;
        if inventory.sequence != authoritative.sequence
            || inventory
                .active()
                .map(|w| (&w.definition, w.magazine, w.left_magazine, &w.attachment))
                != authoritative
                    .active()
                    .map(|w| (&w.definition, w.magazine, w.left_magazine, &w.attachment))
        {
            inventory.clone_from(authoritative);
        } else {
            inventory.apply_playback(authoritative.playback());
        }
    } else {
        let grenade = game
            .content
            .weapon_named("weapon.frag_grenade_zm")
            .expect("validated starting grenade");
        let mut sprint = SprintState::new(game.tuning.sprint_seconds);
        sprint.sprinting = running.sprinting;
        commands.spawn((
            ViewOwner,
            player,
            *pose,
            *life,
            s.inventory.clone(),
            GrenadeInventory::new(
                grenade.id.clone(),
                grenade
                    .throwable
                    .as_ref()
                    .expect("validated starting grenade"),
            ),
            sprint,
            Mobility {
                dive: movement.dive,
                ..default()
            },
            Visibility::Inherited,
        ));
    }
}

fn camera(
    game: Res<GameDefinition>,
    time: Res<Time>,
    client: Option<Res<Client>>,
    players: Query<(&Survivor, &Input, &Transform, &Vitality), Without<GameCamera>>,
    mut cameras: Query<(&mut Transform, &mut Projection), With<GameCamera>>,
    mut previous: Local<Option<Vec3>>,
) {
    let local = local_slot(client.as_deref());
    let (Some((s, input, pose, life)), Ok((mut camera, mut projection))) = (
        players.iter().find(|(s, ..)| Some(s.id) == local),
        cameras.single_mut(),
    ) else {
        return;
    };
    let eye = if life.state() == LifeState::Standing {
        s.player.eye(pose)
    } else {
        pose.translation + Vec3::Y * (0.42 - s.player.height * 0.5)
    };
    let position = previous
        .filter(|last| last.distance_squared(eye) < 4.)
        .map_or(eye, |last| {
            last.lerp(eye, 1. - (-40. * time.delta_secs()).exp())
        });
    *previous = Some(position);
    camera.translation = position;
    camera.rotation = Quat::from_rotation_y(input.0.yaw) * Quat::from_rotation_x(input.0.pitch);
    if let Projection::Perspective(p) = &mut *projection {
        let fov = rendering::BASE_FOV_DEGREES;
        p.fov = s
            .inventory
            .definition(&game.content.weapons)
            .map_or(fov.to_radians(), |w| s.inventory.ads_fov(fov, w));
    }
}
