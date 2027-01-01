//! Harpoon / Leviathan. The long tension frame carries a sighting telescope,
//! a revolving line drum and the exposed throw of a hand-operated bolt.
use super::*;
use super::{
    cutlass::fittings::*,
    foundry::{bell, trim as cable},
};

pub(super) fn build(up: bool, light: u32) -> Vec<(Group, Mesh)> {
    let mut body = Model::default();
    let ceramic = (if up { 0x3e235a } else { 0x17518b }) | Model::CERAMIC;
    let trim = if up { BRASS } else { NICKEL };
    butt(&mut body, ceramic, trim, light);
    frame(&mut body, ceramic, trim, light, up);
    shaft(&mut body, ceramic, trim, light, up);
    vec![
        (Group::Body, body.build()),
        (Group::Bolt, bolt(trim, light, up)),
        (Group::Trigger, trigger(trim)),
        (Group::Magazine, magazine(ceramic, trim, light, up)),
        (Group::Rotor, reel(trim, light)),
        (Group::Sight, telescope(ceramic, trim, light, up)),
    ]
}

fn butt(m: &mut Model, paint: u32, trim: u32, light: u32) {
    let p = Vec3::new;
    // Two line struts, an adjustable cheek comb and the suspended heel pad.
    hull(
        m,
        &[
            (-1203., -48., 54., 16., 5.),
            (-1195., -48., 61., 23., 7.),
            (-1179., -48., 61., 23., 7.),
            (-1174., -48., 58., 19., 6.),
        ],
        0.,
        RUBBER,
    );
    plate(
        m,
        &[
            (-1178., -103.),
            (-1156., -98.),
            (-1138., -49.),
            (-1146., 2.),
            (-1178., 8.),
        ],
        0.,
        37.,
        4.,
        paint,
    );
    for y in [-12., -61.] {
        pin(m, p(-1056., y, 0.), Vec3::X, 8.6, 215., 24, DARK);
        for x in [-1148., -1138., -1002., -982.] {
            ring_x(m, p(x, y, 0.), 9., 1.7, trim);
        }
    }
    hull(
        m,
        &[
            (-996., -29., 26., 13., 5.),
            (-980., -29., 43., 19., 7.),
            (-955., -24., 43., 22., 9.),
            (-920., -7., 24., 19., 6.),
        ],
        0.,
        BLUED,
    );
    for x in [-1117., -1014.] {
        pin(m, p(x, 2., 0.), Vec3::Y, 8., 33., 18, trim);
        pin(m, p(x, -7., 0.), Vec3::Y, 11., 9., 18, DARK);
    }
    hull(
        m,
        &[
            (-1156., 15., 5., 16., 3.),
            (-1127., 19., 12., 27., 8.),
            (-1012., 19., 12., 26., 7.),
            (-985., 12., 6., 16., 4.),
        ],
        0.,
        RUBBER,
    );
    for s in [-1., 1.] {
        // Open negative space with a floating suspension strap below.
        cable(
            m,
            &[
                p(-1162., -90., s * 13.),
                p(-1143., -94., s * 14.),
                p(-1087., -97., s * 15.),
                p(-1038., -89., s * 15.),
                p(-980., -57., s * 14.),
            ],
            3.4,
            COPPER,
        );
        plate(
            m,
            &[(-1146., 9.), (-1014., 9.), (-1002., 16.), (-1119., 18.)],
            25. * s,
            4.,
            1.,
            paint,
        );
        for i in 0..11 {
            let y = -96. + i as f32 * 9.;
            m.beam(p(-1199., y, s * 21.), p(-1180., y + 3., s * 23.), 2., BLUED);
        }
        socket(m, -1166., -20., s * 18.7, 4.);
        socket(m, -1166., -75., s * 18.7, 4.);
        socket(m, -975., -38., s * 19., 4.);
    }
    // Sharkskin overmould and a recessed illuminated grip cap.
    plate(
        m,
        &[
            (-991., -126.),
            (-952., -136.),
            (-917., -44.),
            (-929., -20.),
            (-963., -43.),
        ],
        0.,
        40.,
        6.,
        RUBBER,
    );
    plate(
        m,
        &[
            (-995., -133.),
            (-951., -143.),
            (-948., -134.),
            (-990., -122.),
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
                (-982., -117.),
                (-953., -124.),
                (-929., -51.),
                (-942., -44.),
                (-958., -57.),
            ],
            20. * s,
            4.,
            1.6,
            paint,
        );
        for i in 0..7 {
            let c = p(-972. + 3.15 * i as f32, -111. + 8.3 * i as f32, 22.35 * s);
            m.beam(c, c + p(20., -4., 0.), 3., DARK);
        }
        m.beam(
            p(-978., -121., s * 21.),
            p(-955., -126., s * 21.),
            2.,
            light,
        );
    }
}

