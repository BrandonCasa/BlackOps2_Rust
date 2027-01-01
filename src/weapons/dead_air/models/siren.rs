//! Siren / Last Broadcast. A hand-carried ship's hailer with a rotating
//! chopper, a telescoping waveguide and a removable tuning-fork cartridge.
use super::foundry::{bell, cheek, pin, trim};
use super::*;

const BLACK: u32 = Model::MACHINED | 0x171e27;
const JADE: u32 = Model::CERAMIC | 0x116363;
const VIOLET: u32 = Model::CERAMIC | 0x382c55;

pub(super) fn build(up: bool, light: u32) -> Vec<(Group, Mesh)> {
    let paint = if up { VIOLET } else { JADE };
    let trim_color = if up { BRASS } else { NICKEL };
    let mut body = Model::default();
    stock(&mut body, paint, trim_color);
    tuner(&mut body, light, paint, trim_color, up);
    pipe(&mut body, light, paint, trim_color);
    let mut trigger = Model::default();
    trim(
        &mut trigger,
        &[
            Vec3::new(-729., -36., 0.),
            Vec3::new(-729., -49., 0.),
            Vec3::new(-724., -58., 0.),
            Vec3::new(-716., -61., 0.),
        ],
        3.1,
        trim_color,
    );
    let mut bolt = Model::default();
    cheek(
        &mut bolt,
        0.,
        34.,
        2.5,
        &[
            (-713., -9.),
            (-713., 7.),
            (-701., 12.),
            (-624., 12.),
            (-614., 3.),
            (-620., -9.),
        ],
        NICKEL,
    );
    // The T-handle travels along the uncovered right side of the receiver.
    bolt.tube(
        Vec3::new(-675., 3., 12.),
        Vec3::new(-675., 3., 39.),
        4.3,
        BRASS,
    );
    bolt.tube(
        Vec3::new(-675., 3., 34.),
        Vec3::new(-675., 3., 53.),
        8.,
        BLACK,
    );
    for z in [36., 40., 44., 48.] {
        bolt.tube(
            Vec3::new(-675., 3., z),
            Vec3::new(-675., 3., z + 1.5),
            8.6,
            trim_color,
        );
    }
    for i in 0..6 {
        bolt.panel(
            Vec3::new(-698. + i as f32 * 6., 12.1, 0.),
            Vec3::new(2.5, 0.5, 26.),
            BLUED,
        );
    }
    vec![
        (Group::Body, body.build()),
        (Group::Trigger, trigger.build()),
        (Group::Bolt, bolt.build()),
        (Group::Magazine, cassette(up, light, paint, trim_color)),
        (Group::Rotor, chopper(up, light, trim_color)),
        (Group::Barrel, horn(up, light, paint, trim_color)),
    ]
}

