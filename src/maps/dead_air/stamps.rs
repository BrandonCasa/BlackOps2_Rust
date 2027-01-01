//! Workshop prints. One mipmapped sheet and a single mesh for all the
//! enameled nameplates, scales and transfer lettering on each assembly.
use super::stage::{self, Surface, rig::Model};
#[cfg(feature = "renzora")]
use bevy::pbr as bevy_pbr;
use bevy::{
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
    render::RenderApp,
};
use bevy_pbr::MeshMaterial3d;

const LETTERS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789.-/+:><!#&% ";
const CELL: Vec2 = Vec2::new(20., 32.);
const SHEET: Vec2 = Vec2::new(320., 448.);

#[derive(Resource)]
pub(super) struct Ink(MeshMaterial3d<Surface>);

pub(super) fn install(app: &mut App) {
    if app.get_sub_app(RenderApp).is_some() {
        bevy::asset::embedded_asset!(app, "stamps/plates.svg");
        app.add_systems(PreStartup, load);
    }
}

fn load(mut commands: Commands, server: Res<AssetServer>, mut surfaces: ResMut<Assets<Surface>>) {
    let mut material = stage::surface(Color::WHITE);
    material.base.base_color_texture = Some(bevy::asset::load_embedded_asset!(
        &*server,
        "stamps/plates.svg"
    ));
    commands.insert_resource(Ink(MeshMaterial3d(surfaces.add(material))));
}

#[derive(Default)]
pub(super) struct Plate(Model);

impl Plate {
    /// +Z faces the reader and +Y is up. Width includes the margins between letters.
    pub(super) fn text(
        &mut self,
        center: Vec3,
        rotation: Quat,
        height: f32,
        paint: u32,
        text: &str,
    ) {
        self.line(center, rotation, height, paint, text, 0.);
    }

    /// Dark lettering on the specified field colour.
    pub(super) fn reverse(
        &mut self,
        center: Vec3,
        rotation: Quat,
        height: f32,
        paint: u32,
        text: &str,
    ) {
        self.line(center, rotation, height, paint, text, 96.);
    }

    fn line(
        &mut self,
        center: Vec3,
        rotation: Quat,
        height: f32,
        paint: u32,
        text: &str,
        row: f32,
    ) {
        let size = CELL * (height / CELL.y);
        let start = size.x * (1. - text.chars().count() as f32) * 0.5;
        for (i, ch) in text.chars().enumerate() {
            let index = LETTERS
                .find(ch.to_ascii_uppercase())
                .expect("factory alphabet");
            let origin = Vec2::new(
                (index % 16) as f32 * CELL.x,
                row + (index / 16) as f32 * CELL.y,
            );
            let p = center + rotation * (Vec3::X * (start + i as f32 * size.x));
            self.print(p, rotation, size, origin, CELL, paint);
        }
    }

    /// The soda cabinet escutcheons are 1.02 m wide by 255 mm high.
    pub(super) fn soda(&mut self, center: Vec3, id: &str) {
        let y = match id {
            "perk.shortwave" => 200.,
            "perk.safe_harbor" => 280.,
            "perk.brass_catcher" => 360.,
            _ => unreachable!("unknown station soda"),
        };
        self.print(
            center,
            Quat::IDENTITY,
            Vec2::new(1.02, 0.255),
            Vec2::new(0., y),
            Vec2::new(320., 80.),
            0xfff7e3 | Model::CERAMIC,
        );
    }

    fn print(
        &mut self,
        center: Vec3,
        rotation: Quat,
        size: Vec2,
        origin: Vec2,
        pixels: Vec2,
        paint: u32,
    ) {
        let Vec2 { x, y } = 0.5 * size;
        // Inset into the margins to keep neighbouring designs out at grazing angles.
        let a = (origin + Vec2::splat(0.3)) / SHEET;
        let b = (origin + pixels - Vec2::splat(0.3)) / SHEET;
        let face = Mesh::new(PrimitiveTopology::TriangleList, default())
            .with_inserted_attribute(
                Mesh::ATTRIBUTE_POSITION,
                vec![[-x, -y, 0.], [x, -y, 0.], [x, y, 0.], [-x, y, 0.]],
            )
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0., 0., 1.]; 4])
            .with_inserted_attribute(
                Mesh::ATTRIBUTE_UV_0,
                vec![[a.x, b.y], [b.x, b.y], [b.x, a.y], [a.x, a.y]],
            )
            .with_inserted_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]));
        self.0.add(face, center, rotation, paint);
    }

    pub(super) fn finish(
        self,
        meshes: &mut Assets<Mesh>,
        ink: &Ink,
    ) -> (Mesh3d, MeshMaterial3d<Surface>, Transform) {
        (
            Mesh3d(meshes.add(self.0.build())),
            ink.0.clone(),
            Transform::IDENTITY,
        )
    }
}

#[test]
fn both_print_runs_fit_the_sheet() {
    use bevy::mesh::VertexAttributeValues;
    let mut plate = Plate::default();
    plate.text(Vec3::ZERO, Quat::IDENTITY, 0.03, 0xffffdd, LETTERS);
    plate.reverse(Vec3::Y, Quat::IDENTITY, 0.03, 0xffffdd, LETTERS);
    for id in ["perk.shortwave", "perk.safe_harbor", "perk.brass_catcher"] {
        plate.soda(Vec3::ZERO, id);
    }
    let mesh = plate.0.build();
    let Some(VertexAttributeValues::Float32x2(uv)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0) else {
        panic!("missing stamp coordinates");
    };
    assert_eq!(uv.len(), (2 * LETTERS.len() + 3) * 4);
    assert!(uv.iter().flatten().all(|v| (0.0..1.).contains(v)));
}
