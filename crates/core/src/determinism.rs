//! The primitives that make a generator's output the same for the same seed, on
//! every platform. Everything here is part of that output: a change to a result
//! changes every world (`docs/adr/0002-rust-workspace-determinism-and-ci-installs.md`).

use std::fmt;

/// SplitMix64. Fills the state of [`Rng`] from one seed.
#[derive(Clone, Debug)]
pub struct SplitMix64(u64);

impl SplitMix64 {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

/// xoshiro256**: the random numbers of every generator.
#[derive(Clone, Debug)]
pub struct Rng([u64; 4]);

impl Rng {
    pub fn from_seed(seed: u64) -> Self {
        let mut fill = SplitMix64::new(seed);
        Self([(); 4].map(|()| fill.next_u64()))
    }

    /// Panics if `state` is all zero: the stream would be zero for ever.
    pub fn from_state(state: [u64; 4]) -> Self {
        assert_ne!(state, [0; 4], "xoshiro256** needs a state that is not zero");
        Self(state)
    }

    pub fn next_u64(&mut self) -> u64 {
        let s = &mut self.0;
        let result = s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = s[1] << 17;
        s[2] ^= s[0];
        s[3] ^= s[1];
        s[1] ^= s[2];
        s[0] ^= s[3];
        s[2] ^= t;
        s[3] = s[3].rotate_left(45);
        result
    }

    /// A number in `[0, 1)`, from the top 53 bits.
    pub fn unit(&mut self) -> f64 {
        const STEP: f64 = 1.0 / (1u64 << 53) as f64;
        (self.next_u64() >> 11) as f64 * STEP
    }

    /// A number in `[0, n)`. Panics if `n` is zero.
    pub fn below(&mut self, n: u64) -> u64 {
        assert_ne!(n, 0, "no number is below zero");
        ((u128::from(self.next_u64()) * u128::from(n)) >> 64) as u64
    }
}

/// SipHash-2-4, fed one byte at a time.
#[derive(Clone, Debug)]
struct Sip {
    v: [u64; 4],
    /// The bytes since the last full word, little-endian.
    tail: u64,
    len: u64,
}

impl Sip {
    fn new(k0: u64, k1: u64) -> Self {
        Self {
            v: [
                k0 ^ 0x736f_6d65_7073_6575,
                k1 ^ 0x646f_7261_6e64_6f6d,
                k0 ^ 0x6c79_6765_6e65_7261,
                k1 ^ 0x7465_6462_7974_6573,
            ],
            tail: 0,
            len: 0,
        }
    }

    fn rounds(&mut self, n: u32) {
        let v = &mut self.v;
        for _ in 0..n {
            v[0] = v[0].wrapping_add(v[1]);
            v[1] = v[1].rotate_left(13) ^ v[0];
            v[0] = v[0].rotate_left(32);
            v[2] = v[2].wrapping_add(v[3]);
            v[3] = v[3].rotate_left(16) ^ v[2];
            v[0] = v[0].wrapping_add(v[3]);
            v[3] = v[3].rotate_left(21) ^ v[0];
            v[2] = v[2].wrapping_add(v[1]);
            v[1] = v[1].rotate_left(17) ^ v[2];
            v[2] = v[2].rotate_left(32);
        }
    }

    fn compress(&mut self, word: u64) {
        self.v[3] ^= word;
        self.rounds(2);
        self.v[0] ^= word;
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.tail |= u64::from(byte) << (8 * (self.len % 8));
            self.len += 1;
            if self.len.is_multiple_of(8) {
                self.compress(self.tail);
                self.tail = 0;
            }
        }
    }

    fn finish(mut self) -> u64 {
        self.compress(self.tail | self.len << 56);
        self.v[2] ^= 0xff;
        self.rounds(4);
        self.v[0] ^ self.v[1] ^ self.v[2] ^ self.v[3]
    }
}

/// SipHash-2-4 of `bytes` under the key `k0`, `k1`.
pub fn siphash24(k0: u64, k1: u64, bytes: &[u8]) -> u64 {
    let mut sip = Sip::new(k0, k1);
    sip.write(bytes);
    sip.finish()
}

/// The fixed key of every hash the core makes: `palimpsest-seed!`.
const KEY: (u64, u64) = (0x7061_6c69_6d70_7365, 0x7374_2d73_6565_6421);

