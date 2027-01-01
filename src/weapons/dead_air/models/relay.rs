//! Relay-9. A shoulder-carried spark-gap transmitter. The two-piece yoke,
//! counterwound copper solenoids and exposed rotary interrupter form the
//! silhouette; no conventional barrel runs through the front cage.
use super::foundry::{cheek, pin, trim};
use super::*;

const COPPER: u32 = Model::MACHINED | 0xbe663e;
const ENAMEL: u32 = Model::CERAMIC | 0x334937;
const EBONY: u32 = Model::CERAMIC | 0x301f1b;
const IVORY: u32 = Model::CERAMIC | 0xe1c99c;
const GRAPHITE: u32 = Model::MACHINED | 0x19212a;
fn p(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}

pub(super) fn build(up: bool, light: u32) -> Vec<(Group, Mesh)> {
    let mut frame = Model::default();
    let mut bolt = Model::default();
    let mut switch = Model::default();
    let mut battery = Model::default();
    let mut wheel = Model::default();
    let mut lever = Model::default();
    let coat = if up {
        Model::CERAMIC | 0x54222b
    } else {
        ENAMEL
    };
    let rim = if up { BRASS } else { NICKEL };

    // Brown phenolic grip and integral backstrap, including the trigger well.
    cheek(
        &mut frame,
        0.,
        54.,
        5.,
        &[
            (-849., -39.),
            (-842., 21.),
            (-795., 34.),
            (-638., 34.),
            (-591., 6.),
            (-609., -42.),
            (-813., -56.),
        ],
        coat,
    );
    cheek(
        &mut frame,
        0.,
        47.,
        5.,
        &[
            (-859., -91.),
            (-858., 22.),
            (-843., 25.),
            (-834., -63.),
            (-843., -96.),
        ],
        RUBBER,
    );
    cheek(
        &mut frame,
        0.,
        36.,
        5.,
        &[(-783., -33.), (-749., -40.), (-785., -159.), (-829., -152.)],
        GRAPHITE,
    );
    for s in [-1., 1.] {
        cheek(
            &mut frame,
            s * 19.,
            6.,
            2.,
            &[(-781., -53.), (-757., -58.), (-789., -149.), (-822., -146.)],
            EBONY,
        );
        for i in 0..13 {
            let y = i as f32 * 5.;
            trim(
                &mut frame,
                &[
                    p(-784. - y * 0.4, -67. - y, s * 22.),
                    p(-765. - y * 0.34, -70. - y, s * 22.),
                ],
                0.86,
                BLUED,
            );
        }
        for (x, y) in [(-775., -62.), (-801., -138.)] {
            pin(&mut frame, p(x, y, 22. * s), Vec3::Z * s, 3.2, BRASS);
        }
        cheek(
            &mut frame,
            s * 27.,
            3.8,
            1.1,
            &[
                (-826., -28.),
                (-819., 15.),
                (-687., 16.),
                (-661., -8.),
                (-689., -31.),
            ],
            GRAPHITE,
        );
        for j in 0..8 {
            let x = -803. + j as f32 * 13.;
            frame.bevel(p(x, -7., s * 29.), p(7., 26., 2.), 0.7, RUBBER);
            frame.tube(p(x - 2., 5., s * 30.), p(x + 2., 5., s * 30.), 0.86, rim);
        }
        for (x, y) in [(-820., -23.), (-686., -10.), (-633., 25.), (-813., 24.)] {
            pin(&mut frame, p(x, y, s * 29.), s * Vec3::Z, 3.6, rim);
        }
        // Metallic ears around the rear notch.
        cheek(
            &mut frame,
            s * 9.,
            6.,
            1.4,
            &[(-700., 31.), (-692., 53.), (-672., 53.), (-665., 31.)],
            BLUED,
        );
        frame.bevel(p(-696., 48., s * 7.8), p(3.1, 2.1, 2.8), 0.6, light);
    }
    trim(
        &mut frame,
        &[
            p(-777., -104., 0.),
            p(-731., -101., 0.),
            p(-718., -95., 0.),
            p(-710., -80., 0.),
            p(-704., -39., 0.),
        ],
        3.9,
        GRAPHITE,
    );
    cheek(
        &mut switch,
        0.,
        8.,
        1.3,
        &[
            (-757., -40.),
            (-743., -40.),
            (-744., -64.),
            (-750., -82.),
            (-754., -70.),
        ],
        BRASS,
    );
    trim(
        &mut switch,
        &[p(-751., -78., 0.), p(-747., -84., 0.), p(-740., -85., 0.)],
        3.,
        BRASS,
    );

    // Fluted insulating handle, brazed mounting saddle and removable wet cell.
    cheek(
        &mut frame,
        0.,
        58.,
        4.5,
        &[
            (-646., -28.),
            (-630., 21.),
            (-313., 21.),
            (-300., -25.),
            (-314., -42.),
            (-606., -48.),
        ],
        BLUED,
    );
    cheek(
        &mut frame,
        0.,
        50.,
        4.,
        &[(-462., -39.), (-456., -71.), (-354., -77.), (-310., -40.)],
        EBONY,
    );
    for i in 0..12 {
        frame.bevel(
            p(-450. + i as f32 * 8., -56., 0.),
            p(3., 37., 53.),
            1.3,
            RUBBER,
        );
    }
    frame.bevel(p(-532., -42., 0.), p(112., 22., 74.), 5., GRAPHITE);
    battery.bevel(p(-532., -93., 0.), p(86., 104., 59.), 7., coat);
    for y in [-62., -129.] {
        battery.bevel(p(-532., y, 0.), p(91., 9., 63.), 2.5, rim);
    }
    battery.bevel(p(-532., -145., 0.), p(94., 12., 64.), 3., RUBBER);
    for s in [-1., 1.] {
        battery.bevel(p(-531., -94., 30. * s), p(60., 42., 2.4), 1., IVORY);
        battery.bevel(p(-531., -94., 31.3 * s), p(55., 37., 1.1), 0.45, EBONY);
        for x in [-546., -517.] {
            battery.bevel(p(x, -94., 32. * s), p(12., 2., 1.), 0.3, BRASS);
        }
        battery.bevel(p(-546., -94., 32. * s), p(2., 12., 1.), 0.32, BRASS);
        for x in [-565., -499.] {
            pin(
                &mut battery,
                p(x, -129., 32. * s),
                s * Vec3::Z,
                2.6,
                GRAPHITE,
            );
        }
        // Insulated bus cables run up to the paired transformers.
        let path = [
            p(-626., -13., s * 30.),
            p(-594., -24., s * 55.),
            p(-538., -19., s * 58.),
            p(-454., -17., s * 52.),
            p(-375., -18., s * 49.),
            p(-298., -4., s * 32.),
        ];
        trim(&mut frame, &path, 5., RUBBER);
        trim(&mut frame, &path.map(|v| v + Vec3::Y * 8.), 2.1, COPPER);
        frame.tube(p(-603., -2., 29. * s), p(-490., -2., 29. * s), 5., GRAPHITE);
    }
    gauge(&mut frame, p(-779., 10., -38.), light);
    frame.tube(p(-764., 7., -21.), p(-764., 7., -39.), 9., BRASS);
    frame.tube(p(-781., 10., -38.), p(-753., 10., -38.), 12., BLUED);

    // Rack lever and exposed brass bolt reciprocate on independent tracks.
    for s in [-1., 1.] {
        frame.bevel(p(-575., 22., 24. * s), p(190., 17., 8.), 3., coat);
        frame.bevel(p(-578., 24., 28. * s), p(117., 5., 3.), 1., RUBBER);
    }
    lever.tube(p(-528., 24., -20.), p(-528., 24., -58.), 4., NICKEL);
    lever.tube(p(-528., 24., -53.), p(-528., 24., -77.), 8., EBONY);
    for j in 0..5 {
        let z = -55. - j as f32 * 4.;
        lever.tube(p(-528., 24., z), p(-528., 24., z - 1.4), 8.6, BRASS);
    }
    bolt.bevel(p(-529., 26., 0.), p(142., 22., 34.), 5., rim);
    for k in 0..7 {
        bolt.bevel(
            p(-582. + k as f32 * 13., 37., 0.),
            p(5.8, 1.3, 27.),
            0.51,
            GRAPHITE,
        );
    }
    // Twin induction cores, each a continuous helical conductor wound around
    // a ribbed ceramic former. Their reverse windings lead to the same gap.
    for side in [-1., 1.] {
        let z = side * 36.;
        let axis = |x| p(x, 2., z);
        frame.tube(axis(-438.), axis(-208.), 18.5, IVORY);
        for x in [-432., -334., -231.] {
            frame.tube(axis(x - 5.), axis(x + 5.), 26., GRAPHITE);
            frame.tube(axis(x - 1.6), axis(x + 1.6), 26.5, rim);
        }
        for start in [-423., -324.] {
            let helix: Vec<_> = (0..=272)
                .map(|i| {
                    let a = i as f32 / 16.;
                    let (sin, cos) = (a * TAU).sin_cos();
                    axis(start + a * 4.94) + p(0., 21. * cos, 21. * side * sin)
                })
                .collect();
            trim(&mut frame, &helix, 2.25, if up { BRASS } else { COPPER });
            for j in 0..=4 {
                let x = start + 8. + j as f32 * 16.;
                frame.tube(p(x, 25., z), p(x + 10., 25., z), 1.6, light);
            }
        }
        // Protective cage and ceramic high-voltage connectors.
        for y in [-19., 23.] {
            frame.tube(p(-437., y, z), p(-191., y, z * 0.88), 2.6, rim);
        }
        for j in 0..4 {
            let x = -221. + j as f32 * 6.;
            frame.tube(axis(x), axis(x + 4.), 21., IVORY);
        }
        trim(
            &mut frame,
            &[axis(-204.), p(-183., 4., z), p(-167., 4., z * 0.7)],
            5.,
            COPPER,
        );
    }
    sleeve(&mut frame, -348., -154., 17., 9., BLUED);
    sleeve(&mut frame, -192., -180., 41., 12., coat);
    sleeve(&mut wheel, -174., -70., 22., 8., GRAPHITE);
    for k in 0..12 {
        let v = Quat::from_rotation_x(TAU * k as f32 / 12.) * Vec3::Y;
        wheel.tube(
            v * 26. - Vec3::X * 167.,
            v * 26. - Vec3::X * 77.,
            4.8,
            if k % 3 == 0 { light } else { COPPER },
        );
        if up {
            wheel.tube(
                v * 32. - Vec3::X * 144.,
                v * 32. - Vec3::X * 119.,
                3.2,
                BRASS,
            );
        }
    }
    for x in [-175., -85.] {
        sleeve(&mut wheel, x, x + 13., 35., 14., rim);
    }
    for k in 0..4 {
        let v = Quat::from_rotation_x(TAU * (k as f32 + 0.5) / 4.) * Vec3::Y;
        frame.tube(
            v * 38. - Vec3::X * 186.,
            v * 38. - Vec3::X * 45.,
            3.8,
            BLUED,
        );
        let electrode = [
            v * 38. - Vec3::X * 48.,
            v * 35. - Vec3::X * 22.,
            v * 15. + Vec3::X * 22.,
            v * 15. + Vec3::X * 68.,
        ];
        trim(&mut frame, &electrode, 4.6, rim);
        frame.tube(electrode[3], v * 12. + Vec3::X * 76., 4.9, light);
    }
    sleeve(&mut frame, -63., -40., 41., 19., coat);
    sleeve(&mut frame, -49., -44., 42., 24., rim);
    sleeve(&mut frame, -39., -8., 19., 10., IVORY);
    sleeve(&mut frame, -18., -3., 20., 11., COPPER);
    frame.bevel(p(-54., 43., 0.), p(10., 12., 4.), 1., BLUED);
    frame.bevel(p(-60., 48., 0.), p(3., 3., 3.), 0.8, light);
    if up {
        // Nine Lives adds a second bank of corona suppression rings.
        for x in [-160., -140., -120., -100.] {
            frame.add(
                winding(43., 2.5, Vec3::X * x),
                Vec3::ZERO,
                Quat::IDENTITY,
                BRASS,
            );
        }
        for s in [-1., 1.] {
            trim(
                &mut frame,
                &[
                    p(-734., 27., s * 23.),
                    p(-681., 39., s * 38.),
                    p(-549., 39., s * 40.),
                    p(-451., 17., s * 36.),
                ],
                3.,
                COPPER,
            );
            frame.bevel(p(-657., 30., s * 29.), p(51., 9., 17.), 3., BRASS);
        }
    }
    vec![
        (Group::Body, frame.build()),
        (Group::Rotor, wheel.build()),
        (Group::Bolt, bolt.build()),
        (Group::Lever, lever.build()),
        (Group::Trigger, switch.build()),
        (Group::Cell, battery.build()),
    ]
}
