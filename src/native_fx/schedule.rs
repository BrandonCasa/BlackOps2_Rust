//! Schedule in authored milliseconds. A long-running one-millisecond loop can
//! stop advancing entirely when its time is accumulated in f32 seconds.
use super::*;

impl Emitter {
    pub(super) fn initialize(
        &mut self,
        effect: &SourceEffect,
        catalog: &Catalog,
        now_ms: f64,
        traced_beam: bool,
    ) {
        let start = now_ms - self.elapsed_ms.min(0.);
        let start_ms = *self.start_ms.get_or_insert(start as u32);
        self.seed = u64::from((crate::gameplay::random::NativeRandom(start_ms).high() * 479) >> 15);
        let start = self.previous.map(|pose| pose.translation);
        self.schedules.reserve_exact(effect.elements.len());
        for e in &effect.elements {
            let next_ms = f64::from(integer_range(e.delay_ms, catalog, self.seed, 12));
            let limit = match e.spawn {
                _ if traced_beam
                    && e.visuals
                        .iter()
                        .flatten()
                        .any(|v| v.material.as_deref() == Some("gfx_fxt_light_ray_spot")) =>
                {
                    0
                }
                Spawn::Loop { count, .. } => count,
                Spawn::Once { count } => {
                    integer_range(count, catalog, self.seed, 13).max(0.) as u32
                }
            };
            self.schedules.push(ElementSchedule {
                next_ms,
                limit,
                trail_start: start,
                ..default()
            });
        }
    }
    pub(super) fn finished(&self, effect: &SourceEffect) -> bool {
        effect.elements.iter().enumerate().all(|(i, element)| {
            let schedule = &self.schedules[i];
            if let Some(end) = effect.loop_end_ms(i) {
                if element.kind == 5 {
                    return self.elapsed_ms >= end;
                }
                if schedule.next_ms > end {
                    return true;
                }
            }
            schedule.count >= schedule.limit
        })
    }
}

pub(super) fn schedule_element(
    emitter: &mut Emitter,
    effect: &SourceEffect,
    element: &Element,
    index: usize,
    current: Transform,
    delta_ms: f64,
    catalog: &Catalog,
    final_frame: bool,
    births: &mut Vec<f64>,
) {
    let state = &mut emitter.schedules[index];
    let now = emitter.elapsed_ms;
    if element.kind == 5 || element.sprite_spacing.is_some() {
        let Some(split_distance) = element.split_distance() else {
            return;
        };
        if let Some(previous) = emitter.previous {
            let distance = previous.translation.distance(current.translation);
            state.trail_births(
                now,
                delta_ms,
                distance,
                split_distance * 0.0254,
                final_frame,
                births,
            );
        } else {
            births.push(now);
        }
        state.count = state.count.wrapping_add(births.len() as u32);
        return;
    }

    let gap = now - state.next_ms;
    if gap > 128.
        && let Spawn::Loop { interval_ms, .. } = element.spawn
        && interval_ms > 0
    {
        let life = max_element_life(element, false, catalog, gap as f32, &mut Vec::new());
        let cutoff = now - f64::from(life) - 1.;
        let step = f64::from(interval_ms);
        let skip = ((cutoff - state.next_ms) / step).ceil() as u32;
        let skip = skip.min(state.limit - state.count);
        state.count += skip;
        state.next_ms += f64::from(skip) * step;
    }
    let end = effect.loop_end_ms(index).map_or(now, |end| now.min(end));
    while state.count < state.limit && state.next_ms <= end {
        births.push(state.next_ms);
        state.count += 1;
        match element.spawn {
            Spawn::Once { .. } => {}
            Spawn::Loop { interval_ms: 0, .. } => break,
            Spawn::Loop { interval_ms, .. } => state.next_ms += f64::from(interval_ms),
        }
    }
}

impl SourceEffect {
    pub(super) fn loop_end_ms(&self, index: usize) -> Option<f64> {
        (index < self.looping_count && self.looping_life_ms > 0.)
            .then_some(f64::from(self.looping_life_ms))
    }
}

impl ElementSchedule {
    fn trail_births(
        &mut self,
        now: f64,
        delta: f64,
        distance: f32,
        step: f32,
        final_frame: bool,
        births: &mut Vec<f64>,
    ) {
        if !distance.is_finite() || !step.is_finite() || distance <= 0. || step <= 0. {
            return;
        }
        // Keep only the distance since the last split. Total travel grows
        // without bound, but the next split always lies within one step.
        let (distance, step) = (f64::from(distance), f64::from(step));
        let total = self.trail_remainder + distance;
        let count = (total / step).floor();
        // A teleport or corrupt split size can imply billions of births in
        // one update. Break the ribbon at an unrepresentable Uint16 span.
        if count > f64::from(u16::MAX) {
            warn_once!("FX trail movement exceeds a Uint16 strip");
            self.trail_start = None;
            self.trail_remainder = 0.;
            return;
        }
        for index in 1..=count as u32 {
            let along = f64::from(index) * step - self.trail_remainder;
            births.push(now - delta + delta * (along / distance));
        }
        self.trail_remainder = (total - count * step).max(0.);
        if final_frame && self.trail_remainder > f64::from(f32::EPSILON) {
            births.push(now);
        }
    }
}

