//! Corona. A ceramic flare projector built around a six-lobed solar cell.
//! The upgrade swaps in a twelve-cell flywheel and a split gold concentrator.
use super::foundry::{bell, cheek, pin, trim};
use super::*;

const EBONY: u32 = Model::CERAMIC | 0x201720;
const COPPER: u32 = Model::MACHINED | 0xcf693e;
const INK: u32 = Model::MACHINED | 0x232733;
const WINE: u32 = Model::CERAMIC | 0x85291f;

pub(super) fn build(up: bool, light: u32) -> Vec<(Group, Mesh)> {
    let metal = if up { BRASS } else { COPPER };
    let enamel = if up { BONE } else { WINE };
    let mut frame = Model::default();
    // The two yokes leave the entire chamber open for the side swing.
    cheek(
        &mut frame,
        0.,
        33.,
        3.,
        &[
            (-318., -17.),
            (-311., 6.),
            (-299., 13.),
            (-265., 13.),
            (-258., 6.),
            (-258., -48.),
            (-289., -55.),
            (-310., -43.),
        ],
        INK,
    );
    cheek(
        &mut frame,
        0.,
        22.,
        1.8,
        &[
            (-304., 11.),
            (-284., 16.),
            (-98., 16.),
            (-63., 11.),
            (-75., 7.),
            (-289., 7.),
        ],
        BLUED,
    );
    cheek(
        &mut frame,
        0.,
        24.,
        2.5,
        &[
            (-293., -50.),
            (-267., -45.),
            (-105., -45.),
            (-94., -50.),
            (-121., -57.),
            (-273., -57.),
        ],
        INK,
    );
    cheek(
        &mut frame,
        0.,
        32.,
        2.2,
        &[
            (-192., 8.),
            (-160., 12.),
            (-125., 6.),
            (-127., -26.),
            (-145., -48.),
            (-192., -48.),
        ],
        enamel,
    );
    // The ejector has a fluted guide rod and a knurled stop below the lens.
    let rod = |x| Vec3::new(x, -32., 0.);
    frame.tube(rod(-185.), rod(-31.), 4., NICKEL);
    frame.tube(rod(-113.), rod(-62.), 7., EBONY);
    for i in 0..7 {
        let x = -110. + i as f32 * 7.5;
        frame.tube(rod(x), rod(x + 2.5), 7.75, metal);
    }
    frame.tube(rod(-41.), rod(-27.), 8.7, metal);
    frame.tube(rod(-34.), rod(-31.), 9., light);
    // Raised grip backstrap and a flared heel follow the trigger hand.
    cheek(
        &mut frame,
        0.,
        28.,
        3.,
        &[
            (-352., -138.),
            (-367., -129.),
            (-356., -92.),
            (-323., -33.),
            (-295., -30.),
            (-290., -65.),
            (-307., -122.),
            (-316., -136.),
        ],
        INK,
    );
    cheek(
        &mut frame,
        0.,
        36.,
        2.4,
        &[
            (-367., -123.),
            (-310., -125.),
            (-307., -134.),
            (-316., -142.),
            (-364., -139.),
            (-371., -132.),
        ],
        metal,
    );
    for side in [-1., 1.] {
        let face = |x, y, z| Vec3::new(x, y, z * side);
        cheek(
            &mut frame,
            side * 14.,
            7.,
            2.2,
            &[
                (-360., -121.),
                (-324., -49.),
                (-305., -49.),
                (-301., -64.),
                (-318., -118.),
                (-325., -124.),
                (-354., -124.),
            ],
            if up { WINE } else { EBONY },
        );
        // Arced ribs turn into the pommel. The inlaid sun also serves as
        // the retaining screw for the insulated grip panels.
        for i in 0..7 {
            let d = i as f32;
            let y = -83. - d * 5.5;
            trim(
                &mut frame,
                &[
                    face(-338. - 2.85 * d, y, 17.45),
                    face(-329. - 2.25 * d, y - 2., 17.8),
                    face(-312. - 1.95 * d, y + 0.4, 17.45),
                ],
                1.04,
                BLUED,
            );
        }
        let p = face(-320., -66., 17.8);
        for i in 0..12 {
            let d = Quat::from_rotation_z(i as f32 * TAU / 12.) * Vec3::Y;
            frame.beam(
                p + 6. * d,
                p + if i % 2 == 0 { 10. } else { 8. } * d,
                1.3,
                metal,
            );
        }
        frame.tube(p, p + side * Vec3::Z * 1.2, 6., metal);
        frame.tube(p, p + side * Vec3::Z * 1.5, 4.1, light);
        cheek(
            &mut frame,
            side * 16.4,
            3.2,
            1.,
            &[
                (-310., -14.),
                (-297., 1.),
                (-268., 1.),
                (-264., -5.),
                (-268., -38.),
                (-283., -46.),
                (-307., -43.),
            ],
            enamel,
        );
        for (x, y) in [(-297., -12.), (-277., -33.), (-178., -37.), (-141., 0.)] {
            pin(
                &mut frame,
                face(x, y, if x < -200. { 18. } else { 16. }),
                Vec3::Z * side,
                3.4,
                NICKEL,
            );
        }
        trim(
            &mut frame,
            &[
                face(-307., -22., 18.),
                face(-295., -18., 18.),
                face(-270., -18., 18.),
            ],
            1.45,
            metal,
        );
        trim(
            &mut frame,
            &[
                face(-185., -36., 16.),
                face(-159., -36., 16.),
                face(-140., -14., 16.),
                face(-140., -8., 16.),
            ],
            1.5,
            metal,
        );
        // Coolant loop under the barrel, split into two parallel edges.
        trim(
            &mut frame,
            &[
                face(-160., -23., 14.),
                face(-139., -23., 15.),
                face(-114., -18., 15.),
                face(-65., -18., 15.),
                face(-47., -22., 12.),
                face(-42., -28., 5.),
            ],
            2.6,
            metal,
        );
        frame.panel(face(-204., 11.8, 11.), Vec3::new(151., 2.2, 1.4), metal);
        // Open rear notch. Keep the centre above Y=16 entirely clear.
        frame.panel(face(-282., 18.7, 7.), Vec3::new(16., 6.6, 5.8), INK);
        frame.tube(face(-290.4, 19.6, 6.2), face(-289., 19.6, 6.2), 1.15, light);
    }
    trim(
        &mut frame,
        &[
            Vec3::new(-300., -74., 0.),
            Vec3::new(-287., -82., 0.),
            Vec3::new(-267., -83., 0.),
            Vec3::new(-248., -76., 0.),
            Vec3::new(-241., -64., 0.),
            Vec3::new(-241., -52., 0.),
        ],
        3.6,
        metal,
    );
    frame.panel(Vec3::new(-90., 18.4, 0.), Vec3::new(16., 7.2, 3.6), INK);
    frame.panel(Vec3::new(-98.25, 20.4, 0.), Vec3::new(0.8, 3.2, 1.7), light);

    let mut trigger = Model::default();
    trim(
        &mut trigger,
        &[
            Vec3::new(-286., -47., 0.),
            Vec3::new(-286., -63., 0.),
            Vec3::new(-282., -70., 0.),
            Vec3::new(-273., -74., 0.),
        ],
        3.4,
        NICKEL,
    );
    let mut hammer = Model::default();
    cheek(
        &mut hammer,
        0.,
        10.,
        1.4,
        &[
            (-298., -17.),
            (-303., -21.),
            (-324., -4.),
            (-329., 5.),
            (-319., 5.),
            (-300., -8.),
        ],
        metal,
    );
    hammer.panel(Vec3::new(-326., 4., 0.), Vec3::new(18., 4., 15.), INK);
    for x in [-332., -328., -324., -320.] {
        hammer.panel(Vec3::new(x, 6.4, 0.), Vec3::new(1.8, 1., 13.), NICKEL);
    }
    vec![
        (Group::Body, frame.build()),
        (Group::Trigger, trigger.build()),
        (Group::Hammer, hammer.build()),
        (Group::Cylinder, drum(up, metal, light)),
        (Group::Barrel, concentrator(up, metal, enamel, light)),
    ]
}

