//! A single fixed-step footprint supplies movement and the floor renderer.
//! Distances are world metres. Growth and drying belong to each impact,
//! including impacts that share an existing wet area.
use super::INCH;
use bevy::prelude::*;

pub(crate) const POOL_LIMIT: usize = 64;
const RADIUS: f32 = 60. * INCH;
const CORE: f32 = 0.06;
const SPREAD_SECONDS: f32 = 0.8;
const JOIN: f32 = 20. * INCH;

#[derive(Clone, Copy)]
pub(crate) struct GooPool {
    pub origin: Vec3,
    pub normal: Vec3,
    pub radius: f32,
    pub age: f32,
    pub remaining: f32,
}

pub(super) struct Spot {
    pub(super) origin: Vec3,
    pub(super) normal: Vec3,
    age: f32,
    life: f32,
}

impl Spot {
    pub(super) fn new(origin: Vec3, normal: Vec3, life: f32) -> Self {
        Self {
            origin,
            normal,
            age: 0.,
            life,
        }
    }

    fn footprint(&self) -> Option<GooPool> {
        let remaining = self.life - self.age;
        if remaining <= 0. {
            return None;
        }
        // The first impact frame is already wet. The fast-moving front
        // decelerates to a stop at the full radius, then drains at expiry.
        let spread = (1. - self.age / SPREAD_SECONDS).max(0.);
        let radius = RADIUS - (RADIUS - CORE) * spread.powi(3);
        let dry = (remaining / 0.75).min(1.);
        let radius = radius * dry * dry * (3. - 2. * dry);
        Some(GooPool {
            origin: self.origin,
            normal: self.normal,
            radius,
            age: self.age,
            remaining,
        })
    }
}

#[derive(Default)]
pub(super) struct Pools {
    impacts: Vec<Spot>,
    wet: Vec<GooPool>,
}

impl super::Goo {
    /// The survival host owns these clocks. Graphical clients project the
    /// same bounded impact list without replaying hits or awarding kills.
    pub(crate) fn sync_pools(&mut self, sources: impl Iterator<Item = (Vec3, Vec3, f32, f32)>) {
        self.spots.impacts.clear();
        self.spots
            .impacts
            .extend(
                sources
                    .take(POOL_LIMIT)
                    .map(|(origin, normal, age, life)| Spot {
                        origin,
                        normal,
                        age,
                        life,
                    }),
            );
        self.spots.advance(0.);
    }

    pub(crate) fn wet_at(&self, feet: Vec3) -> bool {
        self.spots.touches(feet)
    }
}

