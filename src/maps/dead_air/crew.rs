//! Station 09's lost watch. One head assembly and one chest assembly per
//! uniform, fitted in the exported skeleton's inches (+X up, +Y forward).
use super::stage::{
    Surface,
    rig::{GLOW, Model},
    surface,
};
use crate::{
    assets::GameDefinition,
    enemies::{ActorRig, Zombie},
    hit_regions::SkeletalReady,
};
#[cfg(feature = "renzora")]
use bevy::pbr as bevy_pbr;
use bevy::{
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
    render::RenderApp,
};
use bevy_pbr::MeshMaterial3d;
use std::f32::consts::{FRAC_PI_2, TAU};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Crew {
    Diver,
    Signalman,
    Rigger,
}

impl Crew {
    pub(crate) fn for_owner(owner: Entity) -> Self {
        // The gait seed changes on clip transitions. Use the whole entity
        // lifetime instead so equipment and pose always select the same role.
        let seed = owner.index_u32() ^ owner.generation().to_bits();
        match seed.wrapping_mul(0x9e37_79b9) % 3 {
            0 => Self::Diver,
            1 => Self::Signalman,
            _ => Self::Rigger,
        }
    }
}

#[derive(Component)]
pub(crate) struct Equipment;

pub(super) fn install(app: &mut App) {
    if app.get_sub_app(RenderApp).is_some() {
        app.add_observer(equip);
    }
}

#[derive(Default)]
struct Uniforms {
    material: Option<MeshMaterial3d<Surface>>,
    parts: [Option<[Mesh3d; 2]>; 3],
}

impl Uniforms {
    fn parts(
        &mut self,
        crew: Crew,
        meshes: &mut Assets<Mesh>,
        surfaces: &mut Assets<Surface>,
    ) -> (MeshMaterial3d<Surface>, [Mesh3d; 2]) {
        let material = self
            .material
            .get_or_insert_with(|| MeshMaterial3d(surfaces.add(surface(Color::WHITE))))
            .clone();
        let pieces = self.parts[crew as usize].get_or_insert_with(|| {
            let helmet = match crew {
                Crew::Diver => diving_bell(),
                Crew::Signalman => headset(),
                Crew::Rigger => hard_hat(),
            };
            [helmet, harness(crew)].map(|part| Mesh3d(meshes.add(part.build())))
        });
        (material, pieces.clone())
    }
}

// A remote walker has a normal glTF rig rather than solo's hit-region
// skeleton. Pick its uniform by replicated walker ID on every machine.
#[derive(Component)]
pub(crate) struct Watch {
    pub(crate) crew: Crew,
    pub(crate) primary: bool,
    pub(crate) sockets: std::collections::HashMap<String, Entity>,
}

impl Watch {
    pub(crate) fn new(id: u32, primary: bool) -> Self {
        Self {
            crew: [Crew::Diver, Crew::Signalman, Crew::Rigger][(id % 3) as usize],
            primary,
            sockets: default(),
        }
    }
}

pub(super) fn install_coop(app: &mut App) {
    app.add_observer(dress_walker);
}

fn dress_walker(
    ready: On<bevy::world_serialization::WorldInstanceReady>,
    mut commands: Commands,
    mut rigs: Query<&mut Watch>,
    children: Query<&Children>,
    names: Query<&Name>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut surfaces: ResMut<Assets<Surface>>,
    mut uniforms: Local<Uniforms>,
) {
    let Ok(mut rig) = rigs.get_mut(ready.entity) else {
        return;
    };
    // Bind once, before the first clip. The detached face and its helmet
    // must track the same head pose as the body's two neck joints.
    rig.sockets.clear();
    for entity in children.iter_descendants(ready.entity) {
        if let Ok(name) = names.get(entity)
            && matches!(
                name.as_str(),
                "j_head"
                    | "j_neck"
                    | "j_spine4"
                    | "j_spinelower"
                    | "j_spineupper"
                    | "j_shoulder_le"
                    | "j_shoulder_ri"
                    | "j_wrist_le"
                    | "j_wrist_ri"
                    | "j_elbow_le"
                    | "j_elbow_ri"
            )
        {
            rig.sockets.insert(name.as_str().to_owned(), entity);
        }
    }
    let (material, [helmet, harness]) = uniforms.parts(rig.crew, &mut meshes, &mut surfaces);
    let (joint, mesh) = if rig.primary {
        ("j_spine4", harness)
    } else {
        ("j_head", helmet)
    };
    if let Some(&socket) = rig.sockets.get(joint) {
        commands.spawn((
            ChildOf(socket),
            Equipment,
            mesh,
            material,
            Transform::IDENTITY,
        ));
    }
}

