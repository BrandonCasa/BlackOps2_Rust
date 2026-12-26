use super::*;

const MAX_MPH: f32 = 25.;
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
                && name == "BUS_START"
                && nodes
                    .iter()
                    .filter(|n| matches!(n.event, Event::Stop(_)))
                    .count()
                    == 5,
            "incomplete TranZit bus path"
        );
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
    fn next(&self) -> usize {
        if self.cursor + 1 == self.nodes.len() {
            self.loop_start
        } else {
            self.cursor + 1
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
        self.cursor = self.next();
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
            self.segment = 0.;
        }
        (node.event, node.voice.clone())
    }
    pub(super) fn pose(&self) -> Transform {
        let a = &self.nodes[self.cursor];
        let b = &self.nodes[self.next()];
        let t = (self.segment / a.length).min(1.);
        let t2 = t * t;
        let p = b.position - a.position;
        let m0 = a.tangent * a.length;
        let m1 = b.tangent * a.length;
        let pos =
            a.position + p * t2 * (3. - 2. * t) + m0 * t * (1. - t).powi(2) + m1 * t2 * (t - 1.);
        let forward =
            (p * (6. * t - 6. * t2) + m0 * (3. * t2 - 4. * t + 1.) + m1 * (3. * t2 - 2. * t))
                .normalize_or(a.tangent);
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
