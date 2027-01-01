//! Riptide is the deck crew's sealed turbine gun. Dimensions are in the
//! animated muzzle's local millimetres. Each moving piece has its own mesh.
use super::*;

// A row describes a station along the workpiece, the limits of the side
// elevation and the half width. The two receivers use independent profiles.
pub(super) mod mill {
    use super::*;
    use bevy::{
        asset::RenderAssetUsages,
        mesh::{Indices, PrimitiveTopology},
    };

    pub type Section = (f32, f32, f32, f32);
    pub const fn v(x: f32, y: f32, z: f32) -> Vec3 {
        Vec3::new(x, y, z)
    }

    // Rounded rectangular sections swept down an arbitrary axis. Split the
    // shoulders and end faces but keep the rolled edge highlights continuous.
    pub fn sweep(
        m: &mut Model,
        at: Vec3,
        rot: Quat,
        sections: &[Section],
        radius: f32,
        color: u32,
    ) {
        const N: usize = 16;
        let profile = |(x, lo, hi, w): Section| -> [Vec3; N] {
            let r = radius.min(w * 0.98).min((hi - lo) * 0.49);
            std::array::from_fn(|i| {
                let corner = i / 4;
                let a = (corner as f32 + (i % 4) as f32 / 3.) * FRAC_PI_2;
                let (s, c) = a.sin_cos();
                let y = if corner == 0 || corner == 3 {
                    hi - r
                } else {
                    lo + r
                };
                let z = if corner < 2 { w - r } else { r - w };
                v(x, y + r * c, z + r * s)
            })
        };
        let mut positions = Vec::new();
        let mut normals = Vec::new();
        let mut uv = Vec::new();
        let mut indices = Vec::new();
        for pair in sections.windows(2) {
            let [a, b] = [profile(pair[0]), profile(pair[1])];
            let first = positions.len() as u32;
            for i in 0..N {
                let j = (i + 1) % N;
                let prev = (i + N - 1) % N;
                let along = (b[i] - a[i]).normalize();
                for (edge, u) in [(&a, 0.), (&b, 1.)] {
                    let dir = (edge[j] - edge[i]).normalize() + (edge[i] - edge[prev]).normalize();
                    positions.push(edge[i].to_array());
                    normals.push(dir.cross(along).normalize().to_array());
                    uv.push([u, i as f32 / N as f32]);
                }
                let left = first + 2 * i as u32;
                let right = first + 2 * j as u32;
                indices.extend([left, right, left + 1, left + 1, right, right + 1]);
            }
        }
        for (section, sign) in [(sections[0], -1.), (sections[sections.len() - 1], 1.)] {
            let root = positions.len() as u32;
            for point in profile(section) {
                positions.push(point.to_array());
                normals.push([sign, 0., 0.]);
                uv.push([
                    (point.y - section.1) / (section.2 - section.1),
                    0.5 + point.z / (2. * section.3),
                ]);
            }
            for i in 1..N as u32 - 1 {
                let j = root + i;
                indices.extend(if sign > 0. {
                    [root, j, j + 1]
                } else {
                    [root, j + 1, j]
                });
            }
        }
        let mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_indices(Indices::U32(indices));
        m.add(mesh, at, rot, color);
    }

    pub fn shell(m: &mut Model, sections: &[Section], r: f32, ink: u32) {
        sweep(m, Vec3::ZERO, Quat::IDENTITY, sections, r, ink);
    }

    // Rotate a sweep so its length runs down and its cross section follows
    // the magazine curve, palm swell or backstrap in side elevation.
    pub fn vertical(m: &mut Model, at: Vec3, sections: &[Section], r: f32, ink: u32) {
        sweep(m, at, Quat::from_rotation_z(-FRAC_PI_2), sections, r, ink);
    }

    pub fn plate(m: &mut Model, p: Vec3, size: Vec3, r: f32, ink: u32) {
        let h = size * 0.5;
        let t = (r * 0.62).min(h.min_element() * 0.42);
        sweep(
            m,
            p,
            Quat::IDENTITY,
            &[
                (-h.x, t - h.y, h.y - t, h.z - t),
                (t - h.x, -h.y, h.y, h.z),
                (h.x - t, -h.y, h.y, h.z),
                (h.x, t - h.y, h.y - t, h.z - t),
            ],
            r,
            ink,
        );
    }