fn equip(
    ready: On<Add<SkeletalReady>>,
    mut commands: Commands,
    actors: Query<(&Zombie, &Children)>,
    rigs: Query<&ActorRig>,
    children: Query<&Children>,
    equipment: Query<(), With<Equipment>>,
    game: Res<GameDefinition>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut surfaces: ResMut<Assets<Surface>>,
    mut uniforms: Local<Uniforms>,
) {
    let owner = ready.entity;
    let Ok((zombie, parts)) = actors.get(owner) else {
        return;
    };
    if !game
        .content
        .enemy(&zombie.definition)
        .is_some_and(|e| e.family == "german")
    {
        return;
    }
    // Both the body and the separate face export contain j_head. Parent the
    // helmet to the face's own joint so decapitation hides both together.
    let mut head = None;
    let mut torso = None;
    for rig in rigs.iter_many(parts).matched() {
        if rig.joint(owner, "j_eyeball_ri").is_some() {
            head = rig.joint(owner, "j_head");
        }
        if let Some(spine) = rig.socket(owner, "j_spine4") {
            torso = Some(spine);
        }
    }
    let crew = Crew::for_owner(owner);
    let (material, pieces) = uniforms.parts(crew, &mut meshes, &mut surfaces);
    for (socket, mesh) in [head, torso].into_iter().zip(pieces) {
        let Some(socket) = socket else { continue };
        if children
            .get(socket)
            .is_ok_and(|kids| equipment.iter_many(kids).matched().next().is_some())
        {
            continue;
        }
        commands.spawn((
            ChildOf(socket),
            Equipment,
            mesh,
            material.clone(),
            Transform::IDENTITY,
        ));
    }
}

const IRON: u32 = 0x263038 | Model::METAL;
const BRASS: u32 = 0xc68e4b | Model::METAL;
const COPPER: u32 = 0xd98654 | Model::METAL;
const PATINA: u32 = 0x559681;
const WEBBING: u32 = 0x323638 | Model::CLOTH;
const NAVY: u32 = 0x29516a | Model::CLOTH;
const RUBBER: u32 = 0x171c20;
const ORANGE: u32 = 0xf16b18;
const TAPE: u32 = 0xe1d7a5;
const AMBER: u32 = 0xffad36 | GLOW;
const GREEN: u32 = 0x68ffbf | GLOW;
const RED: u32 = 0xff3217 | GLOW;
// Duller than the actual lamps. Keep these markings legible on the
// unlit outer decks without competing with the eyes at close range.
const HONEY: u32 = 0xb18243 | GLOW;
const MINT: u32 = 0x5caa98 | GLOW;