fn max_element_life<'a>(
    element: &'a Element,
    include_loops: bool,
    catalog: &'a Catalog,
    cap: f32,
    stack: &mut Vec<&'a str>,
) -> f32 {
    if element.kind == 5 {
        return cap;
    }
    let mut life = element.delay_ms.base
        + element.delay_ms.amplitude
        + element.life_ms.base
        + element.life_ms.amplitude;
    if include_loops && let Spawn::Loop { count, interval_ms } = element.spawn {
        life += count.saturating_sub(1) as f32 * interval_ms as f32;
    }
    if life >= cap {
        return cap;
    }
    let own_life = life;
    let children = element
        .visuals
        .iter()
        .flatten()
        .filter_map(|v| v.effect.as_ref())
        .map(|name| (name, 0.))
        .chain(
            [
                &element.effect_on_impact,
                &element.effect_on_death,
                &element.effect_emitted,
                &element.effect_attached,
            ]
            .into_iter()
            .flatten()
            .map(|name| (name, own_life)),
        );
    for (name, offset) in children {
        let name = name.trim_start_matches(',');
        if stack.contains(&name) {
            return cap;
        }
        stack.push(name);
        for child in &catalog.effects[name].elements {
            life = life.max(offset + max_element_life(child, true, catalog, cap, stack));
            if life >= cap {
                stack.pop();
                return cap;
            }
        }
        stack.pop();
    }
    life
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loop_births(
        now: f64,
        next: f64,
        interval: u32,
        limit: u32,
        end: f32,
    ) -> (Vec<f64>, ElementSchedule) {
        let catalog = &*crate::test_support::FX;
        let mut element =
            catalog.effects["weapon/muzzleflashes/fx_muz_lg_gas_flash_1p"].elements[0].clone();
        element.spawn = Spawn::Loop {
            interval_ms: interval,
            count: limit,
        };
        let effect = SourceEffect {
            elements: vec![element],
            looping_count: 1,
            looping_life_ms: end,
            non_looping_life_ms: 0.,
            flags: 0,
        };
        let mut emitter = Emitter {
            elapsed_ms: now,
            schedules: vec![ElementSchedule {
                next_ms: next,
                limit,
                ..default()
            }],
            ..default()
        };
        let mut births = Vec::new();
        schedule_element(
            &mut emitter,
            &effect,
            &effect.elements[0],
            0,
            Transform::IDENTITY,
            16.,
            catalog,
            false,
            &mut births,
        );
        (births, emitter.schedules.pop().unwrap())
    }

    #[test]
    fn millisecond_events_advance_in_long_sessions() {
        // At 32768 seconds the old f32 increment rounded back to the same time.
        for start in [0., 32_768_000., 86_400_000.] {
            let (births, state) = loop_births(start + 2., start, 1, 10, 0.);
            assert_eq!(births, [start, start + 1., start + 2.]);
            assert_eq!(state.next_ms, start + 3.);
        }
    }

    #[test]
    fn loop_boundaries_are_inclusive_and_zero_interval_runs_once_per_frame() {
        assert_eq!(loop_births(100., 10., 20, 8, 50.).0, [10., 30., 50.]);
        assert_eq!(loop_births(100., 10., 20, 2, 0.).0, [10., 30.]);
        assert_eq!(loop_births(100., 10., 0, 8, 0.).0, [10.]);
        let (births, state) = loop_births(60_000., 0., 10, 8, 0.);
        assert!(births.is_empty());
        assert_eq!(state.count, 8);
    }

    #[test]
    fn trail_splits_carry_across_frames_and_do_not_double_emit_the_tip() {
        let mut state = ElementSchedule::default();
        let mut births = Vec::new();
        state.trail_births(4., 4., 1., 2., false, &mut births);
        state.trail_births(16., 12., 3., 2., true, &mut births);
        assert_eq!(births, [8., 16.]);
        assert_eq!(state.trail_remainder, 0.);
        births.clear();
        state.trail_births(28., 12., 3., 2., true, &mut births);
        assert_eq!(births, [24., 28.]);
        assert_eq!(state.trail_remainder, 1.);
        for (distance, step) in [(0., 1.), (1., 0.), (f32::INFINITY, 1.), (1., f32::NAN)] {
            state.trail_births(32., 4., distance, step, true, &mut births);
        }
        assert_eq!(births, [24., 28.]);
        state.trail_start = Some(Vec3::ZERO);
        state.trail_births(40., 8., f32::MAX, 0.5, false, &mut births);
        assert_eq!(births, [24., 28.]);
        assert!(state.trail_start.is_none());
        assert_eq!(state.trail_remainder, 0.);
        state.trail_births(48., 8., 1., 1., true, &mut births);
        assert_eq!(births, [24., 28., 48.]);
    }
}