fn drum(up: bool, metal: u32, light: u32) -> Mesh {
    let mut m = Model::default();
    let axis = |x| Vec3::new(x, -19., 0.);
    m.tube(axis(-256.), axis(-194.), 13.8, INK);
    for x in [-256., -201.] {
        m.tube(axis(x), axis(x + 7.), 25., metal);
        m.tube(axis(x + 2.), axis(x + 4.), 25.25, INK);
    }
    // Distinct live chambers are visible past the frame during ejection.
    let count = if up { 12 } else { 6 };
    let r = if up { 4.65 } else { 7. };
    for n in 0..count {
        let rot = Quat::from_rotation_x(n as f32 * TAU / count as f32);
        let at = |x, radial| axis(x) + rot * Vec3::Y * radial;
        m.tube(at(-254., 19.), at(-196., 19.), r, BLUED);
        m.tube(at(-240., 19.), at(-210., 19.), r + 0.18, light);
        for x in [-246., -240., -213., -207.] {
            m.tube(at(x, 19.), at(x + 2.4, 19.), r + 0.2, metal);
        }
        m.tube(at(-257., 19.), at(-255., 19.), r - 0.7, BRASS);
        m.tube(at(-257.5, 19.), at(-257., 19.), r * 0.42, light);
        m.tube(at(-195., 19.), at(-193., 19.), r * 0.77, EBONY);
        let rib = Cuboid::new(49., 2., if up { 2. } else { 4. });
        m.add(rib.into(), at(-225., 19. + r), rot, metal);
    }
    m.build()
}

