//! Morse M4. A spine of insulated contact bars joins a skeletal shoulder
//! frame, four-strike key and slotted burst compensator. All dimensions
//! are original sections in millimetres relative to the muzzle.
use super::{riptide::mill::*, *};

const IRON: u32 = 0x293038 | Model::MACHINED;
const PEWTER: u32 = 0x848684 | Model::MACHINED;
const OXIDE: u32 = 0x955533 | Model::MACHINED;
const GRIP: u32 = 0x473735 | Model::CERAMIC;
const RESIN: u32 = 0x252222 | Model::CERAMIC;

pub(super) fn build(up: bool, light: u32) -> Vec<(Group, Mesh)> {
    let mut body = Model::default();
    let mut bolt = Model::default();
    let mut magazine = Model::default();
    let mut trigger = Model::default();
    let mut catch = Model::default();
    let mut lever = Model::default();
    let paint = if up { 0x883144 } else { 0x606c4c } | Model::CERAMIC;
    let frame = if up { BRASS } else { PEWTER };
    stock(&mut body, paint, frame, up);
    action(&mut body, &mut bolt, paint, frame, light, up);
    controls(&mut body, &mut trigger, &mut catch, paint, frame);
    box_mag(&mut magazine, light, paint, up);
    line_key(&mut body, &mut lever, light, frame, up);
    handguard(&mut body, paint, frame, up);
    compensator(&mut body, frame, light, up);
    sights(&mut body, frame, light);
    vec![
        (Group::Body, body.build()),
        (Group::Bolt, bolt.build()),
        (Group::Magazine, magazine.build()),
        (Group::Trigger, trigger.build()),
        (Group::Catch, catch.build()),
        (Group::Lever, lever.build()),
    ]
}

fn stock(m: &mut Model, paint: u32, frame: u32, up: bool) {
    // A hollow trapezoidal butt with a laminated comb and an indexed slide
    // rail. The lower strut sits entirely behind the shooting hand.
    vertical(
        m,
        v(-773., 24., 0.),
        &[
            (0., -11., 9., 12.),
            (7., -18., 12., 21.),
            (61., -13., 8., 23.),
            (118., -21., 16., 20.),
            (127., -16., 10., 15.),
        ],
        6.,
        paint,
    );
    vertical(
        m,
        v(-783., 18., 0.),
        &[
            (0., -10., 2., 16.),
            (5., -15., 4., 20.),
            (64., -8., 6., 21.),
            (111., -15., 4., 21.),
            (118., -12., 2., 17.),
        ],
        4.,
        RUBBER,
    );
    for i in 0..13 {
        let t = (i as f32 - 6.) / 6.;
        plate(
            m,
            v(-792. - 5. * t.abs(), 5. - i as f32 * 7.8, 0.),
            v(3., 3., 35.),
            1.,
            RESIN,
        );
    }
    shell(
        m,
        &[
            (-775., -14., 18., 16.),
            (-762., -19., 27., 22.),
            (-700., -19., 26., 22.),
            (-680., -15., 21., 19.),
            (-649., -11., 16., 16.),
        ],
        6.,
        paint,
    );
    shell(
        m,
        &[
            (-774., 18., 26., 14.),
            (-762., 17., 34., 24.),
            (-716., 17., 34., 24.),
            (-690., 17., 31., 22.),
            (-682., 18., 24., 17.),
        ],
        6.,
        RESIN,
    );
    for s in [-1., 1.] {
        let n = Vec3::Z * s;
        rod(
            m,
            v(-730., -6., s * 14.),
            v(-610., -6., s * 14.),
            6.5,
            14,
            frame,
        );
        line(
            m,
            &[
                v(-770., -85., s * 12.),
                v(-736., -77., s * 12.),
                v(-669., -24., s * 12.),
                v(-650., -9., s * 12.),
            ],
            7.,
            IRON,
        );
        for i in 0..5 {
            let x = -760. + i as f32 * 12.;
            rod(m, v(x, 3., s * 21.), v(x, 3., s * 22.7), 3.2, 10, RUBBER);
        }
        screw(m, v(-772., -81., s * 20.), n, 4.);
        screw(m, v(-771., 6., s * 21.), n, 4.);
        if up {
            line(
                m,
                &[
                    v(-769., -68., s * 14.),
                    v(-742., -62., s * 14.),
                    v(-688., -19., s * 14.),
                ],
                2.5,
                frame,
            );
        }
    }
    plate(m, v(-651., -4., 0.), v(28., 43., 43.), 6., PEWTER);
    for y in [-24., -10., 4., 18.] {
        rod(m, v(-645., y - 5., 0.), v(-645., y + 6., 0.), 13., 16, IRON);
    }
    rod(m, v(-645., 21., 0.), v(-645., 26., 0.), 8., 12, frame);
    screw(m, v(-645., 26., 0.), Vec3::Y, 4.2);
}

