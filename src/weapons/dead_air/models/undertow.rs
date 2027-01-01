//! Undertow. Salvage crew pressure lance: the accumulator sits above the
//! shoulder rail. The foregrip pumps the bright reciprocating injector and
//! the impeller runs inside a three-tine bridle. Millimetres from the bore.
use super::foundry::{bell, cheek, pin, trim};
use super::*;

const DARK: u32 = Model::MACHINED | 0x182129;
const TEAK: u32 = Model::CERAMIC | 0x653524;
const COPPER: u32 = Model::MACHINED | 0xc57743;
const GASKET: u32 = Model::CERAMIC | 0x181b1c;
fn p(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}

pub(super) fn build(up: bool, light: u32) -> Vec<(Group, Mesh)> {
    let paint = Model::CERAMIC | if up { 0x163056 } else { 0x226058 };
    let edge = if up { BRASS } else { NICKEL };
    let mut body = Model::default();
    let mut rotor = Model::default();
    let mut dart = Model::default();
    let mut lever = Model::default();
    let mut pump = Model::default();
    let mut cell = Model::default();

    // Skeleton stock: triangulated struts around a separate compressed-air
    // reservoir, with leather wrap, recessed pad and brass safety manifold.
    cheek(
        &mut body,
        0.,
        43.,
        5.,
        &[
            (-791., -76.),
            (-789., 29.),
            (-773., 34.),
            (-748., 15.),
            (-749., -75.),
            (-769., -91.),
        ],
        DARK,
    );
    cheek(
        &mut body,
        0.,
        42.,
        4.,
        &[(-801., -80.), (-798., 30.), (-787., 33.), (-784., -85.)],
        GASKET,
    );
    for i in 0..11 {
        body.bevel(
            p(-799., -73. + 9. * i as f32, 0.),
            p(6., 4., 43.),
            1.65,
            RUBBER,
        );
    }
    for side in [-1., 1.] {
        let z = side * 16.;
        trim(
            &mut body,
            &[
                p(-774., -68., z),
                p(-737., -68., z),
                p(-602., -46., z),
                p(-476., -25., z),
            ],
            8.,
            paint,
        );
        trim(
            &mut body,
            &[
                p(-774., 14., z),
                p(-751., 26., z),
                p(-643., 23., z),
                p(-602., -46., z),
            ],
            5.,
            edge,
        );
        cheek(
            &mut body,
            side * 23.,
            5.,
            1.35,
            &[(-758., -71.), (-731., -67.), (-747., -43.), (-765., -44.)],
            paint,
        );
        pin(
            &mut body,
            p(-752., -58., side * 26.),
            Vec3::Z * side,
            4.,
            edge,
        );
    }
    bell(
        &mut body,
        &[
            (-759., 8., 4.),
            (-756., 8., 17.),
            (-750., 8., 25.),
            (-741., 8., 29.),
            (-628., 8., 29.),
            (-620., 8., 27.),
            (-611., 8., 20.),
            (-605., 8., 10.),
            (-605., 8., 4.),
            (-759., 8., 4.),
        ],
        BLUED,
    );
    for x in [-737., -636.] {
        let v = p(x, 8., 0.);
        body.add(winding(29., 3.7, v), Vec3::ZERO, Quat::IDENTITY, edge);
    }
    for i in 0..12 {
        let v = p(-719. + i as f32 * 6.35, 8., 0.);
        body.add(winding(29.3, 3.55, v), Vec3::ZERO, Quat::IDENTITY, TEAK);
    }
    body.tube(p(-608., 8., 0.), p(-556., 8., 0.), 10., BRASS);
    // Locking port and an asymmetric, side-extracted high-pressure cassette.
    cheek(
        &mut body,
        4.,
        49.,
        5.,
        &[
            (-615., -42.),
            (-616., 12.),
            (-584., 35.),
            (-382., 35.),
            (-304., -9.),
            (-330., -42.),
        ],
        paint,
    );
    body.bevel(p(-554., -6., -22.), p(122., 64., 11.), 5., GASKET);
    cell.bevel(p(-553., -7., -30.), p(112., 57., 34.), 6., DARK);
    for j in 0..3 {
        let y = j as f32 * 16. - 23.;
        cell.tube(p(-594., y, -46.), p(-517., y, -46.), 7., COPPER);
        cell.tube(p(-584., y, -46.), p(-533., y, -46.), 7.32, paint);
        cell.tube(p(-541., y, -46.), p(-536., y, -46.), 7.65, light);
        for x in [-592., -526.] {
            cell.tube(p(x, y, -46.), p(x + 7., y, -46.), 7.66, edge);
        }
    }
    for x in [-600., -506.] {
        cell.bevel(p(x, -7., -47.), p(9., 58., 13.), 3., edge);
        for y in [-28., 14.] {
            pin(&mut cell, p(x, y, -54.), Vec3::NEG_Z, 2.4, DARK);
        }
    }
    trim(
        &mut cell,
        &[
            p(-604., -21., -47.),
            p(-615., -13., -54.),
            p(-615., 1., -54.),
            p(-605., 9., -47.),
        ],
        2.6,
        BRASS,
    );
    // Pistol grip, stepped palm swells, trigger bow and rotary safety.
    cheek(
        &mut body,
        0.,
        38.,
        5.,
        &[(-414., -25.), (-365., -29.), (-408., -157.), (-461., -143.)],
        BLUED,
    );
    for side in [-1., 1.] {
        cheek(
            &mut body,
            20. * side,
            6.,
            2.,
            &[(-411., -47.), (-379., -46.), (-411., -145.), (-451., -135.)],
            TEAK,
        );
        for j in 0..10 {
            let x = -395. - j as f32 * 3.;
            let y = -62. - j as f32 * 7.;
            trim(
                &mut body,
                &[
                    p(x - 21., y + 2., 23. * side),
                    p(x + 7., y - 7., 23. * side),
                ],
                1.2,
                GASKET,
            );
        }
        for (x, y) in [(-419., -129.), (-402., -53.), (-466., -29.), (-368., 4.)] {
            pin(&mut body, p(x, y, side * 23.), side * Vec3::Z, 3.6, BRASS);
        }
        body.tube(
            p(-431., -13., side * 18.),
            p(-431., -13., side * 36.),
            10.,
            edge,
        );
        pin(
            &mut body,
            p(-431., -13., side * 36.),
            side * Vec3::Z,
            6.,
            DARK,
        );
    }
    trim(
        &mut body,
        &[
            p(-403., -100., 0.),
            p(-362., -91., 0.),
            p(-341., -83., 0.),
            p(-333., -65., 0.),
            p(-326., -31., 0.),
        ],
        4.,
        edge,
    );
    trim(
        &mut lever,
        &[
            p(-371., -38., 0.),
            p(-374., -59., 0.),
            p(-369., -72., 0.),
            p(-359., -78., 0.),
        ],
        4.2,
        COPPER,
    );
    // Bourdon dial visible past the left cheek, fed by a coiled capillary.
    gauge(&mut body, p(-490., 29., -39.), light);
    body.tube(p(-489., 29., -39.), p(-469., 29., -39.), 12.2, BRASS);
    trim(
        &mut body,
        &[
            p(-482., 29., -38.),
            p(-458., 29., -39.),
            p(-447., 13., -31.),
            p(-394., 12., -28.),
            p(-364., -5., -25.),
        ],
        3.8,
        COPPER,
    );
    // Breech and straight open sights, with an unobstructed 69mm sight line.
    sleeve(&mut body, -369., -225., 32., 17., DARK);
    sleeve(&mut body, -313., -199., 36., 18., paint);
    body.bevel(p(-388., 37., 0.), p(162., 11., 37.), 4., DARK);
    for side in [-1., 1.] {
        cheek(
            &mut body,
            10. * side,
            7.,
            2.,
            &[(-444., 39.), (-440., 76.), (-426., 76.), (-400., 39.)],
            edge,
        );
        body.bevel(p(-443., 69., side * 9.), p(3., 3., 4.), 0.9, light);
        for i in 0..8 {
            let x = -329. + i as f32 * 14.;
            let a = p(x, 10., side * 32.);
            trim(&mut body, &[a, a + p(5., -20., 0.)], 2.7, DARK);
        }
    }
    for x in [-336., -306., -229., -208.] {
        sleeve(&mut body, x, x + 7., 39., 21., edge);
    }
    sleeve(&mut body, -205., -42., 26., 14., BLUED);
    sleeve(&mut body, -66., -46., 39., 23., paint);
    sleeve(&mut body, -61., -57., 40., 23., edge);
    body.bevel(p(-55., 53., 0.), p(9., 34., 5.), 1.8, DARK);
    body.bevel(p(-60., 69., 0.), p(4., 4., 3.), 1., light);

    for side in [-1., 1.] {
        let z = side * 23.;
        body.tube(p(-284., -37., z), p(-63., -37., z), 5., NICKEL);
        pump.tube(p(-157., -37., z), p(-72., -37., z), 8., edge);
        cheek(
            &mut pump,
            z,
            9.,
            2.5,
            &[
                (-166., -61.),
                (-158., -27.),
                (-77., -27.),
                (-64., -43.),
                (-79., -76.),
                (-142., -76.),
            ],
            paint,
        );
        for j in 0..7 {
            let x = -144. + 9. * j as f32;
            trim(
                &mut pump,
                &[p(x, -42., z * 1.2), p(x + 5., -66., z * 1.2)],
                2.1,
                GASKET,
            );
        }
        pin(
            &mut pump,
            p(-149., -38., z * 1.23),
            side * Vec3::Z,
            3.4,
            NICKEL,
        );
    }
    pump.bevel(p(-112., -64., 0.), p(77., 22., 47.), 6., TEAK);

    // Machined impeller and the three forged tines. The centre stays open
    // throughout the barrel stroke. Helical blades are swept along the axis.
    sleeve(&mut rotor, -47., 16., 24., 14., DARK);
    for i in 0..9 {
        let blade: Vec<_> = (0..=12)
            .map(|j| {
                let t = j as f32 / 12.;
                let a = TAU * (i as f32 + t * 0.8) / 9.;
                p(-45. + t * 56., a.sin() * 27., a.cos() * 27.)
            })
            .collect();
        trim(
            &mut rotor,
            &blade,
            3.9,
            if i % 3 == 0 { light } else { edge },
        );
    }
    sleeve(&mut rotor, -4., 7., 32., 18., edge);
    sleeve(&mut dart, -90., 111., 12., 6., NICKEL);
    sleeve(&mut dart, 39., 63., 14., 7., paint);
    sleeve(&mut dart, 89., 124., 14., 7., COPPER);
    sleeve(&mut dart, 120., 132., 15., 6., light);
    for i in 0..3 {
        let v = Quat::from_rotation_x(i as f32 * TAU / 3.) * Vec3::Y;
        let a = |x, r| Vec3::X * x + v * r;
        let fork = [
            a(-56., 34.),
            a(-29., 43.),
            a(12., 44.),
            a(77., 34.),
            a(138., 27.),
            a(152., 23.),
        ];
        trim(&mut body, &fork, 5.6, edge);
        trim(
            &mut body,
            &[a(16., 49.), a(66., 41.), a(104., 35.)],
            2.1,
            light,
        );
        trim(&mut body, &[a(133., 27.), a(110., 44.)], 3.4, BLUED);
        for r in [36., 41.] {
            body.tube(a(45., r), a(54., r - 1.3), 3., paint);
        }
        if up {
            let offset = v.cross(Vec3::X) * 13.;
            let rail = [
                a(-56., 32.),
                a(-3., 43.) + offset,
                a(77., 33.) + offset,
                a(133., 27.),
            ];
            trim(&mut body, &rail, 3.6, BRASS);
        }
    }
    if up {
        for x in [-292., -267., -242.] {
            body.add(
                winding(38., 2.6, Vec3::X * x),
                Vec3::ZERO,
                Quat::IDENTITY,
                BRASS,
            );
        }
        for side in [-1., 1.] {
            let z = side * 38.;
            trim(
                &mut body,
                &[
                    p(-609., 27., z * 0.42),
                    p(-579., 36., z * 0.84),
                    p(-395., 36., z),
                    p(-300., 12., z),
                ],
                3.3,
                BRASS,
            );
        }
    }
    vec![
        (Group::Body, body.build()),
        (Group::Rotor, rotor.build()),
        (Group::Trigger, lever.build()),
        (Group::Pump, pump.build()),
        (Group::Barrel, dart.build()),
        (Group::Cell, cell.build()),
    ]
}