    pub fn rod(m: &mut Model, a: Vec3, b: Vec3, r: f32, n: u32, ink: u32) {
        m.add(
            Cylinder::new(r, a.distance(b)).mesh().resolution(n).build(),
            a.lerp(b, 0.5),
            Quat::from_rotation_arc(Vec3::Y, (b - a).normalize()),
            ink,
        );
    }

    // Recessed hex driver and witness mark on a domed fastener.
    pub fn screw(m: &mut Model, point: Vec3, axis: Vec3, r: f32) {
        let d = axis * r;
        rod(m, point - d * 0.11, point + d * 0.14, r, 12, RUBBER);
        rod(m, point + d * 0.12, point + d * 0.28, r * 0.81, 12, NICKEL);
        rod(m, point + d * 0.26, point + d * 0.32, r * 0.37, 6, RUBBER);
    }

    pub fn line(m: &mut Model, axis: &[Vec3], r: f32, ink: u32) {
        for pair in axis.windows(2) {
            let d = (pair[1] - pair[0]).normalize() * (0.20 * r);
            rod(m, pair[0] - d, pair[1] + d, r, 8, ink);
        }
    }

    pub fn stamp(m: &mut Model, at: Vec3, face: f32, h: f32, label: &str, ink: u32) {
        for (i, char) in label.chars().enumerate() {
            let text = match char {
                '0' => "02EC0",
                '1' => "31D CE",
                '2' => "02569CE",
                '3' => "02EC 68",
                '4' => "068 2E",
                '5' => "2068EC",
                '6' => "20CE86",
                '7' => "02C",
                '8' => "02EC0 68",
                '9' => "8602EC",
                'A' => "C01E 68",
                'D' => "C015BDC",
                'E' => "20CE 68",
                'H' => "0C 2E 68",
                'I' => "02 1D CE",
                'M' => "C072E",
                'O' => "02EC0",
                'P' => "C0286",
                'R' => "C0286 7E",
                'S' => "2068EC",
                'T' => "02 1D",
                'V' => "0D2",
                'W' => "0C7E2",
                'Y' => "072 7D",
                '-' => "68",
                _ => continue,
            };
            let x = i as f32 - (label.len() as f32 - 1.) * 0.5;
            for stroke in text.split_whitespace() {
                let pos = |digit: u8| {
                    let k = (digit as char).to_digit(16).unwrap();
                    at + v(
                        face * (x * 0.81 + ((k % 3) as f32 - 1.) * 0.264),
                        0.5 - (k / 3) as f32 * 0.25,
                        0.,
                    ) * h
                };
                for pair in stroke.as_bytes().windows(2) {
                    m.beam(pos(pair[0]), pos(pair[1]), h * 0.092, ink);
                }
            }
        }
    }
}

use mill::*;

const INK: u32 = 0x132e37 | Model::CERAMIC;
const ZINC: u32 = 0x647984 | Model::MACHINED;