/// The seed for what `generator` makes in `slot` of the entity `parent`, which
/// is a path ID. The generator's version is left out, so a new version changes
/// only what its code changed. Panics if a name holds a NUL: it separates them.
pub fn child_seed(world_seed: u64, parent: &str, generator: &str, slot: &str) -> u64 {
    for name in [parent, generator, slot] {
        assert!(!name.contains('\0'), "a name holds a NUL: {name:?}");
    }
    let mut sip = Sip::new(KEY.0, KEY.1);
    sip.write(&world_seed.to_le_bytes());
    sip.write(parent.as_bytes());
    sip.write(&[0]);
    sip.write(generator.as_bytes());
    sip.write(&[0]);
    sip.write(slot.as_bytes());
    sip.finish()
}

/// A float that is NaN or infinite has no place in hashed content: NaN's bits
/// differ between architectures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NonFinite;

impl fmt::Display for NonFinite {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a float in hashed content is NaN or infinite")
    }
}

impl std::error::Error for NonFinite {}

/// Hashes generated content for golden data. The caller writes each field in a
/// fixed order, and [`len`](Self::len) before the items of a list.
#[derive(Clone, Debug)]
pub struct ContentHasher(Sip);

impl Default for ContentHasher {
    fn default() -> Self {
        Self(Sip::new(KEY.0, KEY.1))
    }
}

impl ContentHasher {
    pub fn u64(&mut self, value: u64) {
        self.0.write(&value.to_le_bytes());
    }

    pub fn i64(&mut self, value: i64) {
        self.0.write(&value.to_le_bytes());
    }

    pub fn f64(&mut self, value: f64) -> Result<(), NonFinite> {
        if !value.is_finite() {
            return Err(NonFinite);
        }
        self.u64(value.to_bits());
        Ok(())
    }

    /// The number of items in the list that follows.
    pub fn len(&mut self, items: usize) {
        self.u64(items as u64);
    }

    pub fn str(&mut self, value: &str) {
        self.len(value.len());
        self.0.write(value.as_bytes());
    }