fn frame(m: &mut Model, paint: u32, trim: u32, light: u32, up: bool) {
    let p = Vec3::new;
    hull(
        m,
        &[
            (-972., -8., 20., 17., 6.),
            (-936., -8., 32., 23., 7.),
            (-915., -8., 33., 24., 8.),
            (-903., -7., 30., 21., 7.),
        ],
        0.,
        paint,
    );
    hull(
        m,
        &[
            (-930., -24., 11., 17., 5.),
            (-882., -26., 14., 22., 5.),
            (-707., -25., 15., 24., 6.),
            (-656., -16., 13., 20., 5.),
        ],
        0.,
        BLUED,
    );
    hull(
        m,
        &[
            (-751., -6., 25., 21., 7.),
            (-728., -6., 31., 27., 9.),
            (-682., -6., 31., 27., 9.),
            (-653., -5., 26., 23., 7.),
        ],
        0.,
        paint,
    );
    hull(
        m,
        &[
            (-826., -38., 6., 22., 4.),
            (-811., -40., 12., 25., 5.),
            (-710., -40., 12., 25., 5.),
            (-699., -36., 7., 21., 3.),
        ],
        0.,
        DARK,
    );
    // Receiver shell runs down the left side only. The right side of the
    // bolt race, knob swing and loading aperture are deliberately exposed.
    plate(
        m,
        &[
            (-933., -25.),
            (-742., -25.),
            (-708., -5.),
            (-733., 19.),
            (-917., 19.),
            (-939., 4.),
        ],
        -19.,
        8.,
        2.,
        DARK,
    );
    plate(
        m,
        &[
            (-902., -16.),
            (-764., -16.),
            (-741., -1.),
            (-759., 12.),
            (-887., 12.),
        ],
        -23.8,
        3.,
        1.,
        paint,
    );
    for i in 0..7 {
        let x = -863. + i as f32 * 13.;
        m.beam(p(x, -9., -26.), p(x + 9., 4., -26.), 5., RUBBER);
        m.beam(
            p(x + 1., -8., -28.3),
            p(x + 6., 0., -28.3),
            1.9,
            if i == 6 { light } else { trim },
        );
    }
    socket(m, -891., -5., -25., 3.8);
    socket(m, -757., -1., -25., 3.8);
    // One-piece trigger bow and thumb rest.
    cable(
        m,
        &[
            p(-926., -66., 0.),
            p(-913., -73., 0.),
            p(-869., -73., 0.),
            p(-857., -64., 0.),
            p(-845., -35., 0.),
        ],
        4.5,
        trim,
    );
    m.beam(p(-936., -33., -18.), p(-919., -39., -26.), 10., BLUED);
    // Faceted tapered fore-end and grip. The reel is bolted to its own fork.
    hull(
        m,
        &[
            (-690., -22., 21., 20., 6.),
            (-648., -30., 27., 24., 9.),
            (-576., -36., 30., 29., 10.),
            (-459., -36., 30., 28., 10.),
            (-400., -24., 23., 21., 7.),
            (-363., -17., 12., 15., 5.),
        ],
        0.,
        DARK,
    );
    for s in [-1., 1.] {
        let z = s * 26.;
        plate(
            m,
            &[
                (-646., -37.),
                (-581., -58.),
                (-476., -58.),
                (-446., -25.),
                (-490., -14.),
                (-625., -14.),
            ],
            z,
            7.,
            2.,
            paint,
        );
        m.beam(p(-622., -18., s * 30.), p(-475., -18., s * 30.), 2.4, trim);
        for i in 0..12 {
            let x = -596. + i as f32 * 10.3;
            m.beam(p(x, -49., 30. * s), p(x + 8., -27., 30. * s), 4.6, RUBBER);
        }
        for (x, y) in [(-621., -29.), (-475., -29.), (-715., -8.), (-806., -39.)] {
            socket(m, x, y, if x < -680. { 25.8 * s } else { 29.4 * s }, 3.9);
        }
        if up {
            m.beam(
                p(-622., -21., s * 30.6),
                p(-490., -21., s * 30.6),
                1.8,
                light,
            );
            for i in 0..5 {
                let x = -617. + i as f32 * 26.;
                m.beam(p(x, -9., 22. * s), p(x + 12., 5., 18. * s), 6., BRASS);
            }
        }
    }
    pin(m, p(-434., -29., -26.), Vec3::Z, 14., 34., 18, trim);
    // The hawser runs through two ceramic eyelets under the shaft.
    cable(
        m,
        &[
            p(-441., -6., -41.),
            p(-398., -9., -39.),
            p(-321., -22., -31.),
            p(-191., -27., -24.),
            p(-128., -24., -18.),
            p(-31., -11., -23.),
        ],
        2.7,
        COPPER,
    );
    for (x, y, z) in [(-321., -22., -31.), (-128., -24., -18.)] {
        let c = p(x, y, z);
        ring_x(m, c, 6., 2.6, BONE);
        m.beam(c + Vec3::Y * 5., p(x, -8., -12.), 5., DARK);
    }
}