pub(super) fn build(up: bool, light: u32) -> Vec<(Group, Mesh)> {
    let mut body = Model::default();
    let mut bolt = Model::default();
    let mut rotor = Model::default();
    let mut trigger = Model::default();
    let mut mag = Model::default();
    let mut catch = Model::default();
    let enamel = if up { BONE } else { 0x197b83 | Model::CERAMIC };
    let edge = if up { BRASS } else { NICKEL };

    // The cassette sits down in the trough between two raised cheek rails.
    shell(
        &mut body,
        &[
            (-492., -63., 2., 14.),
            (-480., -74., 12., 22.),
            (-444., -63., 14., 25.),
            (-389., -36., 14., 25.),
            (-323., -36., 14., 25.),
            (-290., -35., 14., 25.),
            (-251., -31., 14., 24.),
            (-180., -26., 20., 23.),
            (-136., -23., 19., 19.),
        ],
        11.,
        INK,
    );
    shell(
        &mut body,
        &[
            (-489., -17., 24., 16.),
            (-481., -25., 33., 23.),
            (-466., -29., 33., 24.),
            (-459., -28., 29., 22.),
        ],
        8.,
        enamel,
    );
    vertical(
        &mut body,
        v(-490., 23., 0.),
        &[
            (0., -11., 6., 16.),
            (9., -16., 10., 24.),
            (94., -18., 9., 23.),
            (103., -14., 5., 20.),
        ],
        8.,
        RUBBER,
    );
    for i in 0..11 {
        plate(
            &mut body,
            v(-506. - i as f32 * 0.2, 8. - i as f32 * 7.5, 0.),
            v(3., 3.5, 34.),
            1.,
            ZINC,
        );
    }
    for s in [-1., 1.] {
        let side = Vec3::Z * s;
        sweep(
            &mut body,
            side * 24.,
            Quat::IDENTITY,
            &[
                (-480., -51., 8., 1.8),
                (-463., -48., 18., 4.),
                (-409., -29., 19., 4.),
                (-349., -28., 19., 4.),
                (-318., -27., 18., 4.),
                (-281., -22., 19., 4.),
                (-245., -18., 18., 4.),
                (-219., -14., -1., 3.),
            ],
            2.8,
            enamel,
        );
        line(
            &mut body,
            &[
                v(-473., -41., s * 28.),
                v(-415., -20., s * 28.),
                v(-370., -19., s * 28.),
                v(-310., -19., s * 28.),
                v(-255., -11., s * 28.),
            ],
            1.7,
            edge,
        );
        for i in 0..6 {
            let x = -448. + i as f32 * 10.;
            body.beam(v(x, -13., s * 28.), v(x + 8., 9., s * 28.), 4.4, INK);
        }
        for x in [-460., -368., -296., -270.] {
            screw(&mut body, v(x, 9., s * 28.), side, 3.15);
        }
        stamp(
            &mut body,
            v(-317., -6., s * 28.2),
            s,
            6.1,
            if up { "WHITEWATER" } else { "RIPTIDE" },
            INK,
        );
        // Cast alloy paddle and raised thumb ribs. Its centre pin stays
        // fixed while the release rocks out from beneath the cassette.
        let pin = v(-351., 8., s * 29.);
        rod(&mut body, pin - side * 4., pin + side * 4., 6., 12, BLUED);
        catch.beam(pin, pin + v(-16., -15., 0.), 5., edge);
        plate(
            &mut catch,
            pin + v(-15., -15., s * 2.),
            v(15., 11., 6.),
            3.,
            INK,
        );
        for i in -1..=1 {
            catch.panel(
                pin + v(-15., -15. + i as f32 * 3., s * 5.),
                v(11., 1., 1.4),
                ZINC,
            );
        }
        screw(&mut catch, pin + side * 4., side, 3.9);
    }

    // Port split into stationary cheeks and a reciprocating breech. A
    // scalloped charging ear is visible through the slot from either side.
    shell(
        &mut body,
        &[
            (-244., 12., 27., 20.),
            (-236., 12., 35., 24.),
            (-211., 12., 35., 24.),
            (-188., 11., 27., 22.),
            (-159., 10., 25., 21.),
            (-153., 8., 21., 20.),
        ],
        6.,
        enamel,
    );
    for s in [-1., 1.] {
        let side = Vec3::Z * s;
        plate(
            &mut body,
            v(-216., 2., s * 23.),
            v(105., 21., 5.5),
            3.,
            RUBBER,
        );
        plate(&mut bolt, v(-205., 2., s * 26.), v(75., 13., 4.), 2., ZINC);
        for i in 0..8 {
            bolt.panel(
                v(-230. + i as f32 * 5., 2., s * 28.),
                v(2.4, 10., 1.2),
                BLUED,
            );
        }
        let pull = v(-223., 2., s * 28.);
        rod(&mut bolt, pull, pull + side * 7., 4., 12, edge);
        plate(&mut bolt, pull + side * 9., v(29., 12., 6.), 2.5, BLUED);
        bolt.panel(pull + side * 12., v(20., 1.8, 0.8), light);
        screw(&mut body, v(-225., 22., s * 24.), side, 3.);
        screw(&mut body, v(-192., 18., s * 22.), side, 2.2);
    }
    // Raked rubber palm piece and the forward hand stop form a continuous
    // open fin. Leave the hooked trigger clear for the operator's finger.
    vertical(
        &mut body,
        v(-307., -24., 0.),
        &[
            (0., -21., 23., 15.),
            (24., -14., 21., 17.),
            (53., -21., 13., 18.),
            (77., -28., 9., 17.),
            (100., -39., 7., 16.),
            (106., -35., 6., 14.),
        ],
        11.,
        RUBBER,
    );
    shell(
        &mut body,
        &[
            (-340., -132., -120., 12.),
            (-332., -136., -120., 16.),
            (-289., -130., -117., 14.),
            (-240., -104., -91., 10.),
            (-202., -65., -51., 10.),
            (-189., -34., -19., 11.),
            (-178., -26., -12., 9.),
        ],
        5.,
        enamel,
    );
    for s in [-1., 1.] {
        let p = |i: f32| v(-302. - i * 2.4, -50. - i * 6., s * 16.6);
        for i in 0..10 {
            body.beam(
                p(i as f32) + v(-7., -1.7, 0.),
                p(i as f32) + v(7., 2., 0.),
                1.95,
                INK,
            );
        }
    }
    line(
        &mut body,
        &[
            v(-298., -73., 0.),
            v(-248., -73., 0.),
            v(-237., -65., 0.),
            v(-229., -29., 0.),
        ],
        4.,
        ZINC,
    );
    vertical(
        &mut trigger,
        v(-276., -31., 0.),
        &[
            (-5., -5., 8., 4.),
            (10., -6., 4., 5.),
            (22., -2., 4.5, 5.),
            (30., 5., 10., 4.),
            (32., 9., 12., 3.),
        ],
        2.,
        BRASS,
    );
    // A wraparound fore pad terminates before the turbine race.
    shell(
        &mut body,
        &[
            (-180., -34., 18., 18.),
            (-167., -43., 19., 22.),
            (-111., -42., 20., 21.),
            (-88., -48., 22., 22.),
            (-82., -47., 22., 21.),
            (-78., -22., 18., 17.),
        ],
        15.,
        RUBBER,
    );
    for s in [-1., 1.] {
        for i in 0..9 {
            let x = -164. + i as f32 * 8.6;
            body.beam(v(x, -28., s * 20.8), v(x + 6., 4., s * 21.4), 3.9, INK);
        }
        line(
            &mut body,
            &[
                v(-171., 14., s * 16.),
                v(-154., 16., s * 17.),
                v(-93., 16., s * 18.),
                v(-77., 9., s * 16.),
            ],
            3.,
            edge,
        );
    }
    turbine(&mut body, &mut rotor, enamel, edge, light, up);
    cassette(&mut mag, edge, light, up);
    sights(&mut body, edge, light);
    vec![
        (Group::Body, body.build()),
        (Group::Bolt, bolt.build()),
        (Group::Magazine, mag.build()),
        (Group::Trigger, trigger.build()),
        (Group::Rotor, rotor.build()),
        (Group::Catch, catch.build()),
    ]
}