fn stock(m: &mut Model, paint: u32, metal: u32) {
    // A sprung butt pad with two separate spars above the shoulder opening.
    cheek(
        m,
        0.,
        47.,
        4.,
        &[
            (-1036., -113.),
            (-1034., -23.),
            (-1024., -6.),
            (-1002., -5.),
            (-990., -35.),
            (-1000., -114.),
            (-1022., -123.),
        ],
        RUBBER,
    );
    cheek(
        m,
        0.,
        41.,
        4.,
        &[
            (-1017., -106.),
            (-1012., -17.),
            (-1003., -6.),
            (-969., -6.),
            (-962., -30.),
            (-981., -96.),
            (-1002., -116.),
        ],
        paint,
    );
    cheek(
        m,
        0.,
        36.,
        4.4,
        &[
            (-987., -23.),
            (-982., -3.),
            (-878., 7.),
            (-808., -2.),
            (-781., -18.),
            (-810., -34.),
            (-955., -34.),
        ],
        BLUED,
    );
    cheek(
        m,
        0.,
        40.,
        3.,
        &[
            (-984., -10.),
            (-978., 0.),
            (-889., 9.),
            (-856., 7.),
            (-846., -1.),
            (-887., -12.),
            (-975., -15.),
        ],
        RUBBER,
    );
    // The pressure hoses double as a lower brace. Shallow chevrons indicate
    // the pressure direction without requiring texture atlases.
    for side in [-1., 1.] {
        let at = |x, y, z: f32| Vec3::new(x, y, z * side);
        trim(
            m,
            &[
                at(-1004., -95., 12.),
                at(-970., -79., 13.),
                at(-860., -56., 13.),
                at(-780., -20., 10.),
            ],
            7.4,
            metal,
        );
        trim(
            m,
            &[
                at(-995., -29., 16.),
                at(-967., -21., 19.),
                at(-850., -20., 19.),
                at(-818., -15., 18.),
            ],
            1.75,
            metal,
        );
        for (x, y, z) in [
            (-996., -22., 20.5),
            (-1004., -89., 20.5),
            (-822., -20., 18.),
        ] {
            pin(m, at(x, y, z), side * Vec3::Z, 4.3, BRASS);
        }
        for i in 0..8 {
            m.beam(
                at(-1032., -31. - i as f32 * 10., 23.3),
                at(-1020., -36. - i as f32 * 10., 23.3),
                1.7,
                BLUED,
            );
        }
    }
    // Contoured pistol grip, split grip scales and a heel ferrule.
    cheek(
        m,
        0.,
        30.,
        3.,
        &[
            (-815., -105.),
            (-811., -84.),
            (-783., -23.),
            (-749., -26.),
            (-746., -55.),
            (-771., -114.),
            (-790., -119.),
            (-808., -116.),
        ],
        BLACK,
    );
    cheek(
        m,
        0.,
        37.,
        2.5,
        &[
            (-814., -101.),
            (-769., -106.),
            (-768., -115.),
            (-786., -123.),
            (-815., -116.),
        ],
        metal,
    );
    for side in [-1., 1.] {
        cheek(
            m,
            side * 14.5,
            7.,
            2.5,
            &[
                (-804., -98.),
                (-779., -39.),
                (-756., -39.),
                (-752., -53.),
                (-773., -103.),
            ],
            RUBBER,
        );
        for i in 0..6 {
            let (x, y) = (-779. - 3.5 * i as f32, -55. - 7.4 * i as f32);
            m.beam(
                Vec3::new(x, y, 18. * side),
                Vec3::new(x + 19., y - 5., 18. * side),
                2.,
                BLUED,
            );
        }
    }
    trim(
        m,
        &[
            Vec3::new(-753., -63., 0.),
            Vec3::new(-730., -71., 0.),
            Vec3::new(-704., -67., 0.),
            Vec3::new(-679., -53., 0.),
            Vec3::new(-674., -36., 0.),
        ],
        4.,
        metal,
    );
}

fn tuner(m: &mut Model, light: u32, paint: u32, metal: u32, up: bool) {
    cheek(
        m,
        0.,
        46.,
        4.,
        &[
            (-834., -15.),
            (-811., 4.),
            (-784., 12.),
            (-752., 11.),
            (-729., -12.),
            (-738., -38.),
            (-799., -38.),
            (-825., -29.),
        ],
        paint,
    );
    cheek(
        m,
        0.,
        43.,
        2.6,
        &[
            (-772., -26.),
            (-751., -11.),
            (-542., -11.),
            (-515., -22.),
            (-544., -40.),
            (-668., -46.),
            (-748., -39.),
        ],
        BLUED,
    );
    // Two rails hold the sliding breech above the cartridge throat.
    for side in [-1., 1.] {
        let at = |x, y, z: f32| Vec3::new(x, y, z * side);
        trim(
            m,
            &[
                at(-763., -10., 21.),
                at(-748., -5., 22.),
                at(-583., -5., 22.),
                at(-552., -10., 19.),
            ],
            3.4,
            metal,
        );
        cheek(
            m,
            side * 21.,
            4.,
            1.,
            &[
                (-721., -31.),
                (-705., -17.),
                (-551., -17.),
                (-562., -31.),
                (-635., -40.),
                (-699., -38.),
            ],
            paint,
        );
        for (x, y) in [(-794., -16.), (-765., -22.), (-698., -27.), (-579., -23.)] {
            pin(m, at(x, y, 23.), side * Vec3::Z, 3.8, metal);
        }
        // Stamped equalizer motif in the receiver cheeks.
        for i in 0..14 {
            let x = -680. + i as f32 * 6.;
            let height = 3. + ((i as f32 * 0.63).sin() * 10.).abs();
            m.panel(
                at(x, -26., 23.1),
                Vec3::new(2.1, height, 0.9),
                if i % 4 == 1 { light } else { metal },
            );
        }
        m.panel(at(-746., 17., 7.), Vec3::new(19., 15., 6.), BLACK);
        m.tube(at(-756., 21., 6.8), at(-754., 21., 6.8), 1.7, light);
    }
    // Rearward-facing VU meter, with a ceramic bezel on the second channel.
    m.tube(
        Vec3::new(-746., -9., -11.),
        Vec3::new(-746., -9., -37.),
        8.,
        BLACK,
    );
    gauge(m, Vec3::new(-746., -9., -37.), light);
    if up {
        m.tube(
            Vec3::new(-746., -9., 11.),
            Vec3::new(-746., -9., 37.),
            8.,
            BLACK,
        );
        gauge(m, Vec3::new(-746., -9., 37.), light);
        m.panel(Vec3::new(-747., -23., 36.), Vec3::new(9., 3., 24.), BONE);
    }
    cheek(
        m,
        0.,
        44.,
        3.5,
        &[
            (-676., -38.),
            (-570., -34.),
            (-577., -53.),
            (-653., -57.),
            (-671., -48.),
        ],
        BLACK,
    );
}

