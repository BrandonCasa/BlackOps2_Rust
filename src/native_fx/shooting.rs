use super::*;
use crate::{
    movement::platforms::{MovingPlatform, PassengerDeck, PlatformSupport},
    origins::content::WeaponId,
    presentation::Rig,
};
use bevy::{
    camera::primitives::Aabb, ecs::system::SystemParam, transform::helper::TransformHelper,
    world_serialization::WorldInstanceReady,
};
use std::collections::HashMap;

#[derive(Message)]
pub(crate) struct Shot {
    pub owner: Entity,
    pub weapon: WeaponId,
    pub view_weapon: WeaponId,
    pub left: bool,
    pub origin: Vec3,
    pub end: Option<(Vec3, Option<MountedShot>)>,
    pub trail: Option<Entity>,
    pub muzzle: bool,
    pub eject: bool,
    pub last: bool,
}

impl Shot {
    pub(crate) fn pulse(owner: Entity, weapon: &WeaponId, origin: Vec3, end: Vec3) -> Self {
        Self {
            owner,
            weapon: weapon.clone(),
            view_weapon: weapon.clone(),
            left: false,
            origin,
            end: Some((end, None)),
            trail: None,
            muzzle: true,
            eject: false,
            last: false,
        }
    }
}

#[derive(SystemParam)]
pub(crate) struct ShotPlatforms<'w, 's> {
    supports: Query<'w, 's, &'static PlatformSupport>,
    passengers:
        Query<'w, 's, (), Or<(With<crate::maps::OnVehicle>, With<crate::maps::BoardingBus>)>>,
    platforms: Query<
        'w,
        's,
        (&'static Transform, Option<&'static PassengerDeck>),
        (
            With<MovingPlatform>,
            Without<crate::projectiles::WeaponProjectile>,
        ),
    >,
}

impl ShotPlatforms<'_, '_> {
    // Only a shot that terminates on the same platform or one of its
    // passengers should travel with it. Street hits remain in world space.
    pub(crate) fn shared(&self, owner: Entity, target: Entity) -> Option<MountedShot> {
        let platform = self.supports.get(owner).ok()?.entity?;
        let (pose, deck) = self.platforms.get(platform).ok()?;
        (platform == target || deck.is_some() && self.passengers.contains(target))
            .then_some(MountedShot::new(platform, *pose))
    }

    pub(crate) fn pose(&self, platform: Entity) -> Option<&Transform> {
        self.platforms.get(platform).ok().map(|(pose, _)| pose)
    }

    fn muzzle(&self, owner: Entity, point: Vec3, t: f32) -> Option<MountedMuzzle> {
        let platform = self.supports.get(owner).ok()?.entity?;
        let (pose, deck) = self.platforms.get(platform).ok()?;
        let frame = deck.map_or(*pose, |deck| deck.render_pose(t));
        Some(MountedMuzzle {
            platform,
            local: frame.rotation.inverse() * (point - frame.translation),
        })
    }
}

#[derive(Component)]
struct MountedMuzzle {
    platform: Entity,
    local: Vec3,
}

#[derive(Component, Clone, Copy)]
pub(crate) struct MountedShot {
    platform: Entity,
    fixed: Transform,
    render: Transform,
}

impl MountedShot {
    pub(crate) fn new(platform: Entity, pose: Transform) -> Self {
        Self {
            platform,
            fixed: pose,
            render: pose,
        }
    }

    pub(super) fn rotation(&self) -> Quat {
        self.render.rotation * self.fixed.rotation.inverse()
    }

    pub(super) fn point(&self, point: Vec3) -> Vec3 {
        self.render.translation + self.rotation() * (point - self.fixed.translation)
    }

    pub(super) fn fixed_point(&self, point: Vec3) -> Vec3 {
        self.fixed.translation + self.rotation().inverse() * (point - self.render.translation)
    }
}

