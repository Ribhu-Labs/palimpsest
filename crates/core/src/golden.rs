//! The inputs that the hashes in `golden/generator-hashes.txt` were made with. A
//! change to one, or to a default it uses, gives other hashes, so it needs a new
//! generator version, as a change to a generator does (AGENTS.md, rule 6).
//!
//! They are not in `tests/acceptance/`: a new generator adds its input here, and
//! an acceptance test on main does not change.

use std::num::NonZeroU32;

use crate::{
    generators::{
        Body, BuildingKind, Params, RegionParams, ResidentParams, SiteKind, SiteParams,
        TerrainParams,
    },
    path_id::PathId,
};

/// The parent and the parameters of `generator`'s golden hash for `seed`. Any four
/// seeds in a row cover every kind of site.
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
