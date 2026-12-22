//! A1: the same seed and generator versions give bit-identical content, compared
//! with the stored hashes in `golden/generator-hashes.txt`. The target
//! `determinism` includes this file, so that it also runs for x86_64.

use std::collections::BTreeMap;

use palimpsest_core::{determinism::ContentHasher, generators::GeneratorSet};

#[path = "../support/golden_inputs.rs"]
mod golden_inputs;

const GOLDEN: &str = include_str!("../../../../golden/generator-hashes.txt");

/// `<generator> <version> seed=<u64> <16 hex digits>`, and nothing else.
fn parse(line: &str) -> Option<((&str, u32, u64), &str)> {
    let mut words = line.split(' ');
    let generator = words.next()?;
    let version: u32 = words.next()?.parse().ok()?;
    let seed: u64 = words.next()?.strip_prefix("seed=")?.parse().ok()?;
    let hash = words.next()?;
    let hex = |digit: u8| matches!(digit, b'0'..=b'9' | b'a'..=b'f');
    let exact = !generator.is_empty()
        && hash.len() == 16
        && hash.bytes().all(hex)
        && line == format!("{generator} {version} seed={seed} {hash}");
    exact.then_some(((generator, version, seed), hash))
}

/// Everything that is wrong with `golden`, given the standard generators.
fn problems(golden: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let mut hashes = BTreeMap::new();
    let set = GeneratorSet::standard();
    let known = |name| {
        set.iter().any(|generator| generator.name() == name)
            || golden_inputs::RETIRED.contains(&name)
    };
    for line in golden.lines() {
        match parse(line) {
            None => problems.push(format!("malformed: {line:?}")),
            Some(((name, ..), _)) if !known(name) => {
                problems.push(format!("unknown generator: {line:?}"));
            }
            Some((key, hash)) => {
                if hashes.insert(key, hash).is_some() {
                    problems.push(format!("repeated: {line}"));
                }
            }
        }
    }
    for generator in set.iter() {
        let (name, version) = (generator.name(), generator.version());
        let mut seeds = 0;
        for (&(_, _, seed), &stored) in hashes
            .iter()
            .filter(|((n, v, _), _)| (*n, *v) == (name, version))
        {
            seeds += 1;
            let (parent, params) = golden_inputs::sample(name, seed).expect("a sample input");
            let content = generator.generate(seed, &parent, &params).unwrap();
            // With the inputs in it: a changed chance may change no content here.
            let mut hasher = ContentHasher::default();
            hasher.str(&golden_inputs::inputs_hash(&params));
            hasher.str(&content.hash().unwrap());
            let hash = hasher.finish();
            if hash != stored {
                problems.push(format!(
                    "{name} {version} seed={seed} gives {hash}, not {stored}"
                ));
            }
        }
        if seeds < 3 {
            problems.push(format!("{name} {version} has {seeds} seeds, fewer than 3"));
        }
    }
    problems
}

#[test]
fn generated_content_matches_the_stored_hashes() {
    assert_eq!(problems(GOLDEN), [""; 0]);
}

#[test]
fn a_changed_hash_is_a_problem() {
    for generator in GeneratorSet::standard().iter() {
        let start = format!("{} {} ", generator.name(), generator.version());
        let line = GOLDEN.lines().find(|line| line.starts_with(&start));
        let (key, hash) = line.unwrap().rsplit_once(' ').unwrap();
        let changed = GOLDEN.replace(&format!("{key} {hash}"), &format!("{key} 0123456789abcdef"));
        assert_eq!(
            problems(&changed),
            [format!("{key} gives {hash}, not 0123456789abcdef")]
        );
    }
}

#[test]
fn a_repeated_generator_version_and_seed_is_a_problem() {
    let line = GOLDEN.lines().next().unwrap();
    let (start, _) = line.rsplit_once(' ').unwrap();
    assert_eq!(
        problems(&format!("{GOLDEN}{line}\n")),
        [format!("repeated: {line}")]
    );
    // The right hash comes last here, and does not hide the wrong one.
    assert_eq!(
        problems(&format!("{start} 0123456789abcdef\n{GOLDEN}")),
        [format!("repeated: {line}")]
    );
}

#[test]
fn fewer_than_three_seeds_is_a_problem() {
    for generator in GeneratorSet::standard().iter() {
        let start = format!("{} {} ", generator.name(), generator.version());
        let mut left = 2;
        let two: String = GOLDEN
            .split_inclusive('\n')
            .filter(|line| {
                if !line.starts_with(&start) {
                    return true;
                }
                left -= 1;
                left >= 0
            })
            .collect();
        assert_eq!(
            problems(&two),
            [format!("{start}has 2 seeds, fewer than 3")]
        );
    }
}

#[test]
fn a_line_of_another_version_only_has_to_parse() {
    let with = |line: &str| problems(&format!("{GOLDEN}{line}\n"));
    assert_eq!(with("terrain 0 seed=7 0123456789abcdef"), [""; 0]);
    for line in [
        "",
        "# terrain",
        "terrain 0 seed=7",
        "terrain 0 7 0123456789abcdef",
        "terrain 0 seed=-7 0123456789abcdef",
        "terrain 0 seed=07 0123456789abcdef",
        "terrain 0 seed=7 0123456789ABCDEF",
        "terrain 0 seed=7 0123456789abcde",
        "terrain 0 seed=7 0123456789abcdef ",
        "terrain  0 seed=7 0123456789abcdef",
        "terrain v0 seed=7 0123456789abcdef",
        " 0 seed=7 0123456789abcdef",
    ] {
        assert_eq!(with(line), [format!("malformed: {line:?}")]);
    }
}

#[test]
fn a_line_of_a_generator_that_nobody_knows_is_a_problem() {
    for name in [
        "terain",
        "Terrain",
        "terra\u{457}n",
        "\u{feff}terrain",
        "terrain:",
    ] {
        for version in [0, 1] {
            let line = format!("{name} {version} seed=7 0123456789abcdef");
            assert_eq!(
                problems(&format!("{GOLDEN}{line}\n")),
                [format!("unknown generator: {line:?}")]
            );
        }
    }
    // A byte order mark must not take the first line out of the comparison.
    let line = GOLDEN.lines().next().unwrap();
    assert_eq!(
        problems(&format!("\u{feff}{GOLDEN}"))[0],
        format!("unknown generator: {:?}", format!("\u{feff}{line}"))
    );
}
