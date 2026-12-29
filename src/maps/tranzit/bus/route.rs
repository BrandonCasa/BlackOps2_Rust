use super::*;

const MAX_MPH: f32 = 25.;
// Distance between the front and rear wheel joints in the vehicle model.
const WHEELBASE: f32 = 275.368 * INCH;
// T6 G_Scr_VehicleSetSpeed (0x59ed20) uses this scale for speed and both rates.
const MPH: f32 = 17.6 * INCH;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Stop {
    Depot,
    Diner,
    Farm,
    Power,
    Town,
}
impl Stop {
    pub(super) fn mph(self) -> f32 {
        match self {
            Self::Depot | Self::Power => 19.,
            Self::Diner | Self::Town => 18.,
            Self::Farm => 26.,
        }
    }
    pub(super) fn arrival(self) -> &'static str {
        match self {
            Self::Depot => "station",
            Self::Diner => "diner",
            Self::Farm => "farm",
            Self::Power => "power",
            Self::Town => "town",
        }
    }
    pub(super) fn nearby(self, access: &ZoneAccess) -> bool {
        let zones: &[&str] = match self {
            Self::Depot => &[
                "station_ext",
                "trans_1",
                "pri",
                "pri2",
                "amb_bridge",
                "trans_2b",
            ],
            Self::Diner => &[
                "gas",
                "trans_2",
                "amb_tunnel",
                "gar",
                "trans_diner",
                "trans_diner2",
                "diner_roof",
                "din",
                "roadside_west",
                "roadside_east",
                "trans_3",
            ],
            Self::Farm => &[
                "far",
                "amb_forest",
                "far_ext",
                "farm_house",
                "brn",
                "trans_5",
                "trans_6",
            ],
            Self::Power => &[
                "pow",
                "trans_6",
                "amb_cornfield",
                "trans_7",
                "pow_ext1",
                "prr",
                "pcr",
                "pow_warehouse",
            ],
            Self::Town => &[
                "town_north",
                "trans_8",
                "amb_power2town",
                "tbu",
                "town_church",
                "bar",
                "town_east",
                "tow",
                "ban",
                "ban_vault",
                "town_west",
                "town_west2",
                "town_barber",
                "town_south",
                "trans_9",
            ],
        };
        access.occupied.iter().any(|z| {
            z.0.strip_prefix("zone.")
                .is_some_and(|s| zones.contains(&s))
        })
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Event {
    None,
    Stop(Stop),
    Lava(bool),
    Scrape,
    Fog,
    Signal(bool),
    Arriving,
    Bridge,
}

#[derive(Clone)]
pub(super) enum Voice {
    Location(String),
    Ride,
    Tunnel,
    Approaching(&'static str),
}
#[derive(Clone, Copy)]
struct Speed {
    target: f32,
    accel: f32,
    decel: f32,
}
impl Speed {
    fn new(target: f32, accel: f32, decel: f32) -> Self {
        Self {
            target: target.clamp(0., MAX_MPH),
            accel,
            decel,
        }
    }
}

struct Node {
    position: Vec3,
    tangent: Vec3,
    length: f32,
    speed: Option<Speed>,
    event: Event,
    voice: Option<Voice>,
}
impl Node {
    // A long vehicle rounds a corner before its rear axle reaches the
    // waypoint. Sample both legs equally, up to one wheelbase each way.
    fn round_corner(&mut self, previous: Vec3, next: Vec3) {
        if matches!(self.event, Event::Stop(_)) {
            return;
        }
        let incoming = (previous - self.position).with_y(0.);
        let outgoing = (next - self.position).with_y(0.);
        let span = WHEELBASE.min(incoming.length()).min(outgoing.length());
        self.position +=
            (incoming.normalize_or_zero() + outgoing.normalize_or_zero()) * (span / 3.);
    }

    fn parse(site: &Site, spawn: bool) -> Self {
        let noteworthy = site.get("script_noteworthy");
        let cue = site.get("script_string");
        let mph = site.get("script_float").parse().ok();
        let speed = match (noteworthy, cue) {
            (_, "arrival_slowdown") => Some(Speed::new(4., 5., 2.5)),
            (_, "arrival_slowdown_fast") => Some(Speed::new(4., 15., 7.5)),
            ("arriving", _) => None,
            ("slow_down", _) => Some(Speed::new(mph.unwrap_or(10.), 80., 5.)),
            ("resume_speed", _) => Some(Speed::new(mph.unwrap_or(12.), 60., 60.)),
            _ => None,
        };
        let event = match noteworthy {
            "depot" => Event::Stop(Stop::Depot),
            "diner" => Event::Stop(Stop::Diner),
            "farm" => Event::Stop(Stop::Farm),
            "power" => Event::Stop(Stop::Power),
            "town" => Event::Stop(Stop::Town),
            "start_lava" => Event::Lava(true),
            "stop_lava" => Event::Lava(false),
            "bus_scrape" => Event::Scrape,
            "turn_signal_left" => Event::Signal(true),
            "turn_signal_right" => Event::Signal(false),
            "arriving" => Event::Arriving,
            "bridge" => Event::Bridge,
            "enter_transition" => Event::Fog,
            _ => Event::None,
        };
        let voice = match cue {
            text if text.starts_with("map_") => Some(Voice::Location(text.to_owned())),
            "vox_ride_generic" | "vox_generic_ride" => Some(Voice::Ride),
            "vox_exit_tunnel" => Some(Voice::Tunnel),
            "vox_forest1" => Some(Voice::Approaching("1forest")),
            "vox_forest2" => Some(Voice::Approaching("2forest")),
            "vox_cornfield" => Some(Voice::Approaching("corn")),
            _ => None,
        };
        let position = site.pose.translation
            - if spawn {
                Vec3::ZERO
            } else {
                Vec3::Y * (27. * INCH)
            };
        let tangent =
            if spawn || (matches!(event, Event::Stop(_)) && !site.get("angles").is_empty()) {
                site.pose.rotation * Vec3::X
            } else {
                Vec3::ZERO
            };
        Self {
            position,
            tangent,
            length: 0.,
            speed,
            event,
            voice,
        }
    }
}

pub(super) struct Route {
    nodes: Vec<Node>,
    loop_start: usize,
    cursor: usize,
    segment: f32,
    speed: Speed,
    pub mph: f32,
    pub travelled: f32,
    pub laps: u32,
}

impl Route {
    pub(super) fn load(game: &GameDefinition) -> Self {
        let labels: std::collections::BTreeMap<_, _> = game
            .sites
            .iter()
            .filter(|s| s.class().starts_with("info_vehicle_node"))
            .map(|s| (s.get("targetname"), s))
            .collect();
        let mut nodes = vec![Node::parse(game.site("the_bus"), true)];
        let mut name = "BUS_OPENING";
        let mut loop_start = 0;
        while let Some(site) = labels.get(name) {
            // opening_end_path and BUS_START occupy the same stop.
            if site.get("script_noteworthy") == "opening_end_path" {
                assert_eq!(loop_start, 0, "bus route re-enters the opening path");
                loop_start = nodes.len();
                name = "BUS_START";
                continue;
            }
            nodes.push(Node::parse(site, false));
            name = site.get("target");
            if name == "BUS_START" {
                break;
            }
            assert!(
                nodes.len() <= labels.len() + 1,
                "bus route contains a premature cycle"
            );
        }
        assert!(
            loop_start > 0
                && loop_start < nodes.len()
                && name == "BUS_START"
                && nodes
                    .iter()
                    .filter(|n| matches!(n.event, Event::Stop(_)))
                    .count()
                    == 5,
            "incomplete TranZit bus path"
        );
        let mut previous = nodes[0].position;
        for i in 1..nodes.len() {
            let next = nodes.get(i + 1).unwrap_or(&nodes[loop_start]).position;
            let original = nodes[i].position;
            nodes[i].round_corner(previous, next);
            previous = original;
        }
        for i in 0..nodes.len() {
            let next = nodes.get(i + 1).unwrap_or(&nodes[loop_start]).position;
            let previous = nodes[i.saturating_sub(1)].position;
            let p = nodes[i].position;
            nodes[i].length = p.distance(next).max(0.001);
            if nodes[i].tangent == Vec3::ZERO {
                nodes[i].tangent = ((p - previous).normalize_or_zero()
                    + (next - p).normalize_or_zero())
                .normalize_or_zero();
            }
        }
        Self {
            nodes,
            loop_start,
            cursor: 0,
            segment: 0.,
            speed: Speed::new(12., 10., 30.),
            mph: 0.,
            travelled: 0.,
            laps: 0,
        }
    }
    fn next(&self, cursor: usize) -> usize {
        if cursor + 1 == self.nodes.len() {
            self.loop_start
        } else {
            cursor + 1
        }
    }
    pub(super) fn depart(&mut self, stop: Stop) {
        self.speed = Speed::new(stop.mph(), 1., 30.);
    }
    pub(super) fn pause(&mut self) {
        self.mph = 0.;
    }
    pub(super) fn advance(&mut self, dt: f32, disabled: bool) -> (Event, Option<Voice>) {
        let target = if disabled { 0. } else { self.speed.target };
        let rate = if disabled {
            30.
        } else if target > self.mph {
            self.speed.accel
        } else {
            self.speed.decel
        };
        let prev = self.mph;
        self.mph += (target - prev).clamp(-rate * dt, rate * dt);
        let span = 0.5 * (prev + self.mph) * MPH * dt;
        self.travelled += span;
        self.segment += span;
        let length = self.nodes[self.cursor].length;
        if self.segment < length {
            return (Event::None, None);
        }
        self.segment -= length;
        self.cursor = self.next(self.cursor);
        if self.cursor == self.loop_start {
            self.laps += 1
        }
        let node = &self.nodes[self.cursor];
        if let Some(speed) = node.speed {
            self.speed = speed
        }
        if node.event == Event::Arriving {
            self.speed = Speed::new(5., self.speed.accel, self.speed.accel * 0.5);
        }
        if matches!(node.event, Event::Stop(_)) {
            self.travelled -= self.segment;
            self.segment = 0.;
        }
        (node.event, node.voice.clone())
    }
    fn point(&self, mut distance: f32) -> Vec3 {
        let mut i = self.cursor;
        while distance > self.nodes[i].length {
            distance -= self.nodes[i].length;
            i = self.next(i);
        }
        let a = &self.nodes[i];
        let b = &self.nodes[self.next(i)];
        let t = distance / a.length;
        let t2 = t * t;
        let p = b.position - a.position;
        let m0 = a.tangent * a.length;
        let m1 = b.tangent * a.length;
        a.position + p * t2 * (3. - 2. * t) + m0 * t * (1. - t).powi(2) + m1 * t2 * (t - 1.)
    }
    pub(super) fn pose(&self) -> Transform {
        let a = &self.nodes[self.cursor];
        let b = &self.nodes[self.next(self.cursor)];
        let pos = self.point(self.segment);
        let front = self.point(self.segment + WHEELBASE);
        let mut forward = (front - pos).normalize_or(a.tangent);

        // Keep each stop's alignment as both axles enter and leave the platform.
        let stop = if self.cursor == 0 || matches!(a.event, Event::Stop(_)) {
            Some((a.tangent, self.segment))
        } else if matches!(b.event, Event::Stop(_)) {
            Some((b.tangent, a.length - self.segment))
        } else {
            None
        };
        if let Some((heading, distance)) = stop {
            let t = (distance / WHEELBASE.min(a.length)).clamp(0., 1.);
            forward = heading
                .lerp(forward, t * t * (3. - 2. * t))
                .normalize_or(heading);
        }
        let right = forward.cross(Vec3::Y).normalize_or_zero();
        let up = right.cross(forward);
        Transform::from_translation(pos)
            .with_rotation(Quat::from_mat3(&Mat3::from_cols(forward, up, right)))
    }
    #[cfg(feature = "dev-tools")]
    pub(super) fn index(&self) -> usize {
        self.cursor
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[should_panic(expected = "re-enters the opening path")]
    fn loop_cannot_restart_the_opening_sequence() {
        let game = crate::maps::sites::path_fixture(&[
            ("the_bus", "", ""),
            ("BUS_OPENING", "", "opening_end_path"),
            ("BUS_START", "", "opening_end_path"),
        ]);
        Route::load(&game);
    }

    #[test]
    fn opening_waypoint_is_replaced_by_the_first_loop_stop() {
        let game = crate::maps::sites::path_fixture(&[
            ("the_bus", "", ""),
            ("BUS_OPENING", "end", ""),
            ("end", "", "opening_end_path"),
            ("BUS_START", "b", "depot"),
            ("b", "c", "diner"),
            ("c", "d", "farm"),
            ("d", "e", "power"),
            ("e", "BUS_START", "town"),
        ]);
        let route = Route::load(&game);
        assert_eq!(route.nodes.len(), 7);
        assert_eq!(route.next(6), 2);
        assert!(route.nodes[2].event == Event::Stop(Stop::Depot));
    }

    #[test]
    fn rounding_a_bend_preserves_the_grade_straights_and_stops() {
        let mut node = Node {
            position: Vec3::Y,
            tangent: Vec3::ZERO,
            event: Event::None,
            length: 0.,
            speed: None,
            voice: None,
        };
        node.round_corner(Vec3::NEG_X, Vec3::X * 10.);
        assert_eq!(node.position, Vec3::Y);
        node.round_corner(Vec3::NEG_X * 3., Vec3::Z * 12.);
        assert!(node.position.abs_diff_eq(Vec3::new(-1., 1., 1.), 1e-5));
        node.event = Event::Stop(Stop::Diner);
        let stop = node.position;
        node.round_corner(Vec3::NEG_Z, Vec3::X);
        assert_eq!(node.position, stop);
    }

    #[test]
    fn front_axle_tracks_across_the_loop_seam_and_aligns_at_the_stop() {
        let node = |position, tangent, event| Node {
            position,
            tangent,
            event,
            length: 4.,
            speed: None,
            voice: None,
        };
        let mut route = Route {
            nodes: vec![
                node(Vec3::ZERO, Vec3::X, Event::Stop(Stop::Depot)),
                node(Vec3::X * 4., Vec3::X, Event::None),
                node(Vec3::Z * 8., Vec3::NEG_Z, Event::None),
                node(Vec3::Z * 4., Vec3::NEG_Z, Event::None),
            ],
            loop_start: 0,
            cursor: 2,
            segment: 2.,
            speed: Speed::new(4., 1., 1.),
            mph: 4.,
            travelled: 0.,
            laps: 0,
        };
        let pose = route.pose();
        assert!(pose.local_x().x > 0.);
        route.cursor = 3;
        route.segment = 4. - 0.001;
        let before = route.pose();
        assert!(route.advance(1. / 60., false).0 == Event::Stop(Stop::Depot));
        assert_eq!(route.laps, 1);
        let stop = route.pose();
        assert_eq!(stop.translation, Vec3::ZERO);
        assert!(stop.local_x().abs_diff_eq(Vec3::X, 1e-6));
        assert!(before.rotation.angle_between(stop.rotation) < 0.001);
    }
}
