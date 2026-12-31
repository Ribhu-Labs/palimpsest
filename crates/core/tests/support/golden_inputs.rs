//! The inputs of the golden hashes in `golden/generator-hashes.txt`. The A1
//! acceptance test includes this file by path.
//!
//! It is not in `tests/acceptance/`, because a new generator adds its input here
//! and an acceptance test on main does not change. An edit to what is here already
//! can hide a change that needs a new version, so review reads it like an edit to
//! a golden line. `docs/adr/0003-path-ids-generators-and-world-scale.md`, D10, says
//! what the hashes catch.

use std::num::NonZeroU32;

use palimpsest_core::{
    determinism::ContentHasher,
    environment::Environment,
    generators::{
        Body, BuildingKind, Cell, GalaxyParams, LineParams, LinePort, Params, PortParams,
        RegionParams, ResidentParams, SiteKind, SiteParams, SpeciesParams, SystemParams,
        TerrainParams,
    },
    path_id::PathId,
};

/// Generators that golden data has lines for and the standard set no longer has.
pub const RETIRED: &[&str] = &[];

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
        Params::Galaxy { grid, cell, params } => {
            hasher.u64(grid.get().into());
            let Cell { i, j } = cell;
            hasher.u64((*i).into());
            hasher.u64((*j).into());
            for params in [params, &GalaxyParams::default()] {
                let GalaxyParams { cell_size } = params;
                floats(&mut hasher, &[*cell_size]);
            }
        }
        Params::System { params } => {
            for params in [params, &SystemParams::default()] {
                let SystemParams {
                    planet_chance,
                    moon_chance,
                } = params;
                floats(&mut hasher, &[*planet_chance, *moon_chance]);
            }
        }
        Params::Species {
            environment,
            params,
        } => {
            let Environment {
                pressure,
                oxygen,
                temperature,
                radiation,
                toxicity,
            } = environment;
            floats(
                &mut hasher,
                &[*pressure, *oxygen, *temperature, *radiation, *toxicity],
            );
            for params in [params, &SpeciesParams::default()] {
                let SpeciesParams { species } = params;
                hasher.u64((*species).into());
            }
        }
        Params::Port { body, params } => {
            write_body(&mut hasher, body);
            for params in [params, &PortParams::default()] {
                let PortParams { ports } = params;
                hasher.u64((*ports).into());
            }
        }
        Params::Line {
            radius,
            ports,
            params,
        } => {
            floats(&mut hasher, &[*radius]);
            hasher.len(ports.len());
            for port in ports {
                let LinePort {
                    slot,
                    site,
                    direction,
                    buildings,
                } = port;
                hasher.u64((*slot).into());
                hasher.str(site.as_str());
                floats(&mut hasher, direction);
                hasher.u64((*buildings).into());
            }
            for params in [params, &LineParams::default()] {
                let LineParams { seats, fare } = params;
                hasher.u64((*seats).into());
                hasher.u64((*fare).into());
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
/// seeds in a row cover every kind of site that `region` makes. A wild site is always
/// empty, so one line for it is enough.
pub fn sample(generator: &str, seed: u64) -> Option<(PathId, Params)> {
    let body = Body {
        radius: 4_200_000.0,
        region_grid: NonZeroU32::new(2_048)?,
    };
    let id = |text: &str| text.parse::<PathId>().expect("a valid path ID");
    let site = "gen:/sample/system/body/r3-1200-77/site-2";
    Some(match generator {
        "galaxy" => (
            id("auth:/sample"),
            Params::Galaxy {
                grid: NonZeroU32::new(2_048)?,
                cell: Cell { i: 1_200, j: 77 },
                params: GalaxyParams::default(),
            },
        ),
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
        "system" => (
            id("auth:/sample/system"),
            Params::System {
                params: SystemParams::default(),
            },
        ),
        "port" => (
            id("auth:/sample/system/body"),
            Params::Port {
                body,
                params: PortParams::default(),
            },
        ),
        // A port a few kilometres from the lowest one and two far from it, with sizes that the
        // seed changes, so that the lines cover each kind.
        "line" => {
            let port = |slot: u32, direction: [f64; 3], buildings: u64| LinePort {
                slot,
                site: id(&format!("gen:/sample/system/body/r0-0-{slot}/site-0")),
                direction,
                buildings: buildings as u32,
            };
            let size = seed % 11;
            (
                id("auth:/sample/system/body"),
                Params::Line {
                    radius: body.radius,
                    ports: vec![
                        port(1, [1.0, 0.0, 0.0], 9),
                        port(2, [0.999_998, 0.002, 0.0], 3 + size),
                        port(3, [0.999_998, 0.0, 0.002], 12),
                        port(4, [0.0, 0.6, 0.8], 3 + size),
                    ],
                    params: LineParams::default(),
                },
            )
        }
        // Too cold for some bands, so that the lines cover where nothing lives.
        "species" => (
            id("auth:/sample/system/body"),
            Params::Species {
                environment: Environment {
                    pressure: 70_000.0,
                    oxygen: 0.15,
                    temperature: 250.0,
                    radiation: 1.0e-6,
                    toxicity: 0.1,
                },
                params: SpeciesParams::default(),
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

#[test]
fn a_golden_hash_has_every_input_in_it() {
    let body = |radius, region_grid| Body {
        radius,
        region_grid: NonZeroU32::new(region_grid).unwrap(),
    };
    let terrain = |body, amplitude, wavelength, octaves| Params::Terrain {
        body,
        params: TerrainParams {
            amplitude,
            wavelength,
            octaves,
        },
    };
    let region = |body, settlement, ruin, cave, wild| Params::Region {
        body,
        params: RegionParams {
            settlement,
            ruin,
            cave,
            wild,
        },
    };
    let site = |kind, item_kinds: &[&str], building, container, item| Params::Site {
        kind,
        params: SiteParams {
            item_kinds: item_kinds.iter().map(|kind| kind.to_string()).collect(),
            building_chance: building,
            container_chance: container,
            item_chance: item,
        },
    };
    let resident = |slot: &str, kind, residents| Params::Resident {
        buildings: vec![(slot.parse().unwrap(), kind)],
        params: ResidentParams { residents },
    };
    let galaxy = |grid, i, j, cell_size| Params::Galaxy {
        grid: NonZeroU32::new(grid).unwrap(),
        cell: Cell { i, j },
        params: GalaxyParams { cell_size },
    };
    let system = |planet_chance, moon_chance| Params::System {
        params: SystemParams {
            planet_chance,
            moon_chance,
        },
    };
    let species = |values: [f64; 5], species| {
        let [pressure, oxygen, temperature, radiation, toxicity] = values;
        Params::Species {
            environment: Environment {
                pressure,
                oxygen,
                temperature,
                radiation,
                toxicity,
            },
            params: SpeciesParams { species },
        }
    };
    let port = |body, ports| Params::Port {
        body,
        params: PortParams { ports },
    };
    let line = |radius, slot, site: &str, x, buildings, seats, fare| Params::Line {
        radius,
        ports: vec![LinePort {
            slot,
            site: site.parse().unwrap(),
            direction: [x, 0.0, 0.0],
            buildings,
        }],
        params: LineParams { seats, fare },
    };
    let (cave, ruin) = (SiteKind::Cave, SiteKind::Ruin);
    let inputs = [
        terrain(body(9.0, 2), 1.0, 2.0, 3),
        terrain(body(8.0, 2), 1.0, 2.0, 3),
        terrain(body(9.0, 3), 1.0, 2.0, 3),
        terrain(body(9.0, 2), 1.5, 2.0, 3),
        terrain(body(9.0, 2), 1.0, 2.5, 3),
        terrain(body(9.0, 2), 1.0, 2.0, 4),
        region(body(9.0, 2), 0.1, 0.1, 0.1, 0.1),
        region(body(8.0, 2), 0.1, 0.1, 0.1, 0.1),
        region(body(9.0, 3), 0.1, 0.1, 0.1, 0.1),
        region(body(9.0, 2), 0.2, 0.1, 0.1, 0.1),
        region(body(9.0, 2), 0.1, 0.2, 0.1, 0.1),
        region(body(9.0, 2), 0.1, 0.1, 0.2, 0.1),
        region(body(9.0, 2), 0.1, 0.1, 0.1, 0.2),
        site(cave, &["a"], 0.1, 0.1, 0.1),
        site(ruin, &["a"], 0.1, 0.1, 0.1),
        site(cave, &[], 0.1, 0.1, 0.1),
        site(cave, &["b"], 0.1, 0.1, 0.1),
        site(cave, &["a"], 0.2, 0.1, 0.1),
        site(cave, &["a"], 0.1, 0.2, 0.1),
        site(cave, &["a"], 0.1, 0.1, 0.2),
        resident("gen:/a", BuildingKind::House, 1),
        resident("gen:/b", BuildingKind::House, 1),
        resident("gen:/a", BuildingKind::Store, 1),
        resident("gen:/a", BuildingKind::House, 2),
        galaxy(9, 2, 3, 1.0),
        galaxy(8, 2, 3, 1.0),
        galaxy(9, 4, 3, 1.0),
        galaxy(9, 2, 4, 1.0),
        galaxy(9, 2, 3, 1.5),
        system(0.5, 0.5),
        system(0.6, 0.5),
        system(0.5, 0.6),
        species([1.0, 0.1, 2.0, 3.0, 0.2], 1),
        species([1.5, 0.1, 2.0, 3.0, 0.2], 1),
        species([1.0, 0.3, 2.0, 3.0, 0.2], 1),
        species([1.0, 0.1, 2.5, 3.0, 0.2], 1),
        species([1.0, 0.1, 2.0, 3.5, 0.2], 1),
        species([1.0, 0.1, 2.0, 3.0, 0.4], 1),
        species([1.0, 0.1, 2.0, 3.0, 0.2], 2),
        port(body(9.0, 2), 1),
        port(body(8.0, 2), 1),
        port(body(9.0, 3), 1),
        port(body(9.0, 2), 2),
        line(9.0, 1, "gen:/a", 1.0, 2, 3, 4),
        line(8.0, 1, "gen:/a", 1.0, 2, 3, 4),
        line(9.0, 2, "gen:/a", 1.0, 2, 3, 4),
        line(9.0, 1, "gen:/b", 1.0, 2, 3, 4),
        line(9.0, 1, "gen:/a", -1.0, 2, 3, 4),
        line(9.0, 1, "gen:/a", 1.0, 3, 3, 4),
        line(9.0, 1, "gen:/a", 1.0, 2, 4, 4),
        line(9.0, 1, "gen:/a", 1.0, 2, 3, 5),
    ];
    for (k, one) in inputs.iter().enumerate() {
        for other in &inputs[..k] {
            let (a, b) = (inputs_hash(one), inputs_hash(other));
            assert_ne!(a, b, "{one:?} {other:?}");
        }
    }
}
