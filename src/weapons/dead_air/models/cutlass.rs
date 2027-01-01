//! Cutlass / Broadside. A flared bow, ceramic pressure hull and a captive
//! twin-feed shoe. The entire assembly is drawn in the flash joint's frame.
use super::*;
use fittings::*;

pub(super) fn build(up: bool, light: u32) -> Vec<(Group, Mesh)> {
    let paint = if up { 0xe2cc9b } else { 0xc74823 } | Model::CERAMIC;
    let trim = if up { BRASS } else { NICKEL };
    let mut body = Model::default();
    stock(&mut body, paint, trim, light);
    receiver(&mut body, paint, trim, light, up);
    bow(&mut body, paint, trim, light, up);
    vec![
        (Group::Body, body.build()),
        (Group::Pump, foregrip(paint, trim, light, up)),
        (Group::Bolt, breech(trim, light)),
        (Group::Trigger, trigger(trim)),
        (Group::Catch, gate(trim)),
        (Group::Cell, shell(up)),
    ]
}

fn stock(m: &mut Model, paint: u32, trim: u32, light: u32) {
    let p = Vec3::new;
    // Skeleton stock. The gap between the comb and heel stays open.
    hull(
        m,
        &[
            (-864., -49., 50., 18., 6.),
            (-856., -49., 56., 22., 7.),
            (-844., -49., 56., 22., 7.),
            (-840., -49., 53., 19., 6.),
        ],
        0.,
        RUBBER,
    );
    hull(
        m,
        &[
            (-844., -48., 52., 19., 5.),
            (-835., -48., 51., 20., 5.),
            (-816., -40., 39., 14., 5.),
        ],
        0.,
        paint,
    );
    hull(
        m,
        &[
            (-833., -17., 22., 18., 6.),
            (-804., -11., 23., 23., 7.),
            (-714., -8., 20., 21., 6.),
            (-646., -8., 18., 18., 5.),
        ],
        0.,
        DARK,
    );
    hull(
        m,
        &[
            (-824., 0., 5., 18., 4.),
            (-788., 9., 11., 22., 7.),
            (-723., 9., 10., 21., 6.),
            (-690., 2., 5., 18., 3.),
        ],
        0.,
        RUBBER,
    );
    for s in [-1., 1.] {
        let z = s * 13.;
        m.beam(p(-835., -89., z), p(-680., -30., z), 12., BLUED);
        m.beam(
            p(-827., -84., z + s * 6.),
            p(-704., -36., z + s * 6.),
            2.4,
            trim,
        );
        for i in 0..10 {
            let y = -92. + i as f32 * 9.5;
            m.beam(p(-861., y, 20.8 * s), p(-845., y + 5., 22. * s), 2.1, DARK);
        }
        plate(
            m,
            &[
                (-818., -17.),
                (-790., -25.),
                (-718., -19.),
                (-701., -6.),
                (-795., -4.),
            ],
            s * 21.6,
            4.,
            1.,
            trim,
        );
        for i in 0..6 {
            let x = -784. + 11. * i as f32;
            m.beam(
                p(x, -17., s * 23.8),
                p(x + 5., -9., s * 23.8),
                3.6,
                if i < 5 { DARK } else { light },
            );
        }
        socket(m, -804., -13., s * 23.4, 3.6);
        socket(m, -831., -76., s * 17., 4.);
    }
    // Raked pommel, overlapping thumb plates and captive checkering.
    plate(
        m,
        &[
            (-713., -131.),
            (-678., -137.),
            (-642., -41.),
            (-661., -23.),
            (-689., -37.),
            (-718., -114.),
        ],
        0.,
        38.,
        5.,
        DARK,
    );
    plate(
        m,
        &[
            (-720., -138.),
            (-669., -143.),
            (-671., -132.),
            (-714., -126.),
        ],
        0.,
        43.,
        2.,
        trim,
    );
    for s in [-1., 1.] {
        plate(
            m,
            &[
                (-709., -119.),
                (-681., -122.),
                (-653., -46.),
                (-664., -38.),
                (-683., -44.),
            ],
            19. * s,
            5.,
            1.8,
            RUBBER,
        );
        for i in 0..8 {
            let c = p(-696. + i as f32 * 3., -112. + i as f32 * 8.25, 21.8 * s);
            m.beam(c + p(-7., -3., 0.), c + p(10., 5., 0.), 2.6, BLUED);
        }
        socket(m, -694., -123., 19.3 * s, 3.5);
    }
    m.beam(p(-651., -81., 0.), p(-594., -77., 0.), 7., BLUED);
    m.beam(p(-595., -77., 0.), p(-574., -42., 0.), 8., BLUED);
    m.beam(p(-648., -79., -4.), p(-596., -75., -4.), 1.6, trim);
}