fn turbine(m: &mut Model, rotor: &mut Model, enamel: u32, edge: u32, light: u32, up: bool) {
    sleeve(m, -95., 60., 13., 5.3, BLUED);
    sleeve(m, -88., -72., 24., 12., ZINC);
    sleeve(m, -75., -71., 25., 21., edge);
    sleeve(rotor, -71., -43., 19., 13.4, INK);
    sleeve(rotor, -68., -66., 20., 18., light);
    sleeve(rotor, -47., -44., 20., 18., edge);
    for i in 0..12 {
        let q = Quat::from_rotation_x(i as f32 * TAU / 12.);
        let axis = q * Quat::from_rotation_y(0.30);
        rotor.add(
            Cuboid::new(25., 5., 2.7).into(),
            q * v(-57., 20.8, 0.),
            axis,
            if i % 4 == 0 { light } else { edge },
        );
    }
    sleeve(m, -42., 33., 22., 12., enamel);
    for x in [-41., -27., -13., 1., 15., 29.] {
        sleeve(m, x, x + 3.6, 24., 21., ZINC);
    }
    sleeve(m, 33., 38., 21., 13., light);
    sleeve(m, 38., 58., 19., 12., BLUED);
    sleeve(m, 53., 63., 21., 8., edge);
    sleeve(m, 60., 62.8, 8.1, 5.4, RUBBER);
    for i in 0..10 {
        let q = Quat::from_rotation_x(i as f32 * TAU / 10.);
        m.add(
            Cuboid::new(13., 2.3, 4.5).into(),
            q * v(45., 18.7, 0.),
            q,
            RUBBER,
        );
    }
    // The torpedo-shaped bypass pods are recessed into the pressure jacket.
    for s in [-1., 1.] {
        let z = 26. * s;
        sweep(
            m,
            Vec3::Z * z,
            Quat::IDENTITY,
            &[
                (-40., -7., 7., 5.),
                (-33., -12., 12., 11.),
                (12., -13., 13., 11.),
                (29., -8., 8., 7.),
                (36., -4., 4., 4.),
            ],
            11.,
            enamel,
        );
        for i in 0..5 {
            let x = -27. + i as f32 * 8.;
            m.beam(v(x, -6., z + s * 10.), v(x + 4., 5., z + s * 10.), 2.7, INK);
        }
        line(
            m,
            &[
                v(-72., 7., s * 21.),
                v(-63., 9., z),
                v(-36., 9., z),
                v(-24., 9., z),
            ],
            2.5,
            edge,
        );
        if up {
            line(
                m,
                &[
                    v(-72., -6., s * 22.),
                    v(-56., -17., z),
                    v(0., -17., z),
                    v(20., -8., z),
                ],
                3.3,
                BRASS,
            );
            line(
                m,
                &[
                    v(-32., 11., z),
                    v(-11., 19., z),
                    v(12., 15., z),
                    v(24., 6., z),
                ],
                2.6,
                light,
            );
        }
    }
}