fn cassette(up: bool, light: u32, paint: u32, metal: u32) -> Mesh {
    let mut m = Model::default();
    let heel = if up { -181. } else { -146. };
    let count = if up { 4 } else { 2 };
    cheek(
        &mut m,
        0.,
        26.,
        3.,
        &[
            (-655., -45.),
            (-584., -45.),
            (-575., heel + 11.),
            (-583., heel),
            (-641., heel),
            (-649., heel + 12.),
        ],
        BLACK,
    );
    // Tuning forks ride in paired windows; a rubber bumper protects the
    // charged ceramic columns when the cassette is dropped.
    for side in [-1., 1.] {
        for i in 0..count {
            let x = -649. + (i as f32 + 0.5) * 60. / count as f32;
            let at = |u, t| Vec3::new(x + u + 7. * t, -58. + (heel + 71.) * t, side * 14.);
            let half = if up { 4. } else { 8. };
            trim(
                &mut m,
                &[
                    at(-half, 0.),
                    at(-half, 0.88),
                    at(0., 1.),
                    at(half, 0.88),
                    at(half, 0.),
                ],
                2.4,
                metal,
            );
            trim(&mut m, &[at(0., 0.06), at(0., 0.82)], 2.5, light);
        }
        m.panel(
            Vec3::new(-613., heel + 16., side * 15.),
            Vec3::new(68., 9., 5.),
            paint,
        );
    }
    m.panel(
        Vec3::new(-610., heel + 4., 0.),
        Vec3::new(77., 10., 37.),
        RUBBER,
    );
    m.panel(
        Vec3::new(-610., heel + 10., 0.),
        Vec3::new(74., 3., 35.),
        metal,
    );
    m.build()
}

fn pipe(m: &mut Model, light: u32, paint: u32, metal: u32) {
    sleeve(m, -613., -217., 15., 9., BLACK);
    sleeve(m, -608., -565., 18., 12., metal);
    sleeve(m, -561., -308., 18.6, 14., paint);
    // Twin bent coolant lines feed the phase chopper at its lower shoulder.
    for side in [-1., 1.] {
        let at = |x, y, z: f32| Vec3::new(x, y, z * side);
        trim(
            m,
            &[
                at(-584., -23., 18.),
                at(-551., -15., 22.),
                at(-373., -15., 22.),
                at(-294., -16., 24.),
                at(-256., -26., 25.),
                at(-201., -26., 20.),
            ],
            3.5,
            metal,
        );
        for i in 0..9 {
            let x = -531. + i as f32 * 19.;
            trim(
                m,
                &[
                    at(x, -16., 21.),
                    at(x + 2., -30., 23.),
                    at(x + 8., -50., 18.),
                    at(x + 11., -57., 9.),
                ],
                3.9,
                BLACK,
            );
        }
        trim(
            m,
            &[
                at(-534., 3., 18.),
                at(-511., 6., 18.),
                at(-378., 6., 18.),
                at(-351., 2., 18.),
            ],
            1.7,
            metal,
        );
    }
    cheek(
        m,
        0.,
        39.,
        5.,
        &[
            (-555., -15.),
            (-526., -7.),
            (-368., -7.),
            (-336., -16.),
            (-353., -44.),
            (-387., -56.),
            (-508., -57.),
            (-544., -45.),
        ],
        RUBBER,
    );
    // Telescoping connection from the bore to the lowered rotor centre.
    bell(
        m,
        &[
            (-313., 0., 13.),
            (-313., 0., 18.),
            (-293., 0., 19.),
            (-249., -8., 24.),
            (-222., -13., 30.),
            (-211., -13., 29.),
            (-205., -13., 24.),
            (-205., -13., 12.),
            (-250., -8., 11.),
            (-300., 0., 10.),
            (-313., 0., 13.),
        ],
        paint,
    );
    for x in [-302., -290., -278.] {
        sleeve(m, x, x + 4., 20., 15., metal);
    }
    m.panel(Vec3::new(-292., 21., 0.), Vec3::new(14., 8., 4.), BLACK);
    m.panel(Vec3::new(-299.2, 23.3, 0.), Vec3::new(0.7, 3.3, 2.1), light);
}