fn carry_shots(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    platforms: Query<(&Transform, Option<&PassengerDeck>), With<MovingPlatform>>,
    attached: Query<(), With<AttachedSource>>,
    mut shots: Query<(
        &mut MountedShot,
        Option<&mut Tracer>,
        Option<&mut Emitter>,
        Option<&MountedMuzzle>,
        Option<&EffectChildren>,
    )>,
) {
    for (mut shot, tracer, emitter, muzzle, children) in &mut shots {
        let Ok((pose, deck)) = platforms.get(shot.platform) else {
            continue;
        };
        shot.render = deck.map_or(*pose, |deck| deck.render_pose(time.overstep_fraction()));
        if !shot.is_added() {
            continue;
        }
        if let Some(mut tracer) = tracer {
            tracer.start = shot.fixed_point(tracer.start);
        }
        // Free rings already spawned in flight need the same contact frame.
        // Attached particles inherit the movement from their source directly.
        if let Some(children) = children {
            for &child in &children.0 {
                if !attached.contains(child) {
                    commands.entity(child).try_insert(*shot);
                }
            }
        }
        // An impact may arrive several physics ticks after the shot. Convert
        // the pending first segment from its launch frame to the contact frame.
        if let (Some(mut emitter), Some(muzzle)) = (emitter, muzzle)
            && muzzle.platform == shot.platform
        {
            let start = shot.fixed.translation + shot.fixed.rotation * muzzle.local;
            if emitter.schedules.is_empty() {
                if let Some(previous) = &mut emitter.previous {
                    previous.translation = start;
                }
            } else {
                for schedule in &mut emitter.schedules {
                    if schedule.count == 0 {
                        schedule.trail_start = Some(start);
                    }
                }
            }
        }
    }
}

#[test]
fn boarders_and_riders_share_the_deck_but_street_hits_do_not() {
    use bevy::ecs::system::RunSystemOnce;
    let mut world = World::new();
    let contact = Transform::from_xyz(30., 2., 5.).with_rotation(Quat::from_rotation_y(0.6));
    let platform = world
        .spawn((MovingPlatform, PassengerDeck::new(contact), contact))
        .id();
    let mut support = PlatformSupport::default();
    support.entity = Some(platform);
    let owner = world.spawn(support).id();
    let boarder = world.spawn(crate::maps::BoardingBus).id();
    let rider = world.spawn(crate::maps::OnVehicle).id();
    let street = world.spawn_empty().id();
    let mut frame = world
        .run_system_once(move |platforms: ShotPlatforms| {
            assert!(platforms.shared(owner, street).is_none());
            assert!(platforms.shared(street, rider).is_none());
            assert!(platforms.shared(owner, rider).is_some());
            assert!(platforms.shared(owner, platform).is_some());
            platforms.shared(owner, boarder).unwrap()
        })
        .unwrap();
    frame.render = Transform::from_xyz(34., 2., 7.).with_rotation(Quat::from_rotation_y(-0.2));
    for end in [Vec3::new(2., 1., 0.), Vec3::new(4., 1.5, 1.)] {
        let moved = frame.point(contact.transform_point(end));
        assert!(moved.abs_diff_eq(frame.render.transform_point(end), 1e-5));
    }

    world.init_resource::<Time<Fixed>>();
    let trail = world.spawn(frame).id();
    let ring = world.spawn(EffectParent(trail)).id();
    let attached = world
        .spawn((EffectParent(trail), AttachedSource::Particle(ring)))
        .id();
    world.run_system_once(carry_shots).unwrap();
    assert_eq!(world.get::<MountedShot>(ring).unwrap().platform, platform);
    assert!(world.get::<MountedShot>(attached).is_none());
}

