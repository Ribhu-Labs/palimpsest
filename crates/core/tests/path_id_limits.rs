//! The longest path ID that a pack can write leaves room for everything that the
//! generators put under it (`docs/adr/0003-path-ids-generators-and-world-scale.md`, D12).

use std::num::NonZeroU32;

use palimpsest_core::{
    generators::{
        Body, Content, GeneratorSet, Params, RegionParams, ResidentParams, SiteKind, SiteParams,
    },
    path_id::PathId,
    region::Region,
};

#[test]
fn the_generators_have_room_under_the_longest_authored_body() {
    let set = GeneratorSet::standard();
    let generate = |parent: &PathId, params| {
        let made = set.generate(7, parent, &params);
        made.unwrap_or_else(|error| panic!("{error}"))
    };
    let body: PathId = format!("auth:/{}a", "a/".repeat(124)).parse().unwrap();
    assert_eq!(body.as_str().len(), 255);
    let last = u32::MAX - 1;
    let region = Region {
        face: 5,
        i: last,
        j: last,
    };
    let region = body.child(&region.slot()).unwrap();
    assert_eq!(region.slot(), "r5-4294967294-4294967294");

    let params = Params::Region {
        body: Body {
            radius: 3_000_000.0,
            region_grid: NonZeroU32::MAX,
        },
        params: RegionParams {
            settlement: 1.0,
            ruin: 0.0,
            cave: 0.0,
            wild: 0.0,
        },
    };
    let Content::Region(sites) = generate(&region, params) else {
        panic!("no sites");
    };
    let site = &sites[3];
    assert_eq!(
        (site.id.slot(), site.kind),
        ("site-3", SiteKind::Settlement)
    );

    let params = Params::Site {
        kind: site.kind,
        params: SiteParams {
            item_kinds: vec!["rope".into()],
            building_chance: 1.0,
            container_chance: 1.0,
            item_chance: 1.0,
        },
    };
    let Content::Site(buildings) = generate(&site.id, params) else {
        panic!("no buildings");
    };
    let params = Params::Resident {
        buildings: buildings.iter().map(|b| (b.id.clone(), b.kind)).collect(),
        params: ResidentParams { residents: 1_000 },
    };
    let Content::Resident(residents) = generate(&site.id, params) else {
        panic!("no residents");
    };

    let mut ids: Vec<&PathId> = sites.iter().map(|site| &site.id).collect();
    for building in &buildings {
        ids.push(&building.id);
        ids.extend(building.items.iter().map(|item| &item.id));
        for container in &building.containers {
            ids.push(&container.id);
            ids.extend(container.items.iter().map(|item| &item.id));
        }
    }
    for resident in &residents {
        ids.extend([&resident.id, &resident.home, &resident.work]);
    }
    // 4 sites, 12 buildings, 24 containers, 108 items, and 3 for each resident.
    assert_eq!(ids.len(), 4 + 12 + 24 + 108 + 3_000);
    let longest = ids.iter().map(|id| id.as_str().len()).max().unwrap();
    assert!(longest <= 511);
    // `gen` is a byte shorter than `auth`, and the longest chain of slots is
    // `/r5-4294967294-4294967294/site-3/workshop-3/locker-2/item-3`.
    assert_eq!(longest, 255 - 1 + 59);
}
