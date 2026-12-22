//! The inputs of the golden hashes in `golden/generator-hashes.txt`. Test code: the
//! core's unit tests and the A1 acceptance test each include this file, and no
//! build of the core has it.
//!
//! It is not in `tests/acceptance/`, because a new generator adds its input here
//! and an acceptance test on main does not change. An edit to what is here already
//! can hide a change that needs a new version, so review reads it like an edit to
//! a golden line. `docs/adr/0003-path-ids-generators-and-world-scale.md`, D10, says
//! what the hashes catch.

use std::num::NonZeroU32;

use palimpsest_core::{
    determinism::ContentHasher,
    generators::{
        Body, BuildingKind, Params, RegionParams, ResidentParams, SiteKind, SiteParams,
        TerrainParams,
    },
    path_id::PathId,
};

/// The hash of everything in `params`, and of the defaults of their generator.
///
/// Content alone does not show every change: a site slot that drew 0.9 is empty
/// whether the chance is 0.6 or 0.7. The defaults are hashed as they are now, also
/// where [`sample`] sets another value.
pub fn inputs_hash(params: &Params) -> String {
    let mut hasher = ContentHasher::default();
    match params {
        Params::Terrain { body, params } => {
            write_body(&mut hasher, body);
            for params in [params, &TerrainParams::default()] {
                // Named one by one, so that a new field does not compile until it
                // is hashed.
                let TerrainParams {
                    amplitude,
                    wavelength,
                    octaves,
                } = params;
                floats(&mut hasher, &[*amplitude, *wavelength]);
                hasher.u64((*octaves).into());
            }
        }
        Params::Region { body, params } => {
            write_body(&mut hasher, body);
            for params in [params, &RegionParams::default()] {
                let RegionParams {
                    settlement,
                    ruin,
                    cave,
                    wild,
                } = params;
                floats(&mut hasher, &[*settlement, *ruin, *cave, *wild]);
            }
        }
        Params::Site { kind, params } => {
            hasher.str(kind.name());
            for params in [params, &SiteParams::default()] {
                let SiteParams {
                    item_kinds,
                    building_chance,
                    container_chance,
                    item_chance,
                } = params;
                hasher.len(item_kinds.len());
                for kind in item_kinds {
                    hasher.str(kind);
                }
                floats(
                    &mut hasher,
                    &[*building_chance, *container_chance, *item_chance],
                );
            }
        }
        Params::Resident { buildings, params } => {
            hasher.len(buildings.len());
            for (id, kind) in buildings {
                hasher.str(id.as_str());
                hasher.str(kind.name());
            }
            for params in [params, &ResidentParams::default()] {
                let ResidentParams { residents } = params;
                hasher.u64((*residents).into());
            }
        }
    }
    hasher.finish()
}

fn write_body(hasher: &mut ContentHasher, body: &Body) {
    let Body {
        radius,
        region_grid,
    } = body;
    floats(hasher, &[*radius]);
    hasher.u64(region_grid.get().into());
}

fn floats(hasher: &mut ContentHasher, values: &[f64]) {
    for &value in values {
        hasher.f64(value).expect("a finite input");
    }
}

/// The parent and the parameters of `generator`'s golden hash for `seed`. Any four
/// seeds in a row cover every kind of site. A wild site is always empty, so one line
/// for it is enough.
pub fn sample(generator: &str, seed: u64) -> Option<(PathId, Params)> {
    let body = Body {
        radius: 4_200_000.0,
        region_grid: NonZeroU32::new(2_048)?,
    };
    let id = |text: &str| text.parse::<PathId>().expect("a valid path ID");
    let site = "gen:/sample/system/body/r3-1200-77/site-2";
    Some(match generator {
        "terrain" => (
            id("auth:/sample/system/body"),
            Params::Terrain {
                body,
                params: TerrainParams::default(),
            },
        ),
        "region" => (
            id("gen:/sample/system/body/r3-1200-77"),
            Params::Region {
                body,
                params: RegionParams::default(),
            },
        ),
        "site" => (
            id(site),
            Params::Site {
                kind: match seed % 4 {
                    0 => SiteKind::Settlement,
                    1 => SiteKind::Ruin,
                    2 => SiteKind::Cave,
                    _ => SiteKind::Wild,
                },
                params: SiteParams {
                    item_kinds: ["hand-lamp", "patch-kit", "ration-pack", "water-flask"]
                        .map(String::from)
                        .to_vec(),
                    ..SiteParams::default()
                },
            },
        ),
        "resident" => {
            let building = |slot: &str, kind| (id(&format!("{site}/{slot}")), kind);
            (
                id(site),
                Params::Resident {
                    buildings: vec![
                        building("house-1", BuildingKind::House),
                        building("house-3", BuildingKind::House),
                        building("house-4", BuildingKind::House),
                        building("workshop-1", BuildingKind::Workshop),
                        building("store-1", BuildingKind::Store),
                    ],
                    params: ResidentParams::default(),
                },
            )
        }
        _ => return None,
    })
}