fn shaft(m: &mut Model, paint: u32, trim: u32, light: u32, up: bool) {
    let p = Vec3::new;
    // Tapered, continuous bore with a dark muzzle recess.
    bell(
        m,
        &[
            (-685., 0., 7.),
            (-685., 0., 18.),
            (-543., 0., 18.),
            (-390., 0., 13.),
            (-132., 0., 11.),
            (56., 0., 11.),
            (58., 0., 9.),
            (58., 0., 6.),
            (-685., 0., 7.),
        ],
        BLUED,
    );
    for (x, r) in [
        (-641., 21.),
        (-553., 21.),
        (-402., 17.),
        (-323., 16.),
        (-201., 15.),
        (-125., 15.),
    ] {
        sleeve(m, x, x + 8., r, r - 5., trim);
    }
    // Uninterrupted line of sight above the tuning forks and inboard ribs.
    for s in [-1., 1.] {
        plate(
            m,
            &[
                (-414., -3.),
                (-366., -10.),
                (-129., -8.),
                (-89., 2.),
                (-137., 12.),
                (-354., 16.),
            ],
            18. * s,
            6.,
            1.8,
            paint,
        );
        m.beam(p(-390., -1., 21.4 * s), p(-118., -1., 21.4 * s), 2., light);
        for i in 0..12 {
            let x = -355. + 19. * i as f32;
            m.beam(p(x, 5., s * 21.), p(x + 8., 10., s * 21.), 3., RUBBER);
        }
        for x in [-392., -321., -200., -124.] {
            m.beam(p(x, 2., s * 11.), p(x, 4., s * 18.), 8., DARK);
            socket(m, x, 4., s * 21., 2.8);
        }
    }
    sleeve(m, -92., 13., 17., 10., DARK);
    for i in 0..6 {
        let x = -86. + i as f32 * 12.;
        sleeve(m, x, x + 6., 19., 16., if i == 4 { light } else { trim });
    }
    bell(
        m,
        &[
            (4., 0., 11.),
            (4., 0., 21.),
            (9., 0., 23.),
            (24., 0., 23.),
            (80., 0., 15.),
            (99., 0., 12.),
            (102., 0., 9.),
            (102., 0., 6.),
            (47., 0., 6.),
            (4., 0., 11.),
        ],
        trim,
    );
    sleeve(m, 8., 18., 24., 19., paint);
    // Radial, backswept flukes around a hollow point. Leviathan adds an
    // outer crown of shorter barbs and a second band of light.
    let count = if up { 6 } else { 3 };
    for i in 0..count {
        let angle = (i as f32 + 0.5) * TAU / count as f32;
        let radial = Quat::from_rotation_x(angle) * Vec3::Y;
        let reach = if i % 2 == 1 && up { 32. } else { 46. };
        let base = Vec3::X * 73. + radial * 14.;
        let end = Vec3::X * (-9.) + radial * reach;
        m.beam(base, end, 7.2, paint);
        m.beam(base + radial * 3.8, end + radial * 3.8, 1.9, light);
        m.beam(end, Vec3::X * 14. + radial * 21., 4.2, trim);
        m.beam(
            base.lerp(end, 0.42),
            Vec3::X * 24. + radial * 20.,
            3.2,
            BLUED,
        );
    }
    if up {
        sleeve(m, -8., 0., 20., 15., BRASS);
        sleeve(m, 0., 4., 19., 16., light);
    }
}

