use std::collections::VecDeque;

#[cfg(test)]
mod tests;

/// Consume one command per fixed step so taps survive a burst of TCP packets.
/// Longer stalls favor the player's latest intent over replaying stale input.
#[derive(Default)]
pub(crate) struct InputBuffer<I> {
    queue: VecDeque<I>,
    silent: f32,
}

impl<I> InputBuffer<I> {
    pub(crate) fn push(&mut self, input: I) {
        if self.queue.len() == 4 {
            self.queue.pop_front();
        }
        self.queue.push_back(input);
    }

    pub(crate) fn sample(&mut self, dt: f32) -> Option<I> {
        if let Some(input) = self.queue.pop_front() {
            self.silent = 0.;
            Some(input)
        } else {
            self.silent += dt;
            None
        }
    }

    pub(crate) fn stale(&self) -> bool {
        self.silent > 0.25
    }
}