fn action(m: &mut Model, bolt: &mut Model, paint: u32, frame: u32, light: u32, up: bool) {
    // The split upper leaves a real shadow channel behind the bright bolt.
    shell(
        m,
        &[
            (-644., -21., 17., 14.),
            (-633., -29., 26., 20.),
            (-604., -31., 32., 20.),
            (-561., -31., 32., 17.),
            (-523., -28., 32., 17.),
            (-425., -26., 32., 17.),
            (-395., -23., 31., 21.),
            (-360., -20., 29., 20.),
            (-335., -19., 19., 15.),
        ],
        5.,
        IRON,
    );
    shell(
        m,
        &[
            (-633., -38., -8., 16.),
            (-602., -44., -7., 19.),
            (-577., -41., -9., 18.),
            (-540., -36., -9., 17.),
            (-498., -40., -9., 19.),
            (-478., -57., -9., 21.),
            (-448., -66., -9., 23.),
            (-387., -59., -9., 22.),
            (-376., -45., -9., 19.),
        ],
        3.5,
        paint,
    );
    shell(
        m,
        &[
            (-632., 12., 22., 16.),
            (-604., 12., 37., 23.),
            (-521., 12., 37., 23.),
            (-497., 12., 31., 22.),
            (-397., 12., 31., 22.),
            (-371., 12., 35., 21.),
            (-352., 13., 30., 18.),
        ],
        5.,
        paint,
    );
    plate(m, v(-603., 1., 0.), v(67., 36., 46.), 5., IRON);
    plate(m, v(-381., 2., 0.), v(42., 31., 44.), 4., frame);
    for s in [-1., 1.] {
        let n = Vec3::Z * s;
        let p = |x, y, z: f32| v(x, y, z * s);
        // Rear latch cover, ordnance number and witness screws.
        plate(m, p(-602., 0., 23.), v(57., 23., 5.), 2.3, frame);
        stamp(m, p(-604., 0., 25.6), s, 6.5, "09-4", RESIN);
        screw(m, p(-624., -1., 25.5), n, 2.7);
        screw(m, p(-581., -1., 25.5), n, 2.7);
        for x in [-611., -570., -528., -398.] {
            screw(m, p(x, 21., 22.4), n, 3.6);
        }
        plate(m, p(-481., 1., 17.3), v(168., 20., 3.), 1.2, RUBBER);
        plate(bolt, p(-451., 2., 20.), v(93., 17., 5.), 2., frame);
        plate(bolt, p(-454., 2., 22.5), v(65., 11., 2.5), 1.2, IRON);
        for j in 0..7 {
            let x = -482. + j as f32 * 8.;
            bolt.beam(p(x, -2., 24.), p(x + 4., 6., 24.), 2.25, PEWTER);
        }
        // A single charging ear and a recessed round extractor on opposite
        // sides. Both translate with the bolt, including under ADS.
        if s < 0. {
            rod(bolt, p(-471., 3., 20.), p(-471., 3., 35.), 5., 12, IRON);
            plate(bolt, p(-474., 3., 37.), v(26., 13., 9.), 4.5, RESIN);
            screw(bolt, p(-474., 3., 41.5), n, 3.);
            for x in [-484., -480., -467., -463.] {
                bolt.panel(p(x, 3., 41.3), v(1.7, 8., 1.3), frame);
            }
        } else {
            rod(bolt, p(-416., 3., 22.), p(-416., 3., 24.), 6.7, 12, OXIDE);
            screw(bolt, p(-416., 3., 24.), n, 3.7);
        }
        plate(m, p(-538., -22., 18.3), v(68., 18., 3.2), 1.6, IRON);
        stamp(
            m,
            p(-538., -22., 20.),
            s,
            7.,
            if up { "MAYDAY" } else { "MORSE M4" },
            BONE,
        );
        for u in 0..4 {
            let x = -394. + u as f32 * 8.;
            m.panel(
                p(x, 2., 22.),
                v(3., 14., 1.6),
                if u == 3 { light } else { IRON },
            );
        }
        // Four contacts, one per shot of the escapement.
        for j in 0..4 {
            let x = -531. + j as f32 * 13.;
            plate(m, p(x, 32., 21.), v(9.5, 6., 5.), 1.5, IRON);
            m.panel(p(x, 32., 23.5), v(6.5, 3.2, 0.8), light);
        }
    }
    // Raised insulated ribs stand proud of the top cover in first person.
    plate(m, v(-531., 34., 0.), v(158., 8., 29.), 2., IRON);
    for j in 0..12 {
        let x = -596. + 11. * j as f32;
        plate(
            m,
            v(x, 40., 0.),
            v(7., 5.2, 33.),
            1.8,
            if j % 4 == 0 { frame } else { BLUED },
        );
    }
}