fn bolt(trim: u32, light: u32, up: bool) -> Mesh {
    let mut m = Model::default();
    let p = Vec3::new;
    pin(&mut m, p(-824., 0., 0.), Vec3::X, 12.5, 173., 30, trim);
    for x in [-905., -897., -854., -842., -821., -755.] {
        ring_x(&mut m, p(x, 0., 0.), 12.6, 1.65, DARK);
    }
    for i in 0..8 {
        let r = Quat::from_rotation_x(i as f32 * TAU / 8.) * Vec3::Y * 12.3;
        m.beam(
            r - 810. * Vec3::X,
            r - 766. * Vec3::X,
            2.,
            if i % 2 == 0 { DARK } else { light },
        );
    }
    let hub = p(-846., 0., 0.);
    pin(&mut m, hub, Vec3::X, 15.9, 14., 24, DARK);
    cable(
        &mut m,
        &[
            hub,
            hub + p(0., 0., 23.),
            hub + p(-9., -12., 40.),
            p(-874., -24., 60.),
        ],
        6.,
        trim,
    );
    let end = p(-874., -24., 60.);
    pin(&mut m, end, Vec3::X, 13., 23., 22, RUBBER);
    for i in 0..12 {
        let r = Quat::from_rotation_x(i as f32 * TAU / 12.) * Vec3::Y * 12.8;
        m.beam(
            end + r - Vec3::X * 9.,
            end + r + Vec3::X * 9.,
            2.8,
            if up { BRASS } else { BLUED },
        );
    }
    ring_x(&mut m, end - Vec3::X * 11., 11.8, 1.5, trim);
    pin(&mut m, end - Vec3::X * 12., Vec3::X, 7., 2., 6, DARK);
    pin(&mut m, end - Vec3::X * 13.3, Vec3::X, 4., 1., 12, light);
    m.build()
}

fn trigger(trim: u32) -> Mesh {
    let mut m = Model::default();
    cable(
        &mut m,
        &[
            Vec3::new(-894., -34., 0.),
            Vec3::new(-900., -49., 0.),
            Vec3::new(-899., -58., 0.),
            Vec3::new(-892., -64., 0.),
        ],
        3.9,
        trim,
    );
    m.build()
}

fn magazine(paint: u32, trim: u32, light: u32, up: bool) -> Mesh {
    let mut m = Model::default();
    let p = Vec3::new;
    let bottom = if up { -159. } else { -137. };
    plate(
        &mut m,
        &[
            (-814., bottom),
            (-727., bottom - 6.),
            (-718., -62.),
            (-722., -32.),
            (-802., -32.),
        ],
        0.,
        36.,
        5.,
        BLUED,
    );
    plate(
        &mut m,
        &[
            (-818., bottom - 8.),
            (-723., bottom - 14.),
            (-720., bottom - 1.),
            (-813., bottom + 5.),
        ],
        0.,
        42.,
        2.6,
        trim,
    );
    for s in [-1., 1.] {
        plate(
            &mut m,
            &[
                (-805., bottom + 11.),
                (-734., bottom + 6.),
                (-729., -60.),
                (-798., -60.),
            ],
            18. * s,
            4.,
            1.6,
            paint,
        );
        for i in 0..3 {
            let x = -793. + 11. * i as f32;
            m.beam(
                p(x, bottom + 14., s * 20.),
                p(x + 5., -66., s * 20.),
                4.,
                DARK,
            );
        }
        // Witness windows run down the front edge of the magazine.
        let n = if up { 7 } else { 5 };
        for i in 0..n {
            let c = p(-744. - i as f32 * 0.7, -69. - i as f32 * 12., s * 20.5);
            m.panel(c, p(14., 6., 2.), RUBBER);
            m.panel(
                c + Vec3::Z * s * 1.3,
                p(11., 2., 1.),
                if i + 1 == n { light } else { BRASS },
            );
        }
        socket(&mut m, -762., bottom - 4., 21. * s, 3.4);
    }
    m.build()
}

