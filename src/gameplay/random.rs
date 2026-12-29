//! Independent random streams used by source effects and by gameplay.
//! The two 15-bit draws have different shifts, even for the same seed.

pub(crate) struct NativeRandom(pub u32);

impl Default for NativeRandom {
    fn default() -> Self {
        // Initial CRT holdrand value.
        Self(1)
    }
}

impl NativeRandom {
    fn advance(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(0x343fd).wrapping_add(0x269ec3);
        self.0
    }

    /// MSVC rand, used for sample selection, barrier effects and clouds.
    pub fn crt(&mut self) -> u32 {
        (self.advance() >> 16) & 32767
    }

    /// The engine uses the top 15 bits for recoil, light pulses and FX seeds.
    pub fn high(&mut self) -> u32 {
        self.advance() >> 17
    }
}

pub(crate) fn next(seed: &mut u64) -> u32 {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
    (*seed >> 32) as u32
}

#[test]
fn source_draws_use_separate_bit_ranges_and_keep_their_own_state() {
    let mut a = NativeRandom::default();
    let mut b = NativeRandom::default();
    for (crt, high) in [
        (41, 20),
        (18467, 25617),
        (6334, 3167),
        (26500, 29634),
        (19169, 25968),
    ] {
        assert_eq!(a.crt(), crt);
        assert_eq!(b.high(), high);
    }
}