fn receiver(m: &mut Model, paint: u32, trim: u32, light: u32, up: bool) {
    let p = Vec3::new;
    // The firing block travels through the horizontal opening, the shell
    // carrier through the open underside. Neither is painted on the hull.
    hull(
        m,
        &[
            (-718., -8., 19., 20., 6.),
            (-675., -10., 35., 29., 9.),
            (-604., -8., 37., 29., 8.),
            (-593., -4., 29., 25., 5.),
        ],
        0.,
        paint,
    );
    hull(
        m,
        &[
            (-615., 19., 8., 25., 4.),
            (-593., 21., 9., 29., 5.),
            (-425., 21., 9., 29., 5.),
            (-384., 17., 6., 21., 4.),
        ],
        0.,
        BLUED,
    );
    hull(
        m,
        &[
            (-430., -5., 24., 24., 6.),
            (-414., -7., 33., 30., 8.),
            (-397., -7., 33., 30., 8.),
            (-372., -9., 23., 23., 7.),
        ],
        0.,
        paint,
    );
    for s in [-1., 1.] {
        let z = 26. * s;
        plate(
            m,
            &[
                (-608., -43.),
                (-567., -50.),
                (-431., -41.),
                (-405., -15.),
                (-590., -15.),
            ],
            z,
            7.,
            2.,
            DARK,
        );
        plate(
            m,
            &[
                (-590., -37.),
                (-563., -43.),
                (-438., -36.),
                (-425., -22.),
                (-577., -22.),
            ],
            z + 4. * s,
            3.,
            0.9,
            paint,
        );
        m.beam(p(-605., 12., z), p(-424., 12., z), 3.5, trim);
        m.beam(p(-588., 27., z), p(-432., 27., z), 2.6, trim);
        for i in 0..7 {
            let x = -554. + i as f32 * 16.;
            let a = p(x, -35. + 0.46 * i as f32, 31.6 * s);
            m.beam(a, a + p(6., 8., 0.), 3.7, DARK);
            m.beam(a + p(1., 1., 0.7 * s), a + p(5., 7., 0.7 * s), 2., light);
        }
        for (x, y) in [
            (-579., -30.),
            (-443., -28.),
            (-411., -11.),
            (-613., 15.),
            (-657., -26.),
        ] {
            socket(m, x, y, s * 29.4, 3.8);
        }
        // The quarter-moon insignia doubles as an illuminated safety.
        let badge = p(-643., 2., 30. * s);
        pin(m, badge, Vec3::Z, 18., 5., 24, DARK);
        pin(m, badge + Vec3::Z * s * 3., Vec3::Z, 14., 2., 24, trim);
        pin(
            m,
            badge + p(2.8, 2.6, 4.1 * s),
            Vec3::Z,
            11.3,
            1.3,
            24,
            DARK,
        );
        m.beam(
            badge + p(-7., -7., 5. * s),
            badge + p(10., 10., 5. * s),
            2.,
            light,
        );
        for i in 0..14 {
            let x = -573. + i as f32 * 10.25;
            m.beam(
                p(x, 17., s * 29.),
                p(x + 4., 24., s * 29.),
                2.8,
                if up && i % 3 == 1 { BRASS } else { RUBBER },
            );
        }
    }
    // Raised, split rear notch. The gap is centred on the bead at y=38.
    hull(
        m,
        &[
            (-642., 26., 3., 12., 2.),
            (-629., 28., 4., 20., 2.),
            (-607., 28., 4., 20., 2.),
        ],
        0.,
        DARK,
    );
    for s in [-1., 1.] {
        let a = p(-627., 35., 11. * s);
        m.panel(a, p(12., 13., 11.), RUBBER);
        pin(m, a + p(-6.4, 2.7, -1.7 * s), Vec3::X, 1.7, 1.3, 14, light);
    }
}