#[test]
fn ray_gun_rings_stop_at_contact_even_as_the_bus_turns() {
    let mut frame = MountedShot {
        platform: Entity::PLACEHOLDER,
        fixed: Transform::from_xyz(32., 0., 14.),
        render: Transform::from_xyz(32.1, 0., 14.).with_rotation(Quat::from_rotation_y(0.02)),
    };
    let muzzle = frame.fixed.translation + Vec3::Y;
    let contact = muzzle + 2.2 * Vec3::X;
    let spacing = 20. * 0.0254;
    let end = Transform::from_translation(frame.point(contact)).with_rotation(frame.rotation());
    let rings: Vec<_> = trail_emissions(muzzle, end, spacing, Some(&frame)).collect();
    assert_eq!(rings.len(), 4);
    let last = rings.last().unwrap();
    assert!(
        last.translation
            .abs_diff_eq(muzzle + 4. * spacing * Vec3::X, 1e-5)
    );
    assert!((last.rotation * Vec3::X).abs_diff_eq(Vec3::X, 1e-5));
    frame.render = Transform::from_xyz(39., 1., 11.).with_rotation(Quat::from_rotation_y(0.8));
    let end = Transform::from_translation(frame.point(contact));
    assert_eq!(
        trail_emissions(last.translation, end, spacing, Some(&frame)).count(),
        0
    );
    assert!(trail_emissions(last.translation, end, spacing, None).count() > 0);
}

#[derive(Component, Default)]
pub(crate) struct Sockets {
    pub(crate) flash: Option<Entity>,
    alternate: Option<Entity>,
    pub(crate) brass: Option<Entity>,
}