fn concentrator(up: bool, metal: u32, enamel: u32, light: u32) -> Mesh {
    let mut m = Model::default();
    sleeve(&mut m, -167., 83., 11.5, 6., INK);
    sleeve(&mut m, -129., -46., 14.2, 11., enamel);
    sleeve(&mut m, -57., -43., 15.6, 11., metal);
    sleeve(&mut m, -40., 51., 12.8, 11., light);
    for i in 0..8 {
        let x = -35. + i as f32 * 10.;
        sleeve(
            &mut m,
            x,
            x + 4.2,
            if up { 15.5 } else { 14.5 },
            12.,
            if i % 2 == 0 { metal } else { BLUED },
        );
    }
    // Petals taper out around the solar arc. Their negative space exposes
    // the filament and keeps the front post visible during ADS.
    for i in 0..8 {
        let (s, c) = (TAU * (i as f32 + 0.5) / 8.).sin_cos();
        let axis = Vec3::new(0., c, s);
        let route = |x, distance| Vec3::X * x + axis * distance;
        let radius = if up { 24. } else { 20. };
        trim(
            &mut m,
            &[
                route(-54., 14.),
                route(-31., 17.),
                route(17., 17.),
                route(45., radius),
                route(63., radius),
                route(79., 14.),
            ],
            2.2,
            metal,
        );
        if up {
            trim(
                &mut m,
                &[
                    route(-24., 19.),
                    route(16., 19.),
                    route(44., radius + 2.),
                    route(60., radius + 2.),
                ],
                0.9,
                light,
            );
        }
    }
    bell(
        &mut m,
        &[
            (43., 0., 11.),
            (43., 0., 16.),
            (49., 0., 18.),
            (55., 0., 16.),
            (62., 0., 13.),
            (80., 0., 13.),
            (85., 0., 16.),
            (89., 0., 15.),
            (89., 0., 8.),
            (84., 0., 6.),
            (80., 0., 6.),
            (80., 0., 11.),
            (43., 0., 11.),
        ],
        metal,
    );
    sleeve(&mut m, 67., 73., 13.5, 12., light);
    if up {
        sleeve(&mut m, 45., 49., 20., 16., enamel);
        sleeve(&mut m, 49., 51., 20., 16., light);
    }
    m.build()
}