    /// The hash as golden data holds it: 16 lower-case hex digits.
    pub fn finish(self) -> String {
        format!("{:016x}", self.0.finish())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::{prop_assert, prop_assert_eq, proptest};

    // The expected values that are not published vectors come from the crates
    // `rand_xoshiro` 0.8.2 and `siphasher` 1.0.5, not from this code.

    #[test]
    fn splitmix64_matches_its_reference_vector() {
        let mut rng = SplitMix64::new(1_234_567);
        assert_eq!(
            [(); 5].map(|()| rng.next_u64()),
            [
                6457827717110365317,
                3203168211198807973,
                9817491932198370423,
                4593380528125082431,
                16408922859458223821,
            ]
        );
    }

    #[test]
    fn xoshiro256starstar_matches_its_reference_vector() {
        let mut rng = Rng::from_state([1, 2, 3, 4]);
        assert_eq!(
            [(); 10].map(|()| rng.next_u64()),
            [
                11520,
                0,
                1509978240,
                1215971899390074240,
                1216172134540287360,
                607988272756665600,
                16172922978634559625,
                8476171486693032832,
                10595114339597558777,
                2904607092377533576,
            ]
        );
    }

    #[test]
    fn a_seed_fills_the_state_through_splitmix64() {
        let mut rng = Rng::from_seed(42);
        assert_eq!(
            [(); 4].map(|()| rng.next_u64()),
            [
                1546998764402558742,
                6990951692964543102,
                12544586762248559009,
                17057574109182124193,
            ]
        );
    }

    #[test]
    #[should_panic(expected = "not zero")]
    fn a_zero_state_is_refused() {
        Rng::from_state([0; 4]);
    }

    // The next two tests expect exact fractions of the four numbers above, worked
    // out outside this code. A formula that rounds or drops a bit differs.
    #[test]
    fn unit_is_the_top_53_bits() {
        let mut rng = Rng::from_seed(42);
        assert_eq!(
            [(); 4].map(|()| rng.unit().to_bits()),
            [
                0x3fb5780b2e0c2ec0,
                0x3fd84136619b444e,
                0x3fe5c2ea66473c93,
                0x3fed9715a8e0766c,
            ]
        );
    }

    #[test]
    fn below_is_the_high_half_of_the_product() {
        let draws = |n| {
            let mut rng = Rng::from_seed(42);
            [(); 4].map(|()| rng.below(n))
        };
        assert_eq!(draws(1_000), [83, 378, 680, 924]);
        // A version that rejects draws to remove the bias would skip all four.
        assert_eq!(
            draws((1 << 63) + 1),
            [
                773499382201279371,
                3495475846482271551,
                6272293381124279505,
                8528787054591062097,
            ]
        );
        assert_eq!(
            draws(u64::MAX),
            [
                1546998764402558741,
                6990951692964543101,
                12544586762248559008,
                17057574109182124192,
            ]
        );
    }

    #[test]
    #[should_panic(expected = "below zero")]
    fn below_zero_is_refused() {
        Rng::from_seed(42).below(0);
    }

    #[test]
    fn siphash24_matches_its_reference_vectors() {
        // The paper's key, over the inputs 00, 00 01, 00 01 02, ...
        let input: Vec<u8> = (0..63).collect();
        let hash = |n: usize| siphash24(0x0706050403020100, 0x0f0e0d0c0b0a0908, &input[..n]);
        assert_eq!(hash(0), 0x726fdb47dd0e0e31);
        assert_eq!(hash(1), 0x74f839c593dc67fd);
        assert_eq!(hash(7), 0xab0200f58b01d137);
        assert_eq!(hash(8), 0x93f5f5799a932462);
        assert_eq!(hash(15), 0xa129ca6149be45e5); // the paper's own vector
        assert_eq!(hash(16), 0x3f2acc7f57c29bdb);
        assert_eq!(hash(63), 0x958a324ceb064572);
    }

    #[test]
    fn child_seed_hashes_its_four_parts() {
        assert_eq!(child_seed(0, "", "", ""), 0x21c6d25d5f06dba9);
        assert_eq!(
            child_seed(7, "gen:/prime", "system", "sol-7"),
            0xf2444a32f0edec56
        );
        assert_eq!(
            child_seed(u64::MAX, "gen:/prime/sol-7", "planet", "planet-3"),
            0x14c421d29c93be21
        );
    }

    #[test]
    fn child_seed_keeps_its_parts_apart() {
        assert_eq!(child_seed(7, "p", "ab", "c"), 0x4d49d705564b7d4c);
        assert_eq!(child_seed(7, "p", "a", "bc"), 0x45fd06b1223ff6d9);
        assert_eq!(child_seed(7, "pa", "b", "c"), 0x5e4028c671418902);
    }

    #[test]
    #[should_panic(expected = r#"holds a NUL: "p\0a""#)]
    fn a_nul_in_the_parent_is_refused() {
        child_seed(7, "p\0a", "b", "c");
    }

    #[test]
    #[should_panic(expected = r#"holds a NUL: "a\0b""#)]
    fn a_nul_in_the_generator_is_refused() {
        child_seed(7, "p", "a\0b", "c");
    }

    #[test]
    #[should_panic(expected = r#"holds a NUL: "b\0c""#)]
    fn a_nul_in_the_slot_is_refused() {
        child_seed(7, "p", "a", "b\0c");
    }

    // The expected value comes from a SipHash-2-4 in Python over bytes packed there.
    #[test]
    fn content_hash_keeps_every_bit_and_length() {
        let mut hasher = ContentHasher::default();
        hasher.u64(0x0123_4567_89ab_cdef);
        hasher.i64(i64::MIN + 1);
        hasher.f64(-0.0).unwrap();
        hasher.str("grå malm");
        hasher.str("");
        hasher.len(2);
        hasher.str("tin");
        hasher.str("zinc");
        assert_eq!(hasher.finish(), "63a4680e8288f06f");
    }

    #[test]
    fn zero_and_negative_zero_hash_differently() {
        let hash = |value| {
            let mut hasher = ContentHasher::default();
            hasher.f64(value).unwrap();
            hasher.finish()
        };
        assert_ne!(hash(0.0), hash(-0.0));
    }

    #[test]
    fn content_hash_is_of_the_canonical_bytes() {
        let mut hasher = ContentHasher::default();
        hasher.u64(7);
        hasher.i64(-2);
        hasher.f64(1.5).unwrap();
        hasher.str("ore");
        assert_eq!(hasher.finish(), "022089b932951e77");
    }

    #[test]
    fn a_float_that_is_not_finite_is_an_error() {
        for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(ContentHasher::default().f64(value), Err(NonFinite));
        }
    }

    proptest! {
        #[test]
        fn the_same_seed_gives_the_same_stream(seed: u64) {
            let (mut a, mut b) = (Rng::from_seed(seed), Rng::from_seed(seed));
            for _ in 0..64 {
                prop_assert_eq!(a.next_u64(), b.next_u64());
            }
        }

        #[test]
        fn unit_and_below_stay_in_range(seed: u64, n in 1u64..) {
            let mut rng = Rng::from_seed(seed);
            prop_assert!((0.0..1.0).contains(&rng.unit()));
            prop_assert!(rng.below(n) < n);
        }
    }
}