fn reel(trim: u32, light: u32) -> Mesh {
    let mut m = Model::default();
    let c = Vec3::new(-434., -29., -41.);
    pin(&mut m, c, Vec3::Z, 20., 22., 32, DARK);
    for side in [-1., 1.] {
        pin(&mut m, c + Vec3::Z * side * 11., Vec3::Z, 29., 4., 32, trim);
    }
    let wind: Vec<_> = (0..=192)
        .map(|i| {
            let t = i as f32 / 192.;
            c + Quat::from_rotation_z(t * TAU * 8.) * Vec3::Y * 21. + Vec3::Z * (17. * t - 8.5)
        })
        .collect();
    cable(&mut m, &wind, 1.25, COPPER);
    pin(&mut m, c - Vec3::Z * 13., Vec3::Z, 25., 3., 28, RUBBER);
    for i in 0..8 {
        let r = Quat::from_rotation_z(i as f32 * TAU / 8.) * Vec3::Y;
        let f = c - Vec3::Z * 15.;
        m.beam(
            f + r * 8.,
            f + r * 25.,
            3.,
            if i % 2 == 0 { trim } else { light },
        );
    }
    pin(&mut m, c - Vec3::Z * 16., Vec3::Z, 10., 6., 18, trim);
    pin(&mut m, c - Vec3::Z * 19., Vec3::Z, 5., 2., 6, DARK);
    pin(
        &mut m,
        c + Vec3::new(13., 13., -18.),
        Vec3::Z,
        4.,
        8.,
        16,
        BRASS,
    );
    m.build()
}

fn telescope(paint: u32, trim: u32, light: u32, up: bool) -> Mesh {
    let mut m = Model::default();
    let p = Vec3::new;
    // Open optical path. The right-hand windage drum never crosses the
    // central sight line, including at maximum travel of the bolt handle.
    let axis = |x| p(x, 58., 0.);
    bell(
        &mut m,
        &[
            (-940., 58., 22.),
            (-940., 58., 29.),
            (-933., 58., 31.),
            (-891., 58., 31.),
            (-859., 58., 23.),
            (-703., 58., 23.),
            (-650., 58., 36.),
            (-605., 58., 36.),
            (-601., 58., 33.),
            (-601., 58., 27.),
            (-616., 58., 27.),
            (-695., 58., 19.),
            (-861., 58., 19.),
            (-929., 58., 22.),
            (-940., 58., 22.),
        ],
        DARK,
    );
    for x in [-933., -921., -905., -897.] {
        ring_x(&mut m, axis(x), 31., 1.9, RUBBER);
    }
    ring_x(&mut m, axis(-938.), 27., 1.8, trim);
    ring_x(&mut m, axis(-938.), 22., 0.85, light);
    for x in [-643., -632., -610.] {
        ring_x(
            &mut m,
            axis(x),
            36.,
            2.,
            if x == -632. { light } else { trim },
        );
    }
    for x in [-839., -730.] {
        ring_x(&mut m, axis(x), 24., 4., paint);
        for offset in [-5., 5.] {
            ring_x(&mut m, axis(x + offset), 24., 1.8, trim);
        }
        for s in [-1., 1.] {
            m.beam(p(x, 19., s * 15.), p(x, 43., s * 19.), 9., BLUED);
            socket(&mut m, x, 26., s * 20., 3.8);
        }
        m.panel(p(x, 19., 0.), p(32., 6., 39.), DARK);
    }
    let turret = axis(-788.);
    for v in [Vec3::Y, Vec3::Z, Vec3::NEG_Z] {
        let a = if v == Vec3::Y { Vec3::Z } else { Vec3::Y };
        for (offset, r, h, c) in [
            (22., 15., 10., BLUED),
            (28., 18., 4., trim),
            (34., 17., 9., paint),
            (39., 15., 2., DARK),
        ] {
            pin(&mut m, turret + v * offset, v, r, h, 24, c);
        }
        for i in 0..16 {
            let r = Quat::from_axis_angle(v, TAU * i as f32 / 16.) * a;
            let c = turret + v * 34. + r * 17.;
            m.beam(
                c - v * 3.5,
                c + v * 3.5,
                1.6,
                if i % 4 == 0 { light } else { RUBBER },
            );
        }
    }
    // Etched stadia at the inner lip with an empty central aperture.
    for i in 0..12 {
        let v = Quat::from_rotation_x(i as f32 * TAU / 12.) * Vec3::Y;
        let lip = axis(-940.5);
        m.beam(
            lip + v * 22.,
            lip + v * if i % 3 == 0 { 17.5 } else { 20. },
            0.9,
            if i % 3 == 0 { light } else { trim },
        );
    }
    if up {
        for side in [-1., 1.] {
            let z = side * 30.;
            cable(
                &mut m,
                &[
                    p(-912., 70., z),
                    p(-871., 84., z),
                    p(-816., 86., z),
                    p(-744., 86., z),
                    p(-645., 74., z),
                ],
                2.5,
                BRASS,
            );
            m.beam(p(-745., 85., z), p(-742., 68., 21. * side), 4., paint);
        }
        gauge(&mut m, p(-761., 54., -36.), light);
    }
    m.build()
}
