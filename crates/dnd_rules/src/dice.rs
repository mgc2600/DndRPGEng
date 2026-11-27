/// Small deterministic random number generator (SplitMix64).
/// Seeded explicitly so tests and replays are reproducible.
#[derive(Clone, Debug)]
pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Roll one die: 1..=sides.
    pub fn roll(&mut self, sides: u32) -> u32 {
        assert!(sides > 0, "a die needs at least one side");
        (self.next_u64() % sides as u64) as u32 + 1
    }

    /// Roll `count` dice and add them: roll_many(2, 6) is 2d6.
    pub fn roll_many(&mut self, count: u32, sides: u32) -> u32 {
        (0..count).map(|_| self.roll(sides)).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_rolls() {
        let (mut a, mut b) = (Rng::new(42), Rng::new(42));
        for _ in 0..100 {
            assert_eq!(a.roll(20), b.roll(20));
        }
    }

    #[test]
    fn d20_stays_in_range() {
        let mut rng = Rng::new(1);
        for _ in 0..10_000 {
            assert!((1..=20).contains(&rng.roll(20)));
        }
    }

    #[test]
    fn d6_is_roughly_uniform() {
        let mut rng = Rng::new(7);
        let mut counts = [0u32; 6];
        for _ in 0..6_000 {
            counts[rng.roll(6) as usize - 1] += 1;
        }
        for c in counts {
            assert!((800..=1200).contains(&c), "counts = {counts:?}");
        }
    }

    #[test]
    fn roll_many_sums_dice() {
        let mut rng = Rng::new(3);
        for _ in 0..1_000 {
            assert!((2..=12).contains(&rng.roll_many(2, 6)));
        }
    }
}