#[derive(SystemParam)]
pub(crate) struct ViewmodelSockets<'w, 's> {
    rigs: Query<'w, 's, (&'static Rig, &'static Sockets, &'static Visibility)>,
}

impl ViewmodelSockets<'_, '_> {
    pub(crate) fn get(&self, owner: Entity, weapon: &WeaponId, left: bool) -> Option<&Sockets> {
        self.rigs
            .iter()
            .find(|(rig, sockets, visible)| {
                rig.owner == owner
                    && rig.ready
                    && rig.attached
                    && **visible != Visibility::Hidden
                    && &rig.weapon == weapon
                    && rig.left == left
                    && (sockets.flash.is_some()
                        || sockets.alternate.is_some()
                        || sockets.brass.is_some())
            })
            .map(|(_, sockets, _)| sockets)
    }
}

#[derive(Component)]
pub(super) struct ViewmodelFx;

#[cfg(feature = "dev-tools")]
#[derive(Component)]
struct FlashOrigin(Vec3);

#[cfg(feature = "dev-tools")]
pub(crate) fn inspect(world: &mut World) -> serde_json::Value {
    use serde_json::json;
    let mut flashes = Vec::new();
    for (emitter, origin, parent, local, pose) in world
        .query::<(
            &Emitter,
            &FlashOrigin,
            &ChildOf,
            &Transform,
            &GlobalTransform,
        )>()
        .iter(world)
    {
        let tag = parent.parent();
        let Some(socket) = world.get::<GlobalTransform>(tag) else {
            continue;
        };
        flashes.push(json!({
            "effect": emitter.name,
            "socket": world.get::<Name>(tag).map(Name::as_str),
            "tag": socket.translation().to_array(),
            "socket_offset": socket.transform_point(local.translation).to_array(),
            "origin": origin.0.to_array(),
            "live": pose.translation().to_array(),
        }));
    }
    let tracers: Vec<_> = world
        .query::<&Tracer>()
        .iter(world)
        .map(|tracer| json!({"origin":tracer.start.to_array(), "hit":tracer.end.to_array()}))
        .collect();
    let sprites = world
        .query::<&NativeEffectDraw>()
        .iter(world)
        .filter(|draw| draw.viewmodel && draw.index_count > 0)
        .count();
    json!({"flashes":flashes, "tracers":tracers, "attached_draws":sprites,
           "enabled":crate::rendering::RenderFeature::MuzzleEffects.enabled()})
}

#[derive(Component)]
struct StaffGlow {
    socket: Entity,
    effect: &'static str,
    active: Option<(Entity, u32)>,
}

#[derive(Clone, Deserialize)]
pub(crate) struct TracerDefinition {
    pub(crate) kind: String,
    material: String,
    pub(crate) draw_interval: u8,
    pub(crate) speed: f32,
    pub(crate) beam_length: f32,
    pub(crate) beam_width: f32,
    pub(super) screw_radius: f32,
    pub(super) screw_distance: f32,
    pub(crate) fade_time: f32,
    pub(crate) fade_scale: f32,
    tex_repeat_rate: f32,
    pub(super) colors: [[f32; 4]; 5],
}

pub(crate) fn origins_tracers() -> BTreeMap<String, TracerDefinition> {
    serde_json::from_str(include_str!("../../gameplay/origins/tracers.json"))
        .expect("original weapon TracerDef records")
}

// All shots start at the animated muzzle. The discharge is a tight helix,
// the sound wave a wider spiral. Distances are native inches.
pub(super) fn dead_air_tracers(catalog: &mut Catalog) {
    use crate::weapons::dead_air::{RELAY, SIREN, UNDERTOW};
    for (id, [r, g, b], radius, pitch) in [
        (RELAY, [0.03, 0.96, 1.], 0.85, 18.),
        (SIREN, [1., 0.37, 0.05], 3.2, 12.),
        (UNDERTOW, [0.33, 0.51, 1.], 2.4, 37.),
    ] {
        catalog.tracers.insert(
            id.into(),
            TracerDefinition {
                kind: "Laser".into(),
                material: "gfx_tracer".into(),
                draw_interval: 1,
                speed: 4800.,
                beam_length: 360.,
                beam_width: 1.8,
                screw_radius: radius,
                screw_distance: pitch,
                fade_time: 0.,
                fade_scale: 1.,
                tex_repeat_rate: 2.,
                colors: [0., 0.55, 0.95, 1., 0.].map(|alpha| [r, g, b, alpha]),
            },
        );
    }
}

#[derive(Component)]
struct Tracer {
    definition: String,
    start: Vec3,
    end: Vec3,
    age: f32,
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<TracerCadence>()
        .add_message::<Shot>()
        .add_observer(bind_sockets)
        .add_systems(
            Update,
            (staff_glows, shots, carry_shots, animate_tracers)
                .chain()
                .after(crate::presentation::PresentationAnimation)
                .before(super::spawn)
                .run_if(in_state(GameState::Playing)),
        );
}

fn bind_sockets(
    event: On<WorldInstanceReady>,
    mut commands: Commands,
    rigs: Query<&Rig>,
    children: Query<&Children>,
    names: Query<&Name>,
) {
    let Ok(rig) = rigs.get(event.entity) else {
        return;
    };
    if rig.arms || rig.knife {
        return;
    }
    let mut sockets = Sockets::default();
    let mut crystal = None;
    for child in children.iter_descendants(event.entity) {
        match names.get(child).map(Name::as_str) {
            Ok("tag_crystal") => crystal = Some(child),
            Ok("tag_flash") => sockets.flash = Some(child),
            Ok("tag_flash1") if rig.left => sockets.flash = Some(child),
            Ok("tag_flash_alt") => sockets.alternate = Some(child),
            Ok("tag_brass") => sockets.brass = Some(child),
            Ok("tag_brass1") if rig.left => sockets.brass = Some(child),
            _ => {}
        }
    }
    let flash = sockets.flash;
    commands.entity(event.entity).insert(sockets);
    let (socket, effect) = match rig.weapon.0.as_str() {
        "weapon.staff_air_zm" | "weapon.staff_air_upgraded_zm" => {
            (crystal, "maps/zombie_tomb/fx_tomb_elem_reveal_air_glow")
        }
        "weapon.staff_lightning_zm" | "weapon.staff_lightning_upgraded_zm" => {
            (crystal, "maps/zombie_tomb/fx_tomb_elem_reveal_elec_glow")
        }
        "weapon.staff_fire_zm" | "weapon.staff_fire_upgraded_zm" => {
            (crystal, "maps/zombie_tomb/fx_tomb_elem_reveal_fire_glow")
        }
        "weapon.staff_water_zm" | "weapon.staff_water_upgraded_zm" => {
            (crystal, "maps/zombie_tomb/fx_tomb_elem_reveal_ice_glow")
        }
        "weapon.staff_revive_zm" => (flash, "maps/zombie_tomb/fx_tomb_elem_reveal_glow"),
        _ => return,
    };
    if let Some(socket) = socket {
        commands.entity(event.entity).insert(StaffGlow {
            socket,
            effect,
            active: None,
        });
    }
}

pub(crate) fn socket_local(offset: [f32; 3], scale: f32) -> Transform {
    let frame = crate::rendering::world::source_frame().inverse();
    Transform::from_matrix(
        frame * Mat4::from_translation(native(offset)) * Mat4::from_scale(Vec3::splat(scale)),
    )
}

pub(crate) fn viewmodel_fx(
    commands: &mut Commands,
    effect: &str,
    tag: Entity,
    offset: [f32; 3],
    scale: f32,
) -> Entity {
    let emitter = super::attach(commands, effect, tag, socket_local(offset, scale));
    commands.entity(emitter).insert(ViewmodelFx);
    emitter
}

fn staff_glows(
    mut commands: Commands,
    mut rigs: Query<(&Rig, &ChildOf, &Visibility, &mut StaffGlow)>,
    views: Query<&Visibility>,
    inventories: Query<&crate::weapons::WeaponInventory>,
) {
    for (rig, parent, visible, mut glow) in &mut rigs {
        let charge = inventories
            .get(rig.owner)
            .ok()
            .filter(|inventory| {
                rig.ready
                    && rig.attached
                    && *visible != Visibility::Hidden
                    && views
                        .get(parent.parent())
                        .is_ok_and(|v| *v != Visibility::Hidden)
                    && inventory
                        .active()
                        .is_some_and(|w| w.definition == rig.weapon && w.magazine > 0)
            })
            .map(|inventory| inventory.charge_level);
        if glow.active.map(|(_, level)| level) == charge {
            continue;
        }
        if let Some((emitter, _)) = glow.active.take() {
            commands.entity(emitter).try_despawn();
        }
        if let Some(level) = charge {
            let scale = (1. + level as f32 * 0.25) / 16.;
            let emitter = viewmodel_fx(&mut commands, glow.effect, glow.socket, [0.; 3], scale);
            glow.active = Some((emitter, level));
        }
    }
}

fn socket_pose(
    entity: Option<Entity>,
    poses: &TransformHelper,
    offset: [f32; 3],
) -> Option<Transform> {
    let matrix = poses.compute_global_transform(entity?).ok()?.to_matrix();
    if matrix.determinant() == 0. {
        return None;
    }
    // Use exactly the transform inherited by the flash, including tag scale.
    Some(Transform::from_matrix(
        matrix * socket_local(offset, 1.).to_matrix(),
    ))
}

#[test]
fn scaled_socket_keeps_the_flash_and_tracer_together() {
    use bevy::ecs::system::RunSystemOnce;

    let mut world = World::new();
    let weapon = Transform::from_xyz(1., 2., 3.)
        .with_rotation(Quat::from_rotation_y(0.6))
        .with_scale(Vec3::splat(1.25));
    let root = world.spawn(weapon).id();
    let tag = Transform::from_matrix(crate::rendering::world::source_frame());
    let socket = world.spawn((tag, ChildOf(root))).id();
    let offset = [4., 2., -1.];
    let sprite = world
        .spawn((socket_local(offset, 1.), ChildOf(socket)))
        .id();
    let (flash, tracer) = world
        .run_system_once(move |poses: TransformHelper| {
            let flash = poses
                .compute_global_transform(sprite)
                .unwrap()
                .translation();
            let tracer = socket_pose(Some(socket), &poses, offset)
                .unwrap()
                .translation;
            (flash, tracer)
        })
        .unwrap();
    assert!(flash.abs_diff_eq(weapon.transform_point(native(offset)), 1e-5));
    assert!(flash.abs_diff_eq(tracer, 1e-5));
}

/// First-person rigs and remote co-op survivors both submit shots. Keep
/// cadence by the full entity generation, independent of the player's slot.
#[derive(Resource, Default)]
pub(crate) struct TracerCadence(HashMap<Entity, u8>);

impl TracerCadence {
    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }

