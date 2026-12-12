//! Deterministic shuffling. A student's question and option order must be
//! reproducible from a seed so that reconnecting does not reorder their exam,
//! and so the instructor can see exactly what a student saw.

/// SplitMix64: tiny, fast, and good enough for presentation order. This is not
/// used for anything security-relevant.
struct SplitMix64(u64);

impl SplitMix64 {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in `0..bound` (Lemire's multiply-shift; the bias is negligible
    /// for the list sizes involved).
    fn below(&mut self, bound: usize) -> usize {
        ((self.next() as u128 * bound as u128) >> 64) as usize
    }
}

/// Fisher-Yates shuffle driven by `seed`.
pub fn shuffle<T>(items: &mut [T], seed: u64) {
    let mut rng = SplitMix64(seed);
    for i in (1..items.len()).rev() {
        let j = rng.below(i + 1);
        items.swap(i, j);
    }
}

/// A stable 64-bit seed from a string (FNV-1a). Used to derive a student's
/// shuffle seed from their session token.
pub fn seed_from(s: &str) -> u64 {
    let mut h: u64 = 0xCBF2_9CE4_8422_2325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_order() {
        let mut a: Vec<u32> = (0..20).collect();
        let mut b = a.clone();
        shuffle(&mut a, 42);
        shuffle(&mut b, 42);
        assert_eq!(a, b);
    }

    #[test]
    fn is_a_permutation() {
        let mut a: Vec<u32> = (0..50).collect();
        shuffle(&mut a, 7);
        let mut sorted = a.clone();
        sorted.sort();
        assert_eq!(sorted, (0..50).collect::<Vec<_>>());
        assert_ne!(a, sorted, "50 items should not come back in order");
    }

    #[test]
    fn different_seeds_usually_differ() {
        let base: Vec<u32> = (0..10).collect();
        let distinct: std::collections::HashSet<Vec<u32>> = (0..20)
            .map(|s| {
                let mut v = base.clone();
                shuffle(&mut v, s);
                v
            })
            .collect();
        assert!(distinct.len() > 15);
    }
}