// Turn a profile around Y. Open ends let the real animated eyes, jaw and
// mouth show through the brass faceplate instead of painting a visor.
fn shell(profile: &[(f32, f32)]) -> Mesh {
    const STEPS: u32 = 24;
    let mut points = Vec::new();
    let mut uv = Vec::new();
    let mut indices = Vec::new();
    for (row, &(y, radius)) in profile.iter().enumerate() {
        for col in 0..STEPS {
            let angle = TAU * col as f32 / STEPS as f32;
            let (s, c) = angle.sin_cos();
            points.push([c * radius, y, s * radius]);
            uv.push([0.5 + c * 0.45, row as f32 / (profile.len() - 1) as f32]);
            if row > 0 {
                let a = (row as u32 - 1) * STEPS + col;
                let b = (row as u32 - 1) * STEPS + (col + 1) % STEPS;
                indices.extend([a, a + STEPS, b, b, a + STEPS, b + STEPS]);
            }
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, points)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_indices(Indices::U32(indices))
        .with_computed_smooth_normals()
}

fn diving_bell() -> Model {
    let mut m = Model::default();
    let center = Vec3::X * 2.55;
    m.add(
        shell(&[
            (-6., 0.1),
            (-5.6, 2.),
            (-4.4, 4.),
            (-2.7, 5.2),
            (0., 5.8),
            (2.6, 5.42),
            (4.4, 4.86),
            (5.7, 4.65),
        ]),
        center,
        Quat::IDENTITY,
        COPPER,
    );
    let rim = center + Vec3::Y * 5.7;
    m.hoop(rim, Vec3::Y, 4.65, 0.43, BRASS);
    m.hoop(rim + Vec3::Y * 0.13, Vec3::Y, 4.2, 0.16, RUBBER);
    m.hoop(rim + Vec3::Y * 0.29, Vec3::Y, 4.24, 0.11, HONEY);
    for i in 0..12 {
        let radial = Quat::from_rotation_y(i as f32 * TAU / 12.) * Vec3::X;
        let stud = rim + 4.65 * radial;
        m.tube(stud, stud + Vec3::Y * 0.57, 0.19, IRON);
    }
    for side in [-Vec3::Z, Vec3::Z] {
        let cap = center + side * 6.1;
        m.tube(center + side * 4., cap, 2.12, PATINA);
        m.hoop(cap, side, 1.99, 0.22, BRASS);
        m.tube(cap, cap + side * 0.12, 1.74, RUBBER);
        for i in -1..=1 {
            let slot = cap + Vec3::X * (i as f32 * 0.64) + side * 0.14;
            m.beam(slot - Vec3::Y * 1.26, slot + Vec3::Y * 1.26, 0.22, AMBER);
        }
        m.tube(
            cap - side + Vec3::X * 0.5,
            cap - side - Vec3::X * 4.,
            0.42,
            BRASS,
        );
    }
    let collar = Vec3::NEG_X * 2.1;
    m.hoop(collar, Vec3::X, 5.38, 0.52, PATINA);
    m.hoop(collar + 0.6 * Vec3::X, Vec3::X, 5., 0.26, BRASS);
    m
}

fn headset() -> Model {
    let mut m = Model::default();
    let seam = Vec3::X * 5.05;
    m.add(
        shell(&[
            (-0.5, 4.17),
            (0.28, 4.34),
            (1.8, 3.88),
            (3., 2.58),
            (3.55, 0.06),
        ]),
        seam,
        Quat::from_rotation_z(-FRAC_PI_2),
        NAVY,
    );
    m.hoop(seam, Vec3::X, 4.24, 0.32, WEBBING);
    m.hoop(seam + Vec3::X * 0.34, Vec3::X, 4.32, 0.13, MINT);
    // Padded headband, receiver cans and a bent gooseneck microphone.
    for side in [-Vec3::Z, Vec3::Z] {
        let ear = Vec3::X * 2.68 + Vec3::NEG_Y * 0.54;
        let jack = ear + side * 4.98;
        m.tube(ear + side * 2.88, jack, 1.93, RUBBER);
        m.hoop(jack, side, 1.76, 0.24, PATINA);
        m.tube(jack, jack + side * 0.55, 1.44, IRON);
        m.hoop(jack + side * 0.56, side, 1.08, 0.11, GREEN);
        let bend = Vec3::new(7.2, -0.6, 0.) + side * 4.36;
        let crown = Vec3::new(8.76, -0.6, 0.);
        m.beam(jack + side * 0.19, bend, 0.43, PATINA);
        m.beam(bend, crown, 0.52, WEBBING);
    }
    let tip = Vec3::new(-0.88, 5.52, 1.16);
    let bend = Vec3::new(-0.9, 3.45, 4.36);
    m.tube(Vec3::new(2.6, -0.5, 5.), bend, 0.16, BRASS);
    m.tube(bend, tip, 0.16, BRASS);
    m.tube(tip - Vec3::Z * 0.8, tip + Vec3::Z * 0.8, 0.54, IRON);
    m
}

fn hard_hat() -> Model {
    let mut m = Model::default();
    let brim = Vec3::X * 4.94;
    m.add(
        shell(&[
            (0., 4.76),
            (0.45, 4.9),
            (2., 4.5),
            (3.44, 3.31),
            (4., 1.42),
            (4., 0.03),
        ]),
        brim,
        Quat::from_rotation_z(-FRAC_PI_2),
        ORANGE,
    );
    m.tube(brim - Vec3::X * 0.15, brim + Vec3::X * 0.15, 5.45, ORANGE);
    m.hoop(brim + Vec3::X, Vec3::X, 4.71, 0.28, WEBBING);
    for sign in [-1., 1.] {
        let ridge = Vec3::new(8.67, 0., 1.24 * sign);
        m.tube(ridge - Vec3::Y * 1.97, ridge + Vec3::Y * 1.97, 0.37, ORANGE);
    }
    let lamp = brim + Vec3::new(1.28, 5.75, 0.);
    m.tube(lamp - Vec3::Y * 2., lamp, 1.24, IRON);
    m.hoop(lamp, Vec3::Y, 1.15, 0.16, BRASS);
    m.tube(lamp, lamp + Vec3::Y * 0.14, 0.92, AMBER);
    m
}

// Shape each shoulder strap over the collar, then down the rib cage. The
// broad fabric panels carry reflective bands and a metal buckle at the belt.
fn harness(crew: Crew) -> Model {
    let mut m = Model::default();
    let (cloth, trim, tape) = match crew {
        Crew::Diver => (WEBBING, BRASS, HONEY),
        Crew::Signalman => (NAVY, PATINA, MINT),
        Crew::Rigger => (ORANGE | Model::CLOTH, TAPE, TAPE),
    };
    for side in [-1.0_f32, 1.] {
        let p = |x, y, z: f32| Vec3::new(x, y, side * z);
        let strap = [
            p(-5.4, -6.2, 4.3),
            p(5.6, -7.4, 4.6),
            p(8.2, -4.2, 5.1),
            p(8.5, 1.7, 5.2),
            p(5.9, 5.5, 4.8),
            p(1., 8.35, 4.1),
            p(-5., 9., 3.8),
            p(-6.4, 7., 3.8),
        ];
        let width = if crew == Crew::Rigger { 3.8 } else { 2.45 };
        for endpoints in strap.windows(2) {
            let (a, b) = (endpoints[0], endpoints[1]);
            let d = b - a;
            m.add(
                Cuboid::new(d.length() + 0.47, 0.92, width).into(),
                (a + b) * 0.5,
                Quat::from_rotation_z(d.y.atan2(d.x)),
                cloth,
            );
        }
        let buckle = p(-4., 9.54, 3.85);
        m.panel(buckle, Vec3::new(1.4, 0.38, width + 0.28), IRON);
        m.panel(
            buckle + Vec3::Y * 0.25,
            Vec3::new(0.7, 0.21, width - 0.44),
            trim,
        );
        for (x, band) in [(1.8, tape), (2.73, trim)] {
            m.add(
                Cuboid::new(0.71, 0.19, width + 0.09).into(),
                p(x, 8.34 - 0.58 * (x - 2.), 4.24),
                Quat::from_rotation_z(-0.52),
                band,
            );
        }
    }
    match crew {
        Crew::Diver => {
            // Twin salvage bottles with a common regulator, supply lines
            // and a brass depth gauge angled toward the wearer's face.
            m.panel(Vec3::new(1., -7.3, 0.), Vec3::new(13., 3., 10.2), IRON);
            for side in [-1., 1.] {
                let tank = Vec3::new(0., -10.9, 2.74 * side);
                m.add(
                    shell(&[
                        (-8., 0.08),
                        (-7.75, 1.8),
                        (-7.28, 2.4),
                        (6.7, 2.4),
                        (7.6, 2.1),
                        (8.1, 1.7),
                        (8.6, 0.86),
                    ]),
                    tank,
                    Quat::from_rotation_z(-FRAC_PI_2),
                    PATINA,
                );
                for x in [-5.6, 5.3] {
                    let clamp = tank + Vec3::X * x;
                    m.tube(clamp, clamp + Vec3::X * 0.91, 2.55, BRASS);
                    m.tube(clamp + Vec3::X * 0.18, clamp + Vec3::X * 0.73, 2.59, HONEY);
                }
                let valve = tank + Vec3::X * 9.44;
                m.tube(valve - Vec3::X * 1.32, valve, 0.88, COPPER);
                let bend = Vec3::new(10.65, -3., 4.78 * side);
                let fitting = Vec3::new(3.85, 6.95, 4.76 * side);
                m.tube(valve, bend, 0.54, RUBBER);
                m.tube(bend, fitting, 0.54, RUBBER);
                m.tube(fitting + Vec3::X, fitting - Vec3::X, 0.79, BRASS);
            }
            m.tube(
                Vec3::new(9., -10.9, -3.),
                Vec3::new(9., -10.9, 3.),
                0.39,
                IRON,
            );
            let dial = Vec3::new(0., 11.7, 0.);
            m.tube(dial - Vec3::Y * 4.7, dial, 1.89, IRON);
            m.hoop(dial, Vec3::Y, 1.78, 0.19, BRASS);
            m.tube(dial, dial + Vec3::Y * 0.06, 1.56, TAPE);
            let pin = dial + Vec3::Y * 0.14;
            m.beam(pin, pin + Vec3::new(0.86, 0., 0.91), 0.16, RUBBER);
            m.tube(pin, pin + Vec3::Y * 0.12, 0.28, RED);
        }
        Crew::Signalman => {
            // Whip, ceramic insulators and an old manpack transmitter.
            let pack = Vec3::new(0., -8.1, 0.);
            m.panel(pack, Vec3::new(14., 5.85, 11.5), PATINA);
            for x in [-6., 6.] {
                m.panel(pack + Vec3::X * x, Vec3::new(1.25, 6.1, 11.8), IRON);
                for side in [-1., 1.] {
                    let strip = pack + Vec3::new(x, -0.32, side * 5.91);
                    m.panel(strip, Vec3::new(0.68, 4.13, 0.12), MINT);
                }
            }
            for i in -3..=3 {
                m.panel(
                    pack + Vec3::new(i as f32, -3., 0.),
                    Vec3::new(0.41, 0.42, 8.6),
                    IRON,
                );
            }
            let feed = pack + Vec3::new(6.5, 0., -4.);
            m.tube(feed, feed + Vec3::X * 3., 0.67, BRASS);
            let tip = feed + Vec3::new(17., -4., -2.7);
            m.tube(feed + Vec3::X * 2.4, tip, 0.18, IRON);
            m.tube(tip - Vec3::X * 0.22, tip + Vec3::X * 0.55, 0.3, RED);
            let receiver = Vec3::new(-0.76, 9.3, -3.7);
            m.panel(receiver, Vec3::new(5.8, 3., 3.52), IRON);
            for i in 0..4 {
                let grille = receiver + Vec3::new(0.1 - i as f32 * 0.53, 1.52, 0.);
                m.panel(grille, Vec3::new(0.21, 0.15, 2.56), RUBBER);
            }
            m.panel(
                receiver + Vec3::new(1.65, 1.58, 0.),
                Vec3::new(1.24, 0.21, 2.69),
                GREEN,
            );
            for offset in [-1., 1.] {
                let knob = receiver + Vec3::new(2.78, 0.3, offset);
                m.tube(knob, knob + Vec3::X * 0.74, 0.51, BRASS);
            }
        }
        Crew::Rigger => {
            let roll = Vec3::new(0., -7.8, 0.);
            m.panel(roll, Vec3::new(12., 3.6, 10.), WEBBING);
            // Stow the heavy line against the back plate in nested turns.
            for row in 0..4 {
                m.hoop(
                    roll - Vec3::Y * 2.05,
                    Vec3::Y,
                    5.94 - row as f32 * 0.94,
                    0.48,
                    TAPE | Model::CLOTH,
                );
            }
            for sign in [-1., 1.] {
                m.panel(
                    roll + Vec3::new(4.1 * sign, -2.49, 0.),
                    Vec3::new(4., 0.33, 1.36),
                    ORANGE,
                );
            }
            let clip = Vec3::new(0.28, 9.31, 4.08);
            m.hoop(clip, Vec3::Y, 1.14, 0.28, IRON);
            let beacon = Vec3::new(-1.82, 10.32, 4.08);
            m.tube(beacon - Vec3::X * 1.2, beacon + Vec3::X * 1.2, 0.66, AMBER);
            for sign in [-1., 1.] {
                let cap = beacon + Vec3::X * (sign * 1.14);
                m.tube(cap, cap + Vec3::X * (sign * 0.47), 0.79, IRON);
            }
        }
    }
    m
}

#[cfg(feature = "dev-tools")]
pub(crate) fn inspect(world: &mut World) -> serde_json::Value {
    use serde_json::{Value, json};
    let mut query = world
        .query_filtered::<(&ChildOf, &GlobalTransform, &InheritedVisibility), With<Equipment>>();
    Value::Array(
        query
            .iter(world)
            .filter_map(|(parent, pose, visibility)| {
                let socket = parent.parent();
                let rig = std::iter::successors(Some(socket), |&joint| {
                    world.get::<ChildOf>(joint).map(ChildOf::parent)
                })
                .find_map(|joint| world.get::<ActorRig>(joint))?;
                let owner = rig.owner();
                Some(json!({
                    "owner": owner.to_bits(),
                    "crew": format!("{:?}", Crew::for_owner(owner)),
                    "socket": world.get::<Name>(socket)?.as_str(),
                    "position": pose.translation().to_array(),
                    "rotation": pose.rotation().to_array(),
                    "visible": visibility.get(),
                }))
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_uniform_batches_into_two_indexed_surfaces() {
        for (crew, helmet) in [
            (Crew::Diver, diving_bell()),
            (Crew::Signalman, headset()),
            (Crew::Rigger, hard_hat()),
        ] {
            for model in [helmet, harness(crew)] {
                let mesh = model.build();
                assert!(mesh.indices().is_some_and(|i| i.len() % 3 == 0));
                for attribute in [
                    Mesh::ATTRIBUTE_NORMAL,
                    Mesh::ATTRIBUTE_COLOR,
                    Mesh::ATTRIBUTE_UV_0,
                ] {
                    assert_eq!(
                        mesh.attribute(attribute).unwrap().len(),
                        mesh.count_vertices()
                    );
                }
            }
        }
    }

    #[test]
    fn helmet_uses_face_rig_and_gear_follows_joint_lifetime() {
        use std::collections::HashMap;
        let mut game = crate::test_support::GAME.clone();
        game.content.enemies = crate::test_support::ACTORS.enemies.clone();
        let actor = game.content.enemy_named("enemy.zombie").unwrap();
        let mut app = App::new();
        app.init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<Surface>>()
            .add_observer(equip);
        let world = app.world_mut();
        let owner = world
            .spawn(Zombie::new(
                Vec3::ZERO,
                actor.id.clone(),
                crate::rounds::Gait::Walk,
            ))
            .id();
        let spine = world.spawn_empty().id();
        let duplicate = world.spawn_empty().id();
        let head = world.spawn_empty().id();
        let eye = world.spawn_empty().id();
        world
            .spawn((
                ChildOf(owner),
                ActorRig::fixture(
                    owner,
                    actor.presentation.clone().unwrap(),
                    HashMap::from([("j_spine4".into(), spine), ("j_head".into(), duplicate)]),
                ),
            ))
            .add_children(&[spine, duplicate]);
        let face = world
            .spawn((
                ChildOf(owner),
                ActorRig::fixture(
                    owner,
                    actor.parts[0].presentation.clone(),
                    HashMap::from([("j_head".into(), head), ("j_eyeball_ri".into(), eye)]),
                ),
            ))
            .add_children(&[head, eye])
            .id();
        world.insert_resource(game);
        for _ in 0..2 {
            world.entity_mut(owner).insert(SkeletalReady);
            world.flush();
            world.entity_mut(owner).remove::<SkeletalReady>();
        }
        let mut pieces = world.query_filtered::<&ChildOf, With<Equipment>>();
        let mounted: Vec<Entity> = pieces.iter(world).map(ChildOf::parent).collect();
        assert_eq!(mounted.len(), 2);
        assert!(mounted.contains(&spine) && mounted.contains(&head));
        world.despawn(face);
        assert_eq!(
            pieces.iter(world).map(ChildOf::parent).collect::<Vec<_>>(),
            [spine]
        );
        world.despawn(owner);
        assert_eq!(pieces.iter(world).count(), 0);
    }
}