    fn prune(&mut self, owners: &Query<Entity>) {
        self.0.retain(|owner, _| owners.contains(*owner));
    }

    fn due(&mut self, owner: Entity, interval: u8) -> bool {
        let count = self.0.entry(owner).or_default();
        if *count == 0 || *count > interval {
            *count = interval;
        }
        *count = count.saturating_sub(1);
        *count == 0
    }
}

#[test]
fn remote_tracer_counts_survive_frames_but_not_despawn_or_session_clear() {
    use bevy::ecs::system::RunSystemOnce;
    let mut world = World::new();
    world.init_resource::<TracerCadence>();
    let remote = world.spawn_empty().id();
    let other = world.spawn_empty().id();
    let shot = |world: &mut World, id: Entity| {
        world
            .run_system_once(
                move |mut cadence: ResMut<TracerCadence>, owners: Query<Entity>| {
                    cadence.prune(&owners);
                    cadence.due(id, 2)
                },
            )
            .unwrap()
    };
    assert!(!shot(&mut world, remote));
    assert!(!shot(&mut world, other));
    assert!(shot(&mut world, remote));
    world.despawn(other);
    let replacement = world.spawn_empty().id();
    assert!(!shot(&mut world, replacement));
    assert!(!world.resource::<TracerCadence>().0.contains_key(&other));
    world.resource_mut::<TracerCadence>().clear();
    assert!(!shot(&mut world, replacement));
    assert!(shot(&mut world, replacement));
}