fn cassette(m: &mut Model, edge: u32, light: u32, up: bool) {
    shell(
        m,
        &[
            (-455., 15., 29., 13.),
            (-451., 12., 34., 19.),
            (-438., 12., 35., 20.),
            (-275., 12., 35., 20.),
            (-252., 13., 33., 19.),
            (-247., 14., 30., 15.),
        ],
        5.,
        BLUED,
    );
    let count = if up { 18 } else { 12 };
    let pitch = 156. / count as f32;
    for i in 0..count {
        let x = -428. + i as f32 * pitch;
        let tip = if i % 2 == 0 { 1. } else { -1. };
        rod(
            m,
            v(x, 34., -13. * tip),
            v(x, 34., 6. * tip),
            pitch * 0.36,
            10,
            BRASS,
        );
        rod(
            m,
            v(x, 34., 6. * tip),
            v(x, 34., 12. * tip),
            pitch * 0.31,
            10,
            edge,
        );
    }
    for s in [-1., 1.] {
        plate(m, v(-354., 34., s * 16.), v(172., 9., 6.), 2.9, INK);
        plate(m, v(-354., 37., s * 16.), v(158., 2.8, 2.), 1., light);
    }
    for x in [-444., -266.] {
        plate(m, v(x, 30., 0.), v(14., 20., 41.), 5., ZINC);
        for z in [-13., 13.] {
            screw(m, v(x, 40., z), Vec3::Y, 2.4);
        }
    }
    if up {
        for x in [-405., -348., -291.] {
            plate(m, v(x, 37., 0.), v(6., 8., 39.), 2.3, edge);
        }
    }
}

fn sights(m: &mut Model, edge: u32, light: u32) {
    // Wide peep leaves the energy bead on the front blade visible at 55 mm.
    plate(m, v(-226., 35., 0.), v(18., 10., 39.), 4., BLUED);
    for s in [-1., 1.] {
        m.beam(v(-226., 37., s * 12.), v(-226., 52., s * 11.), 5., BLUED);
        screw(m, v(-236., 36., s * 12.), Vec3::NEG_X, 2.);
        m.beam(v(-21., 19., s * 9.), v(-21., 56., s * 12.), 3., BLUED);
        rod(
            m,
            v(-231., 54., s * 12.),
            v(-230., 54., s * 12.),
            1.5,
            10,
            light,
        );
    }
    let center = v(-226., 55., 0.);
    m.add(
        winding(10.8, 2.05, center),
        Vec3::ZERO,
        Quat::IDENTITY,
        BLUED,
    );
    m.add(
        winding(10.5, 0.65, center - Vec3::X * 2.),
        Vec3::ZERO,
        Quat::IDENTITY,
        edge,
    );
    plate(m, v(-21., 33., 0.), v(9., 22., 10.), 3., INK);
    m.panel(v(-21., 48.5, 0.), v(4., 12., 2.), ZINC);
    rod(m, v(-24., 55., 0.), v(-19., 55., 0.), 1.45, 12, light);
}