fn controls(m: &mut Model, trigger: &mut Model, catch: &mut Model, paint: u32, frame: u32) {
    vertical(
        m,
        v(-603., -37., 0.),
        &[
            (0., -20., 19., 16.),
            (23., -19., 15., 17.),
            (56., -28., 10., 18.),
            (94., -41., 1., 17.),
            (105., -44., 4., 19.),
            (111., -41., 2., 17.),
        ],
        9.,
        RESIN,
    );
    for s in [-1., 1.] {
        let n = Vec3::Z * s;
        let p = |x, y, z: f32| v(x, y, z * s);
        let q = Quat::from_rotation_z(-0.285);
        // Diamond checkering on a separate grip insert.
        let centre = p(-616., -95., 16.);
        sweep(
            m,
            centre,
            q,
            &[
                (-13., -29., 21., 1.3),
                (-10., -34., 30., 2.8),
                (10., -34., 30., 2.8),
                (13., -31., 26., 1.4),
            ],
            1.2,
            GRIP,
        );
        for j in -4..=4 {
            for sign in [-1., 1.] {
                let a = centre + q * v(-9., j as f32 * 5. - sign * 7., s * 2.8);
                let b = centre + q * v(9., j as f32 * 5. + sign * 7., s * 2.8);
                m.beam(a, b, 1.1, RESIN);
            }
        }
        screw(m, centre + q * v(0., -29., s * 2.8), n, 2.8);
        let p0 = p(-491., -44., 20.);
        rod(m, p0 - n * 3., p0 + n * 3., 7., 16, IRON);
        catch.beam(p0, p0 + v(-15., -10., 0.), 6., frame);
        plate(
            catch,
            p0 + v(-16., -11., s * 3.),
            v(18., 11., 7.),
            2.,
            paint,
        );
        screw(catch, p0 + 3. * n, n, 3.8);
        for i in 0..4 {
            catch.panel(
                p0 + v(-22. + i as f32 * 4., -11., s * 6.5),
                v(1.6, 7., 1.8),
                IRON,
            );
        }
    }
    line(
        m,
        &[
            v(-590., -76., 0.),
            v(-539., -77., 0.),
            v(-523., -67., 0.),
            v(-516., -38., 0.),
        ],
        4.5,
        IRON,
    );
    vertical(
        trigger,
        v(-572., -37., 0.),
        &[
            (0., -5., 8., 4.),
            (13., -8., 3., 5.),
            (22., -6., 1., 5.),
            (31., 1., 8., 4.),
            (34., 6., 10., 3.),
        ],
        2.,
        frame,
    );
    plate(m, v(-430., -59., 0.), v(92., 13., 49.), 4., IRON);
}

fn box_mag(m: &mut Model, light: u32, paint: u32, up: bool) {
    let base = v(-430., -52., 0.);
    let profile = [
        (0., -36., 36., 14.),
        (20., -37., 37., 15.),
        (79., -34., 40., 15.),
        (115., -27., 47., 15.),
        (154., -13., 58., 15.),
        (160., -9., 61., 14.),
    ];
    vertical(m, base, &profile, 4., PEWTER);
    for s in [-1., 1.] {
        let side = Vec3::Z * s;
        let p = |x, y, z: f32| v(x, y, s * z);
        for i in -2..=2 {
            let x = -430. + i as f32 * 12.;
            line(
                m,
                &[
                    p(x, -78., 15.),
                    p(x + 3., -132., 15.),
                    p(x + 10., -167., 15.),
                    p(x + 23., -200., 15.),
                ],
                2.6,
                IRON,
            );
        }
        for i in 0..6 {
            let y = -85. - i as f32 * 11.;
            let pos = p(-406. + i as f32 * 0.8, y, 15.8);
            rod(m, pos, pos + side * 2.7, 3.8, 10, RESIN);
            rod(
                m,
                pos + side * 2.5,
                pos + side * 3.,
                2.25,
                10,
                if i == 0 { light } else { BRASS },
            );
        }
    }
    plate(m, v(-405., -212., 0.), v(79., 15., 38.), 4., RESIN);
    if up {
        // Oversize spring well, painted base catch and wire extraction bail.
        plate(m, v(-405., -204., 0.), v(81., 27., 41.), 5., paint);
        for z in [-21., 21.] {
            m.panel(v(-405., -206., z), v(68., 2., 1.5), light);
        }
        line(
            m,
            &[
                v(-430., -215., 0.),
                v(-429., -231., 0.),
                v(-387., -231., 0.),
                v(-380., -215., 0.),
            ],
            3.,
            BRASS,
        );
    }
}