fn shots(
    mut commands: Commands,
    mut events: MessageReader<Shot>,
    catalog: Res<Catalog>,
    game: Res<GameDefinition>,
    rigs: ViewmodelSockets,
    poses: TransformHelper,
    platforms: ShotPlatforms,
    time: Res<Time<Fixed>>,
    mut trails: Query<&mut Emitter>,
    owners: Query<Entity>,
    materials: Res<material::Materials>,
    mut geometries: ResMut<Assets<NativeEffectGeometry>>,
    mut counters: ResMut<TracerCadence>,
) {
    counters.prune(&owners);
    if events.is_empty() {
        return;
    }
    for shot in events.read() {
        let weapon = game
            .content
            .weapon(&shot.weapon)
            .expect("shot owns its source weapon definition");
        let effects = &weapon.effects;
        let muzzle = effects.flash.as_ref().filter(|_| shot.muzzle);
        let shell = match (shot.eject, shot.last) {
            (false, _) => None,
            (true, true) => effects.last_shell.as_ref(),
            (true, false) => effects.shell.as_ref(),
        };
        let tracer = effects.tracer.as_ref().zip(shot.end);
        if muzzle.is_none() && shell.is_none() && tracer.is_none() && shot.trail.is_none() {
            continue;
        }
        let sockets = rigs.get(shot.owner, &shot.view_weapon, shot.left);
        let flash = sockets.and_then(|sockets| {
            if effects.alternate_flash {
                sockets.alternate.or(sockets.flash)
            } else {
                sockets.flash
            }
        });
        let flash_pose = socket_pose(flash, &poses, effects.flash_offset);
        if let (Some(effect), Some(tag), Some(_pose)) = (muzzle, flash, flash_pose) {
            let _emitter = viewmodel_fx(&mut commands, effect, tag, effects.flash_offset, 1.);
            // The workshop guns keep their receiver's gas, smoke and shell
            // effects. Their coloured muzzle ports ride the very same tag.
            if catalog.contains(&shot.weapon.0) {
                viewmodel_fx(&mut commands, &shot.weapon.0, tag, effects.flash_offset, 1.);
            }
            #[cfg(feature = "dev-tools")]
            commands
                .entity(_emitter)
                .insert(FlashOrigin(_pose.translation));
        }
        if let (Some(effect), Some(sockets)) = (shell, sockets)
            && let Some(mut pose) = socket_pose(sockets.brass, &poses, effects.shell_offset)
        {
            let [pitch, yaw, roll] = effects.shell_rotation.map(f32::to_radians);
            pose.rotation *= Quat::from_euler(EulerRot::YXZ, -yaw, pitch, -roll);
            super::emit(&mut commands, effect, pose);
        }
        // Keep collision on the sight line. Seed the renderer's first segment
        // at the animated muzzle, even for impacts on the launch tick.
        if let Some(trail) = shot.trail
            && let Ok(mut emitter) = trails.get_mut(trail)
            && let Some(start) = &mut emitter.previous
            && let Some(socket) = flash_pose
        {
            start.translation = socket.translation;
            if let Some(muzzle) =
                platforms.muzzle(shot.owner, socket.translation, time.overstep_fraction())
            {
                commands.entity(trail).insert(muzzle);
            }
        }
        let Some((name, (end, frame))) = tracer else {
            continue;
        };
        let definition = catalog
            .tracers
            .get(name)
            .expect("required original weapon tracer");
        // Weapon switches preserve the shooter's tracer countdown.
        if !counters.due(shot.owner, definition.draw_interval) {
            continue;
        }
        let start = match (flash_pose, flash) {
            (Some(pose), _) => pose.translation,
            // A temporarily hidden or degenerate tag cannot start a reliable beam.
            (None, Some(_)) => continue,
            (None, None) => shot.origin,
        };
        if start.distance(end) <= 5. * 0.0254 || (end - start).dot(end - shot.origin) <= 0. {
            continue;
        }
        let mut tracer = commands.spawn((
            SessionEntity,
            Tracer {
                definition: name.clone(),
                start,
                end,
                age: 0.,
            },
            Transform::from_translation(start),
            Visibility::Inherited,
            Aabb::default(),
            NativeEffectDraw {
                viewmodel: false,
                geometry: EffectSource::Mesh(geometries.add(NativeEffectGeometry {
                    layout: crate::rendering::native_effect::NativeEffectVertexLayout::Packed32,
                    vertices: Vec::new(),
                    indices: Vec::new(),
                })),
                material: materials
                    .get(&definition.material)
                    .expect("original tracer material"),
                first_index: 0,
                index_count: 0,
                sort_center: start,
            },
        ));
        if let Some(frame) = frame {
            tracer.insert(frame);
        }
    }
}