fn chopper(up: bool, light: u32, metal: u32) -> Mesh {
    let mut m = Model::default();
    let axis = |x| Vec3::new(x, -13., 0.);
    m.tube(axis(-214.), axis(-112.), 20., BLACK);
    m.tube(axis(-202.), axis(-139.), 23., light);
    for x in [-205., -144.] {
        m.add(
            winding(27., 3.6, axis(x)),
            Vec3::ZERO,
            Quat::IDENTITY,
            metal,
        );
    }
    // Skewed, mechanically indexed louvers interrupt the luminous band.
    let count = if up { 15 } else { 10 };
    for i in 0..count {
        let q = Quat::from_rotation_x(TAU * i as f32 / count as f32);
        let p = axis(-174.) + q * Vec3::Y * 26.;
        let tilt = q * Quat::from_rotation_y(0.15);
        m.add(
            Cuboid::new(65., 7., if up { 6.5 } else { 10. }).into(),
            p,
            tilt,
            if i % 3 == 0 { metal } else { BLUED },
        );
        if up {
            m.add(
                Cuboid::new(36., 1.4, 1.7).into(),
                p + q * Vec3::Y * 3.6,
                tilt,
                light,
            );
        }
    }
    m.build()
}

fn horn(up: bool, light: u32, paint: u32, metal: u32) -> Mesh {
    let mut m = Model::default();
    // The bell flares *below* the sight line. Its developed inner skin is
    // independently shaded, including the throat and rolled return lip.
    let mouth = if up { 77. } else { 68. };
    let path = |t: f32| {
        let r = 24. + (mouth - 24.) * t.powi(3);
        (-119. + 188. * t, 12. - r, r)
    };
    let mut outside = vec![(-130., -13., 19.), (-130., -13., 24.), (-127., -13., 26.)];
    let mut inside = Vec::new();
    for j in 0..=14 {
        let (x, y, r) = path(j as f32 / 14.);
        outside.push((x, y, r));
        inside.push((x, y, r - 4.));
    }
    bell(&mut m, &outside, paint);
    inside.reverse();
    inside.push((-130., -13., 19.));
    bell(&mut m, &inside, BLACK);
    let cy = 12. - mouth;
    bell(
        &mut m,
        &[
            (62., cy, mouth - 5.),
            (65., cy, mouth + 2.),
            (70., cy, mouth + 4.),
            (74., cy, mouth + 2.),
            (76., cy, mouth - 1.),
            (74., cy, mouth - 5.),
            (69., cy, mouth - 6.),
            (62., cy, mouth - 5.),
        ],
        metal,
    );
    for (t, radius, finish) in [
        (0.04, 3.7, metal),
        (0.12, 2., light),
        (0.54, 2.5, metal),
        (0.93, 2.5, light),
    ] {
        let (x, y, r) = path(t);
        m.add(
            winding(r, radius, Vec3::new(x, y, 0.)),
            Vec3::ZERO,
            Quat::IDENTITY,
            finish,
        );
    }
    let count = if up { 16 } else { 10 };
    for n in 0..count {
        let rot = Quat::from_rotation_x(TAU * (n as f32 + 0.5) / count as f32);
        let meridian: Vec<Vec3> = (0..=10)
            .map(|j| {
                let (x, y, r) = path(0.06 + 0.094 * j as f32);
                Vec3::new(x, y, 0.) + rot * Vec3::Y * (r + 0.4)
            })
            .collect();
        trim(
            &mut m,
            &meridian,
            if up { 1.65 } else { 2.15 },
            if up && n % 2 == 1 { light } else { metal },
        );
    }
    // Phase plug and four supports sit inside the actual hollow bell.
    let centre = Vec3::new(54., cy, 0.);
    for axis in [Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z] {
        trim(
            &mut m,
            &[
                centre + axis * 9.,
                centre + axis * 27.,
                Vec3::new(72., cy, 0.) + axis * (mouth - 4.),
            ],
            2.,
            metal,
        );
    }
    m.tube(centre - Vec3::X * 14., centre + Vec3::X * 7., 14., BLUED);
    m.tube(centre + Vec3::X * 7., centre + Vec3::X * 9., 11., light);
    m.add(
        winding(13., 1.6, centre + Vec3::X * 8.),
        Vec3::ZERO,
        Quat::IDENTITY,
        metal,
    );
    m.build()
}