fn line_key(m: &mut Model, lever: &mut Model, light: u32, frame: u32, up: bool) {
    // The key rocks about its transverse post over two porcelain contacts.
    // The flared return spring and travel screw sit ahead of the pivot.
    let pivot = v(-345., 24., 0.);
    rod(
        m,
        pivot - Vec3::Z * 31.,
        pivot + Vec3::Z * 31.,
        5.5,
        14,
        IRON,
    );
    for s in [-1., 1.] {
        let p = |x, y, z: f32| v(x, y, s * z);
        plate(m, p(-388., 17., 24.), v(108., 9., 9.), 2., IRON);
        rod(m, p(-428., 19., 24.), p(-428., 31., 24.), 5., 12, BONE);
        rod(m, p(-428., 31., 24.), p(-428., 34., 24.), 3., 10, light);
        let at = p(-345., 24., 26.);
        rod(lever, at - Vec3::Z * 3., at + Vec3::Z * 3., 8., 16, BRASS);
        screw(lever, p(-345., 24., 31.), Vec3::Z * s, 3.2);
        lever.beam(p(-434., 38., 26.), p(-344., 24., 26.), 4., frame);
        lever.beam(p(-345., 24., 26.), p(-312., 19., 26.), 4., BRASS);
        rod(lever, p(-428., 36., 26.), p(-428., 43., 26.), 4., 10, OXIDE);
        rod(lever, p(-428., 43., 26.), p(-428., 48., 26.), 8., 16, RESIN);
        rod(
            lever,
            p(-428., 48., 26.),
            p(-428., 49., 26.),
            5.,
            14,
            if up { light } else { BRASS },
        );
        for i in 0..5 {
            let y = 7. + i as f32 * 2.4;
            m.add(
                super::ring(4.4, 0.8),
                p(-314., y, 26.),
                Quat::IDENTITY,
                OXIDE,
            );
        }
        rod(m, p(-314., 7., 26.), p(-314., 17., 26.), 1.9, 10, PEWTER);
        plate(m, p(-314., 5., 22.), v(19., 5., 16.), 1.5, IRON);
    }
}

fn handguard(m: &mut Model, paint: u32, frame: u32, up: bool) {
    sleeve(m, -363., -15., 12., 4.4, IRON);
    rod(m, v(-367., 20., 0.), v(-78., 20., 0.), 5.5, 12, frame);
    // Paired heat shields bridge the barrel trunnions. Open spaces between
    // the struts reveal the insulated gas tube and the cooling rings.
    for x in [-342., -285., -107., -76.] {
        plate(m, v(x, 1., 0.), v(15., 54., 43.), 8., IRON);
    }
    for i in 0..16 {
        let x = -329. + i as f32 * 15.;
        sleeve(
            m,
            x,
            x + 4.,
            15.,
            11.,
            if i % 4 == 0 { frame } else { PEWTER },
        );
    }
    shell(
        m,
        &[
            (-357., -31., -14., 14.),
            (-343., -35., -12., 18.),
            (-289., -37., -12., 19.),
            (-263., -46., -11., 22.),
            (-163., -46., -11., 22.),
            (-145., -38., -11., 21.),
            (-121., -33., -12., 20.),
            (-79., -25., -12., 15.),
        ],
        6.,
        paint,
    );
    plate(m, v(-211., -43., 0.), v(111., 11., 42.), 4., RESIN);
    plate(m, v(-214., 27., 0.), v(282., 7., 28.), 2., IRON);
    for i in 0..18 {
        plate(
            m,
            v(-330. + i as f32 * 14., 32., 0.),
            v(8., 5., 31.),
            1.5,
            if up && i % 3 == 0 { BRASS } else { PEWTER },
        );
    }
    for s in [-1., 1.] {
        let p = |x, y, z: f32| v(x, y, s * z);
        plate(m, p(-213., 19., 19.), v(268., 9., 7.), 2., paint);
        for j in 0..12 {
            let x = -341. + j as f32 * 21.;
            m.beam(
                p(x, -19., 19.),
                p(x + 11., 21., 19.),
                6.,
                if j % 4 == 0 { frame } else { IRON },
            );
            if up {
                m.beam(p(x + 1., 19., 20.), p(x + 10., -14., 20.), 2.8, BRASS);
            }
        }
        for j in 0..8 {
            let x = -253. + j as f32 * 12.;
            m.beam(p(x, -45., 20.), p(x + 4., -19., 22.), 4., RESIN);
        }
        for x in [-342., -285., -107., -76.] {
            screw(m, p(x, 13., 21.5), Vec3::Z * s, 3.);
        }
    }
}