fn animate_tracers(
    mut commands: Commands,
    catalog: Res<Catalog>,
    time: Res<Time>,
    cameras: Query<&Transform, (With<crate::rendering::GameCamera>, Without<Tracer>)>,
    mut tracers_query: Query<(
        Entity,
        &mut Tracer,
        &mut Transform,
        &mut Aabb,
        &mut NativeEffectDraw,
        Option<&MountedShot>,
    )>,
    mut geometries: ResMut<Assets<NativeEffectGeometry>>,
) {
    let Ok(camera) = cameras.single() else { return };
    for (entity, mut tracer, mut pose, mut bounds, mut draw, frame) in &mut tracers_query {
        let definition = &catalog.tracers[&tracer.definition];
        let muzzle = frame.map_or(tracer.start, |f| f.point(tracer.start));
        let end = frame.map_or(tracer.end, |f| f.point(tracer.end));
        let delta = end - muzzle;
        let distance = delta.length();
        let direction = delta / distance;
        let smoke = definition.kind == "Smoke";
        let life = if smoke {
            definition.fade_time
        } else {
            distance / (definition.speed * 0.0254)
        };
        if !tracer.is_added() {
            tracer.age += time.delta_secs();
        }
        if tracer.age >= life {
            commands.entity(entity).despawn();
            continue;
        }
        let travelled = tracer.age
            * if smoke {
                0.1 * 0.0254
            } else {
                definition.speed * 0.0254
            };
        let start = muzzle
            + direction * travelled
            + if smoke {
                Vec3::Y * (tracer.age * 2. * 0.0254)
            } else {
                Vec3::ZERO
            };
        let length = (distance - travelled).min(definition.beam_length * 0.0254);
        let fade = if smoke { 1. - tracer.age / life } else { 1. };
        let width =
            definition.beam_width.min(4.) * ((definition.fade_scale - 1.) * (1. - fade) + 1.);
        let geometry = beam(
            definition,
            direction,
            length,
            camera.translation - start,
            width,
            fade,
            smoke,
        );
        pose.translation = start;
        *bounds = geometry.1;
        draw.index_count = (geometry.0.indices.len() / 2) as u32;
        draw.sort_center = start + direction * (length * 0.5);
        draw.geometry.set_mesh(&mut geometries, geometry.0);
    }
}