impl Pools {
    pub(super) fn push(&mut self, spot: Spot) {
        if self.impacts.len() == POOL_LIMIT {
            // Infinite-ammo sessions can exceed a whole loadout. Recycle the
            // soonest expiry while preserving the order of the other splashes.
            let (index, _) = self
                .impacts
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| (a.life - a.age).total_cmp(&(b.life - b.age)))
                .unwrap();
            self.impacts.remove(index);
        }
        self.impacts.push(spot);
        // Impacts arrive after the movement step. Publish the core in the
        // same frame without advancing any of the other impacts' clocks.
        self.advance(0.);
    }

    pub(super) fn len(&self) -> usize {
        self.impacts.len()
    }

    #[cfg(feature = "dev-tools")]
    pub(super) fn centers(&self) -> impl Iterator<Item = [f32; 3]> + '_ {
        self.impacts.iter().map(|s| s.origin.to_array())
    }

    pub(super) fn active(&self) -> impl ExactSizeIterator<Item = GooPool> + '_ {
        self.wet.iter().copied()
    }

    pub(super) fn advance(&mut self, dt: f32) {
        self.wet.clear();
        self.impacts.retain_mut(|spot| {
            spot.age += dt;
            if let Some(pool) = spot.footprint() {
                // Smoothing a disc with itself would expand its edge. Repeated
                // shots only refresh the ripple and keep the larger footprint.
                if let Some(prev) = self
                    .wet
                    .iter_mut()
                    .find(|p| p.origin == pool.origin && p.normal == pool.normal)
                {
                    prev.radius = prev.radius.max(pool.radius);
                    prev.age = prev.age.min(pool.age);
                    prev.remaining = prev.remaining.max(pool.remaining);
                } else {
                    self.wet.push(pool);
                }
            }
            spot.age < spot.life
        });
    }

    pub(super) fn touches(&self, feet: Vec3) -> bool {
        // Match the renderer's two closest signed distances. A third disc
        // cannot keep pushing the edge out at a junction. Compare only on
        // nearby supporting planes so roofs and floors remain independent.
        let mut first = (f32::INFINITY, 0.);
        let mut second = first;
        for p in &self.wet {
            let delta = feet - p.origin;
            if delta.y.abs() >= 48. * INCH || delta.dot(p.normal).abs() >= 6. * INCH {
                continue;
            }
            let sq = delta.xz().length_squared();
            if sq < p.radius * p.radius {
                return true;
            }
            if sq >= (p.radius + JOIN).powi(2) {
                continue;
            }
            let distance = sq.sqrt() - p.radius;
            if distance < first.0 {
                second = first;
                first = (distance, p.radius);
            } else if distance < second.0 {
                second = (distance, p.radius);
            }
        }
        let k = JOIN.min(2. * first.1.min(second.1));
        if k <= 0. {
            return false;
        }
        let blend = (k - (second.0 - first.0)).max(0.);
        first.0 < blend * blend / (4. * k)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn splash(x: f32, life: f32) -> Spot {
        Spot::new(Vec3::X * x, Vec3::Y, life)
    }

    #[test]
    fn wet_core_spreads_from_the_impact_frame_then_recedes_before_expiry() {
        let mut pools = Pools::default();
        pools.push(splash(0., 24.));
        let core = pools.active().next().unwrap();
        assert_eq!(core.age, 0.);
        assert!((core.radius - CORE).abs() < 1e-6);
        assert!(pools.touches(Vec3::ZERO));
        assert!(!pools.touches(Vec3::X * 0.07));
        pools.advance(0.18);
        let early = pools.active().next().unwrap();
        assert!((0.55..0.60).contains(&(early.radius / RADIUS)));
        assert!(pools.touches(Vec3::X * 0.8));
        assert!(!pools.touches(Vec3::X));
        pools.advance(0.27);
        let later = pools.active().next().unwrap();
        assert!((0.89..0.93).contains(&(later.radius / RADIUS)));
        assert!(pools.touches(Vec3::X));
        assert!(!pools.touches(Vec3::X * 1.45));
        pools.advance(0.35);
        assert_eq!(pools.active().next().unwrap().radius, RADIUS);
        assert!(pools.touches(Vec3::X * (RADIUS - 0.001)));
        assert!(!pools.touches(Vec3::X * RADIUS));
        pools.advance(22.9);
        let final_radius = pools.active().next().unwrap().radius;
        assert!(final_radius > 0. && final_radius < RADIUS * 0.5);
        assert!(!pools.touches(Vec3::X));
        pools.advance(0.5);
        assert_eq!(pools.len(), 0);
        assert_eq!(pools.active().len(), 0);
        assert!(!pools.touches(Vec3::ZERO));
    }

    #[test]
    fn neighboring_shots_bridge_a_gap_until_the_older_one_drains() {
        let mut pools = Pools::default();
        pools.push(splash(0., 24.));
        pools.advance(1.);
        let spacing = 3.15;
        pools.push(splash(spacing, 36.));
        pools.advance(1.);
        assert!(spacing > 2. * RADIUS);
        for step in 0..=200 {
            assert!(pools.touches(Vec3::X * (spacing * step as f32 / 200.)));
        }
        let seam = Vec3::X * spacing * 0.5;
        let half_width = ((RADIUS + JOIN / 4.).powi(2) - seam.x.powi(2)).sqrt();
        assert!(pools.touches(seam + Vec3::Z * (half_width - 0.001)));
        assert!(!pools.touches(seam + Vec3::Z * (half_width + 0.001)));
        assert!(!pools.touches(seam + Vec3::Y * 0.2));
        pools.advance(22.5);
        assert_eq!(pools.active().len(), 1);
        assert!(!pools.touches(seam));
        assert!(!pools.touches(Vec3::ZERO));
        assert!(pools.touches(Vec3::X * spacing));
        pools.advance(13.);
        assert_eq!(pools.active().len(), 0);
    }

    #[test]
    fn distant_stacked_and_nearly_dry_pools_do_not_bridge() {
        let mut pools = Pools::default();
        pools.push(splash(0., 24.));
        pools.push(splash(3.4, 24.));
        pools.push(Spot::new(Vec3::new(3.15, 0.5, 0.), Vec3::Y, 24.));
        pools.advance(1.);
        assert!(!pools.touches(Vec3::X * 1.7));
        assert!(!pools.touches(Vec3::X * 1.575));
        assert!(pools.touches(Vec3::new(3.15, 0.5, 0.)));
        assert!(!pools.touches(Vec3::new(3.15, 0.25, 0.)));

        let mut drying = Pools::default();
        drying.push(splash(0., 24.));
        drying.push(splash(0.1, 24.));
        drying.advance(23.99);
        assert!(drying.touches(Vec3::ZERO));
        assert!(!drying.touches(Vec3::X * 0.05));
    }

    #[test]
    fn duplicate_shots_refresh_the_ripple_without_an_extra_rim_or_a_hole() {
        let mut pools = Pools::default();
        pools.push(splash(0., 24.));
        pools.advance(0.25);
        let old_radius = pools.active().next().unwrap().radius;
        pools.push(splash(0., 36.));
        assert_eq!(pools.active().next().unwrap().radius, old_radius);
        for _ in 0..36 {
            let before = pools.active().next().unwrap().radius;
            pools.advance(1. / 64.);
            assert!(pools.active().next().unwrap().radius >= before);
        }
        for _ in 0..=24 * 64 {
            pools.advance(1. / 64.);
            assert_eq!(pools.active().len(), 1);
            assert!(pools.touches(Vec3::X * (RADIUS - 0.001)));
            assert!(!pools.touches(Vec3::X * (RADIUS + 0.001)));
        }
        assert_eq!(pools.len(), 1);
        pools.advance(13.);
        assert_eq!(pools.active().len(), 0);
    }

    #[test]
    fn capacity_recycles_the_first_expiry_and_retains_new_impacts() {
        let mut pools = Pools::default();
        pools.push(splash(0., 36.));
        pools.push(splash(4., 24.));
        for i in 2..=POOL_LIMIT {
            pools.push(splash(4. * i as f32, 36.));
        }
        pools.advance(1.);
        assert_eq!(pools.len(), POOL_LIMIT);
        assert_eq!(pools.active().len(), POOL_LIMIT);
        assert!(pools.touches(Vec3::ZERO));
        assert!(!pools.touches(Vec3::X * 4.));
        assert!(pools.touches(Vec3::X * 4. * POOL_LIMIT as f32));
    }
}
