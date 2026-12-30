//! B2 of milestone 2 (#282): a generated system has one star, no two orbits round one parent
//! cross, every moon is outside the shell of its planet, and every value of every body is one
//! that the loader takes in a `body` record. What this relies on is in
//! `docs/adr/0019-generated-systems.md`.

use std::{collections::BTreeMap, fs, path::Path, process};

use palimpsest_core::{
    generators::{BodyKind, Content, GeneratorSet, Params, SystemBody, SystemParams},
    path_id::PathId,
    setting::Setting,
};

const SEEDS: [u64; 5] = [0, 1, 7, 1 << 53, u64::MAX];
const SYSTEMS_PER_SEED: u32 = 200;

/// The shell of a planet, in its radii (ADR 0020, D7).
const SHELL: f64 = 10.0;

/// A pack file with the system and, for each of its bodies, a `body` record that has its
/// values. The IDs are those of the generator in the layer `auth`, which is that of a record.
fn pack_text(system: &PathId, bodies: &[SystemBody]) -> String {
    let id = |id: &PathId| format!("auth:/{}", id.path());
    let mut text = format!(
        "[[realm]]\nid = 'auth:/prime'\nname = 'Prime'\n[[system]]\nid = '{}'\nname = 'S'\n",
        id(system)
    );
    for body in bodies {
        text += &format!(
            "[[body]]\nid = '{}'\nname = '{}'\nkind = '{}'\n",
            id(&body.id),
            body.id.slot(),
            body.kind.name()
        );
        let mut set = |field: &str, value: f64| text += &format!("{field} = {value:?}\n");
        set("radius", body.radius);
        set("gm", body.gm);
        set("rotation_period", body.rotation.period);
        set("axial_tilt", body.rotation.axial_tilt);
        if let Some(orbit) = body.orbit {
            set("orbit.semi_major_axis", orbit.semi_major_axis);
            set("orbit.eccentricity", orbit.eccentricity);
            set("orbit.inclination", orbit.inclination);
            set("orbit.ascending_node", orbit.ascending_node);
            set("orbit.argument_of_periapsis", orbit.argument_of_periapsis);
            set("orbit.mean_anomaly_at_epoch", orbit.mean_anomaly_at_epoch);
        }
        let environment = body.environment;
        set("environment.pressure", environment.pressure);
        set("environment.oxygen", environment.oxygen);
        set("environment.temperature", environment.temperature);
        set("environment.radiation", environment.radiation);
        set("environment.toxicity", environment.toxicity);
        if let Some(grid) = body.region_grid {
            text += &format!("region_grid = {grid}\n");
        }
        if let Some(parent) = &body.parent {
            text += &format!("parent = '{}'\n", id(parent));
        }
    }
    text
}

#[test]
fn generated_systems_are_sound() {
    let dir =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("b2-sound-systems-{}", process::id()));
    fs::create_dir_all(dir.join("pack/records")).unwrap();
    let setting = dir.join("setting.toml");
    fs::write(&setting, "id = 'b2'\npacks = ['pack']").unwrap();
    fs::write(dir.join("pack/pack.toml"), "id = 'pack'\nversion = '1.0.0'").unwrap();
    fs::write(dir.join("pack/records/a.toml"), "").unwrap();

    let set = GeneratorSet::standard();
    let params = Params::System {
        params: SystemParams::default(),
    };
    let (mut planets, mut moons) = (0, 0);
    for seed in SEEDS {
        for n in 0..SYSTEMS_PER_SEED {
            let system: PathId = format!("gen:/prime/s{n}-0").parse().unwrap();
            let Ok(Content::System(bodies)) = set.generate(seed, &system, &params) else {
                panic!("seed {seed}: no bodies in {system}");
            };
            let of = format!("seed {seed}, {system}");

            let stars: Vec<_> = bodies.iter().filter(|b| b.kind == BodyKind::Star).collect();
            assert_eq!(stars.len(), 1, "{of}: {bodies:?}");
            assert_eq!((&stars[0].parent, stars[0].orbit), (&None, None), "{of}");
            planets += bodies.iter().filter(|b| b.kind == BodyKind::Planet).count();
            moons += bodies.iter().filter(|b| b.kind == BodyKind::Moon).count();

            // The nearest and the farthest that each body gets to what it goes round.
            let mut around: BTreeMap<&PathId, Vec<[f64; 2]>> = BTreeMap::new();
            for body in bodies.iter().filter(|b| b.kind != BodyKind::Star) {
                let (Some(parent), Some(orbit)) = (&body.parent, body.orbit) else {
                    panic!("{of}: {body:?} goes round nothing");
                };
                let [a, e] = [orbit.semi_major_axis, orbit.eccentricity];
                around
                    .entry(parent)
                    .or_default()
                    .push([a * (1.0 - e), a * (1.0 + e)]);
                if body.kind == BodyKind::Moon {
                    let planet = bodies.iter().find(|b| b.id == *parent);
                    let planet = planet.unwrap_or_else(|| panic!("{of}: no {parent}"));
                    assert_eq!(planet.kind, BodyKind::Planet, "{of}: {body:?}");
                    assert!(a * (1.0 - e) > SHELL * planet.radius, "{of}: {body:?}");
                }
            }
            for (parent, mut orbits) in around {
                orbits.sort_by(|a, b| a[0].total_cmp(&b[0]));
                for pair in orbits.windows(2) {
                    assert!(pair[0][1] < pair[1][0], "{of}, round {parent}: {pair:?}");
                }
            }

            let text = pack_text(&system, &bodies);
            let loaded = Setting::load_with_text(&setting, "pack", "records/a.toml", &text);
            loaded.unwrap_or_else(|problems| panic!("{of}: {problems}\n{text}"));
        }
    }
    // What was checked above was there to check.
    assert!(planets > 1_000 && moons > 500, "{planets} {moons}");
    fs::remove_dir_all(&dir).unwrap();
}