fn bow(m: &mut Model, paint: u32, trim: u32, light: u32, up: bool) {
    let p = Vec3::new;
    sleeve(m, -399., 24., 16., 10.8, DARK);
    sleeve(m, -121., -45., 20.4, 15., BLUED);
    sleeve(m, -34., 43., 21., 11., RUBBER);
    sleeve(m, 30., 51., 23., 11., trim);
    sleeve(m, 23., 27., 22., 18., light);
    for i in 0..8 {
        let x = -371. + i as f32 * 31.;
        sleeve(m, x, x + 6., 18., 15., BLUED);
    }
    for i in 0..6 {
        let x = -103. + i as f32 * 9.;
        sleeve(m, x, x + 4., 22., 20., if i == 3 { light } else { paint });
    }
    // Two visible feed drums under the barrel run through the moving shoe.
    for s in [-1., 1.] {
        let axis = p(0., -30., s * 14.);
        pin(m, axis - 230. * Vec3::X, Vec3::X, 13.2, 332., 22, BLUED);
        for x in [-126., -105., -73.] {
            ring_x(m, axis + Vec3::X * x, 13.4, 1.45, trim);
        }
        pin(m, axis - 63. * Vec3::X, Vec3::X, 12., 9., 20, trim);
        pin(m, axis - 58. * Vec3::X, Vec3::X, 8., 3., 14, RUBBER);
        // Serrated, swept cutter cheeks wrapping the crown.
        plate(
            m,
            &[
                (-113., -18.),
                (26., -40.),
                (51., -32.),
                (21., -7.),
                (-90., 0.),
            ],
            28. * s,
            12.,
            3.,
            paint,
        );
        plate(
            m,
            &[
                (-96., -17.),
                (26., -36.),
                (36., -32.),
                (14., -18.),
                (-78., -10.),
            ],
            34. * s,
            3.,
            1.,
            trim,
        );
        m.beam(p(-89., -16., 36. * s), p(20., -31., 36. * s), 2.5, light);
        for i in 0..6 {
            let x = -70. + i as f32 * 15.;
            let c = p(x, -13. - 1.43 * i as f32, 36. * s);
            m.beam(c, c + p(5., 7., 0.), 3., DARK);
        }
        m.beam(p(-115., -25., 14. * s), p(-97., -14., 27. * s), 13., BLUED);
        m.beam(p(31., -10., 16. * s), p(37., -28., 29. * s), 13., BLUED);
        if up {
            // Broadside gains a second fan of fluted ceramic vanes.
            for i in 0..5 {
                let x = -77. + i as f32 * 22.;
                let z = (27. + i as f32 * 1.75) * s;
                plate(
                    m,
                    &[(x, -17.), (x + 14., -21.), (x + 9., 6.), (x - 12., 16.)],
                    z,
                    8.,
                    1.8,
                    BRASS,
                );
                m.beam(
                    p(x - 6., 10., z + 4. * s),
                    p(x + 7., -12., z + 4. * s),
                    2.,
                    light,
                );
            }
        }
    }
    // Ventilated sight bridge with a small fibre-optic bead.
    m.panel(p(-231., 24., 0.), p(326., 4., 11.), BLUED);
    for i in 0..12 {
        let x = -370. + 25. * i as f32;
        m.beam(p(x, 15., 0.), p(x + 6., 24., 0.), 5.5, DARK);
    }
    plate(
        m,
        &[(-91., 22.), (-50., 20.), (-57., 30.), (-74., 34.)],
        0.,
        13.,
        2.,
        DARK,
    );
    for s in [-1., 1.] {
        m.beam(p(-67., 25., s * 7.), p(-67., 44., s * 13.), 4., trim);
    }
    m.panel(p(-67., 33., 0.), p(11., 7., 3.4), DARK);
    pin(m, p(-67., 38., 0.), Vec3::X, 1.48, 13., 16, light);
}