fn beam(
    definition: &TracerDefinition,
    direction: Vec3,
    length: f32,
    eye: Vec3,
    width: f32,
    fade: f32,
    smoke: bool,
) -> (NativeEffectGeometry, Aabb) {
    let right = direction
        .cross(eye)
        .try_normalize()
        .unwrap_or_else(|| direction.any_orthonormal_vector());
    let up = right.cross(direction);
    let sections = ((length / 0.0254 * if smoke { 1. } else { 8. }) / definition.screw_distance)
        .floor()
        .clamp(1., 255.) as usize;
    let mut geometry = NativeEffectGeometry {
        layout: crate::rendering::native_effect::NativeEffectVertexLayout::Packed32,
        vertices: Vec::with_capacity((sections + 1) * 64),
        indices: Vec::with_capacity(sections * 12),
    };
    let mut low = Vec3::splat(f32::INFINITY);
    let mut high = Vec3::splat(f32::NEG_INFINITY);
    for i in 0..=sections {
        let fraction = i as f32 / sections as f32;
        let phase =
            fraction * length / (definition.screw_distance * 0.0254) * std::f32::consts::TAU;
        let center = direction * (fraction * length)
            + (right * phase.cos() + up * phase.sin()) * (definition.screw_radius * 0.0254);
        let sample = fraction * 4.;
        let index = (sample.floor() as usize).min(3);
        let color: [u8; 4] = std::array::from_fn(|channel| {
            let value = definition.colors[index][channel]
                + (definition.colors[index + 1][channel] - definition.colors[index][channel])
                    * (sample - index as f32);
            (value * if channel == 3 { fade } else { 1. } * 255.).clamp(0., 255.) as u8
        });
        for (side, v) in [(-1., 0.), (1., 1.)] {
            let point = center + right * (side * width * 0.0254 * 0.5);
            low = low.min(point);
            high = high.max(point);
            super::geometry::vertex(
                &mut geometry.vertices,
                Vec3::new(point.x, -point.z, point.y) / 0.0254,
                color,
                Vec2::new(fraction * definition.tex_repeat_rate, v),
                0x7f7fffff,
            );
        }
        if i > 0 {
            let a = ((i - 1) * 2) as u16;
            for index in [a, a + 1, a + 2, a + 1, a + 3, a + 2] {
                geometry.indices.extend_from_slice(&index.to_le_bytes());
            }
        }
    }
    (geometry, Aabb::from_min_max(low, high))
}
