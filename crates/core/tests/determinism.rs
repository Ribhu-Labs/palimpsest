//! What must be the same on every architecture. The gate runs this target
//! natively and for x86_64, under qemu.

use std::path::Path;

use palimpsest_core::{
    command::Core,
    determinism::{ContentHasher, Rng, SplitMix64, child_seed, siphash24},
    setting::Setting,
};

/// The golden comparison of generated content: the acceptance test itself.
#[path = "acceptance/a1_deterministic_generation.rs"]
mod a1_deterministic_generation;

#[test]
fn random_numbers_match_their_reference_vectors() {
    let mut splitmix = SplitMix64::new(1_234_567);
    assert_eq!(splitmix.next_u64(), 6457827717110365317);
    assert_eq!(splitmix.next_u64(), 3203168211198807973);

    let mut xoshiro = Rng::from_state([1, 2, 3, 4]);
    assert_eq!(
        [(); 10].map(|()| xoshiro.next_u64()),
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

/// The unit tests of `determinism` say where these values come from.
#[test]
fn unit_and_below_give_the_recorded_results() {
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

    let mut rng = Rng::from_seed(42);
    assert_eq!(
        [(); 4].map(|()| rng.below((1 << 63) + 1)),
        [
            773499382201279371,
            3495475846482271551,
            6272293381124279505,
            8528787054591062097,
        ]
    );
}

#[test]
fn hashes_match_their_reference_vectors() {
    let input: Vec<u8> = (0..15).collect();
    let paper = siphash24(0x0706050403020100, 0x0f0e0d0c0b0a0908, &input);
    assert_eq!(paper, 0xa129ca6149be45e5);
    assert_eq!(
        child_seed(7, "gen:/prime", "system", "sol-7"),
        0xf2444a32f0edec56
    );
}

/// The unit tests of `determinism` say where this value comes from.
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

/// A change here means that a new `libm` or compiler changes generated worlds.
#[test]
fn libm_gives_the_recorded_results() {
    let mut hasher = ContentHasher::default();
    for i in -500..500 {
        // Between grid points that are round numbers, where errors hide.
        let x = f64::from(i) * 0.037 + 0.011;
        let positive = x * x + 0.001;
        for value in [
            libm::sin(x),
            libm::cos(x),
            libm::tan(x),
            libm::atan2(x, 1.7 - x),
            libm::exp(x),
            libm::log(positive),
            libm::pow(positive, x * 0.25),
            libm::sqrt(positive),
            libm::cbrt(x),
            libm::hypot(x, positive),
        ] {
            hasher.f64(value).unwrap();
        }
    }
    assert_eq!(hasher.finish(), "0acf1a8c01cba4d1");
}

/// `saves.rs` checks what the sample save holds.
#[test]
fn the_sample_save_has_the_recorded_state_hash() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let setting = Setting::load(&fixtures.join("saves/v1/setting.toml"));
    let setting = setting.unwrap_or_else(|error| panic!("{error}"));
    let save = include_bytes!("../../../golden/saves/v1.jsonl");
    let (core, _) = Core::load(setting, save).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(core.state_hash(), "564b60025524e272");
}