fn foregrip(paint: u32, trim: u32, light: u32, up: bool) -> Mesh {
    let mut m = Model::default();
    let p = Vec3::new;
    hull(
        &mut m,
        &[
            (-315., -45., 19., 30., 8.),
            (-298., -42., 27., 38., 12.),
            (-183., -42., 27., 38., 12.),
            (-158., -37., 21., 34., 8.),
        ],
        0.,
        RUBBER,
    );
    for s in [-1., 1.] {
        let z = 33. * s;
        m.beam(p(-489., -18., z), p(-286., -18., z), 6., trim);
        plate(
            &mut m,
            &[
                (-319., -42.),
                (-300., -63.),
                (-179., -63.),
                (-154., -31.),
                (-168., -8.),
                (-286., -8.),
            ],
            z,
            11.,
            3.,
            paint,
        );
        for i in 0..10 {
            let x = -288. + 11.8 * i as f32;
            let c = p(x, -39., 38. * s);
            m.beam(c + p(-7., -18., 0.), c + p(6., 14., 0.), 6., DARK);
            m.beam(
                c + p(-6., -17., 3. * s),
                c + p(6., 12., 3. * s),
                2.1,
                if up { BRASS } else { BLUED },
            );
            if s > 0. {
                m.beam(p(x - 7., -68., 23.), p(x - 7., -68., -23.), 3.5, BLUED);
            }
        }
        m.beam(p(-287., -15., 39. * s), p(-173., -15., 39. * s), 3., trim);
        m.beam(
            p(-284., -14., 40.7 * s),
            p(-176., -14., 40.7 * s),
            1.5,
            light,
        );
        socket(&mut m, -302., -39., 38. * s, 4.);
        socket(&mut m, -166., -32., 38. * s, 4.);
    }
    m.build()
}

fn breech(trim: u32, light: u32) -> Mesh {
    let mut m = Model::default();
    let p = Vec3::new;
    hull(
        &mut m,
        &[
            (-548., -2., 9., 21., 4.),
            (-527., -2., 13., 27., 4.),
            (-427., -2., 13., 27., 4.),
            (-420., -2., 10., 23., 3.),
        ],
        0.,
        trim,
    );
    for s in [-1., 1.] {
        for i in 0..6 {
            let x = -514. + i as f32 * 5.6;
            m.beam(p(x, -10., 27. * s), p(x + 6., 7., 27. * s), 2.6, DARK);
        }
        m.panel(p(-454., -2., 27. * s), p(38., 7., 3.), BLUED);
        m.panel(p(-451., -2., 29. * s), p(18., 2., 1.5), light);
    }
    pin(&mut m, p(-518., -2., 35.), Vec3::Z, 5., 18., 16, DARK);
    pin(&mut m, p(-518., -2., 46.), Vec3::Z, 8., 6., 16, trim);
    m.build()
}

fn trigger(trim: u32) -> Mesh {
    let mut m = Model::default();
    m.beam(
        Vec3::new(-624., -41., 0.),
        Vec3::new(-631., -58., 0.),
        7.,
        DARK,
    );
    m.beam(
        Vec3::new(-631., -58., 0.),
        Vec3::new(-623., -70., 0.),
        6.5,
        trim,
    );
    m.build()
}

fn gate(trim: u32) -> Mesh {
    let mut m = Model::default();
    pin(
        &mut m,
        Vec3::new(-555., -41., 0.),
        Vec3::Z,
        4.5,
        53.,
        16,
        trim,
    );
    for z in [-11., 11.] {
        m.beam(
            Vec3::new(-555., -41., z),
            Vec3::new(-476., -39., z),
            5.,
            trim,
        );
    }
    m.build()
}

fn shell(up: bool) -> Mesh {
    let mut m = Model::default();
    let center = Vec3::new(-516., -44., 0.);
    pin(
        &mut m,
        center,
        Vec3::X,
        9.5,
        60.,
        22,
        if up {
            RUBBER
        } else {
            0xb8321d | Model::CERAMIC
        },
    );
    for (x, r, w, c) in [
        (-26., 9.9, 12., BRASS),
        (-33., 10.6, 2., BRASS),
        (-34., 3.4, 1., NICKEL),
        (29., 8.6, 3., DARK),
    ] {
        pin(&mut m, center + Vec3::X * x, Vec3::X, r, w, 22, c);
    }
    m.build()
}

// Both maritime pieces use the same fabrication techniques. Keep sharp
// shoulders and bevels as actual surfaces so they catch moving highlights.
pub(super) mod fittings {
    use super::*;
    use bevy::{
        asset::RenderAssetUsages,
        mesh::{Indices, PrimitiveTopology},
    };

    pub(in super::super) const DARK: u32 = 0x1c2933 | Model::MACHINED;
    pub(in super::super) const COPPER: u32 = 0xb86944 | Model::MACHINED;

    #[derive(Default)]
    struct Skin {
        vertices: Vec<[f32; 3]>,
        normals: Vec<[f32; 3]>,
        uv: Vec<[f32; 2]>,
        indices: Vec<u32>,
    }