fn compensator(m: &mut Model, frame: u32, light: u32, up: bool) {
    sleeve(m, -84., 74., 11., 4.2, BLUED);
    sleeve(m, -69., -38., 17., 10., PEWTER);
    sleeve(m, -46., -39., 18., 16., frame);
    sleeve(m, -36., -30., 17., 10., light);
    for x in [-30., -10., 10., 30., 50.] {
        sleeve(m, x, x + 9., 22., 10., IRON);
        sleeve(m, x + 1., x + 3., 22.8, 21., frame);
    }
    sleeve(m, 59., 76., 22., 7., frame);
    sleeve(m, 65., 74., 7.1, 4.1, RESIN);
    for s in [-1., 1.] {
        let p = |x, y, z: f32| v(x, y, z * s);
        plate(m, p(15., 0., 21.), v(99., 22., 5.), 2., painted_plate(up));
        plate(m, p(15., 0., 24.), v(91., 15., 2.), 0.8, RESIN);
        // Inlaid short-short-short, long-long-long, short-short-short.
        let mut x = -24.;
        for code in 0..9 {
            let length = if (3..6).contains(&code) { 11. } else { 4. };
            m.panel(p(x + length * 0.5, 0., 25.6), v(length, 4., 1.4), light);
            x += length + 2.;
            if code == 2 || code == 5 {
                x += 3.;
            }
        }
    }
}

fn painted_plate(up: bool) -> u32 {
    if up { BRASS } else { OXIDE }
}

fn sights(m: &mut Model, frame: u32, light: u32) {
    // Flat-topped twin rear ears with an open central notch. A white
    // witness line and contrasting front pip remain clear of the key.
    plate(m, v(-572., 48., 0.), v(41., 14., 33.), 4., IRON);
    plate(m, v(-572., 57., 0.), v(17., 12., 31.), 3., frame);
    rod(m, v(-572., 57., -24.), v(-572., 57., 24.), 4., 12, PEWTER);
    for s in [-1., 1.] {
        let p = |x, y, z: f32| v(x, y, z * s);
        let n = Vec3::Z * s;
        plate(m, p(-573., 67., 12.), v(10., 21., 10.), 2., IRON);
        m.panel(p(-578.3, 72., 11.), v(1., 7., 2.), light);
        rod(m, p(-572., 57., 18.), p(-572., 57., 27.), 8., 20, IRON);
        for i in 0..12 {
            let (a, b) = (i as f32 * TAU / 12.).sin_cos();
            let u = v(a, b, 0.) * 8.;
            rod(
                m,
                p(-572., 57., 19.) + u,
                p(-572., 57., 26.) + u,
                0.85,
                6,
                PEWTER,
            );
        }
        screw(m, p(-572., 57., 27.), n, 4.7);
        m.beam(p(-79., 30., 8.), p(-79., 69., 14.), 4.2, IRON);
        m.beam(p(-79., 69., 14.), p(-79., 79., 17.), 3., frame);
    }
    vertical(
        m,
        v(-79., 63., 0.),
        &[
            (0., -4., 4., 3.),
            (14., -6., 6., 5.),
            (32., -11., 11., 9.),
            (39., -11., 11., 13.),
        ],
        2.,
        IRON,
    );
    m.panel(v(-79., 68., 0.), v(6., 12., 2.5), PEWTER);
    rod(m, v(-82., 75., 0.), v(-76., 75., 0.), 1.6, 10, light);
}