    impl Skin {
        fn face(&mut self, points: &[Vec3]) {
            let normal = (points[1] - points[0])
                .cross(points[2] - points[0])
                .normalize();
            let index = self.vertices.len() as u32;
            let u = (points[1] - points[0]).normalize();
            let v = normal.cross(u);
            let project = |p: Vec3| Vec2::new(u.dot(p - points[0]), v.dot(p - points[0]));
            let lo = points
                .iter()
                .map(|&p| project(p))
                .fold(Vec2::ZERO, Vec2::min);
            let hi = points
                .iter()
                .map(|&p| project(p))
                .fold(Vec2::ZERO, Vec2::max);
            for &p in points {
                self.vertices.push(p.to_array());
                self.normals.push(normal.to_array());
                self.uv
                    .push(((project(p) - lo) / (hi - lo).max(Vec2::splat(0.001))).to_array());
            }
            for i in 1..points.len() as u32 - 1 {
                self.indices.extend([index, index + i, index + i + 1]);
            }
        }
        fn join(&mut self, a: &[Vec3], b: &[Vec3]) {
            for i in 0..a.len() {
                let j = (i + 1) % a.len();
                self.face(&[a[i], a[j], b[j], b[i]]);
            }
        }
        fn emit(self, m: &mut Model, color: u32) {
            let mesh = Mesh::new(
                PrimitiveTopology::TriangleList,
                RenderAssetUsages::RENDER_WORLD,
            )
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.vertices)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uv)
            .with_inserted_indices(Indices::U32(self.indices));
            m.add(mesh, Vec3::ZERO, Quat::IDENTITY, color);
        }
    }

    // Convex XY silhouette, inset at both faces by the true edge distance.
    pub(in super::super) fn plate(
        m: &mut Model,
        outline: &[(f32, f32)],
        z: f32,
        depth: f32,
        bevel: f32,
        color: u32,
    ) {
        super::super::foundry::cheek(m, z, depth, bevel, outline, color);
    }

    // Tapered octagonal sections along the bore. Stations are (x, centre Y,
    // half-height, half-width, shoulder cut), in ascending x.
    pub(in super::super) fn hull(
        m: &mut Model,
        sections: &[(f32, f32, f32, f32, f32)],
        z: f32,
        color: u32,
    ) {
        let mut shape = Skin::default();
        let mut previous: Option<[Vec3; 8]> = None;
        for &(x, y, h, w, b) in sections {
            let ring = [
                (h, w - b),
                (h - b, w),
                (-h + b, w),
                (-h, w - b),
                (-h, -w + b),
                (-h + b, -w),
                (h - b, -w),
                (h, -w + b),
            ]
            .map(|(dy, dz)| Vec3::new(x, y + dy, z + dz));
            if let Some(last) = previous.as_ref() {
                shape.join(last, &ring);
            } else {
                let mut cap = ring;
                cap.reverse();
                shape.face(&cap);
            }
            previous = Some(ring);
        }
        shape.face(&previous.unwrap());
        shape.emit(m, color);
    }

    // Smaller radial detail is intentionally lower sided than bore sleeves.
    pub(in super::super) fn pin(
        m: &mut Model,
        center: Vec3,
        axis: Vec3,
        r: f32,
        length: f32,
        n: u32,
        finish: u32,
    ) {
        m.add(
            Cylinder::new(r, length).mesh().resolution(n).build(),
            center,
            Quat::from_rotation_arc(Vec3::Y, axis),
            finish,
        );
    }
    pub(in super::super) fn socket(m: &mut Model, x: f32, y: f32, z: f32, r: f32) {
        let origin = Vec3::new(x, y, z);
        let normal = Vec3::Z * z.signum();
        for (a, b, s, n, c) in [
            (0., 0.6, 1.16, 14, DARK),
            (0.6, 1.25, 0.88, 14, NICKEL),
            (1.25, 1.5, 0.46, 6, RUBBER),
        ] {
            pin(
                m,
                origin + normal * ((a + b) * 0.5),
                normal,
                r * s,
                b - a,
                n,
                c,
            );
        }
    }
    pub(in super::super) fn ring_x(m: &mut Model, p: Vec3, r: f32, width: f32, c: u32) {
        m.add(winding(r, width, p), Vec3::ZERO, Quat::IDENTITY, c);
    }
}
