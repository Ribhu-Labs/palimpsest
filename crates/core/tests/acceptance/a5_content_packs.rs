//! A5: content packs and mods. Each test has one of the six clauses of the criterion, which it
//! names. The packs are in `tests/fixtures/packs/content-packs/`: `world`, and `town`
//! and `lights`, which both depend on it.

use std::{collections::BTreeMap, path::Path};

use palimpsest_core::{
    command::{Command, Core},
    generators::SiteKind,
    lookup::{Entity, EntityKind},
    pack::{Problem, Problems},
    path_id::{Layer, PathId},
    record::RecordType,
    save::Difference,
    setting::Setting,
};
use toml::Value;

const MOON: &str = "auth:/tally/brae/knoll";
const PLAYER: &str = "auth:/tally/walker";
/// The site that `town` puts in the place of a generated one, and what is in it.
const YARD: &str = "auth:/tally/brae/knoll/r0-1-1/site-2";
const SHED: &str = "auth:/tally/brae/knoll/r0-1-1/site-2/shed";
const BELL: &str = "auth:/tally/brae/knoll/r0-1-1/site-2/shed/bell";
const LANTERN: &str = "auth:/tally/brae/knoll/r0-1-1/site-2/lantern";

fn read(setting: &str) -> Result<Setting, Problems> {
    let packs = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/packs/content-packs");
    Setting::load(&packs.join(setting))
}

fn load(setting: &str) -> Setting {
    read(setting).unwrap_or_else(|error| panic!("{error}"))
}

fn new_game(setting: &Setting) -> Core {
    Core::new_game(setting.clone(), 7).unwrap_or_else(|error| panic!("{error}"))
}

fn id(text: &str) -> PathId {
    text.parse().unwrap()
}

fn entity(core: &Core, id: &PathId) -> Entity {
    let found = core.entity(id).unwrap();
    found.unwrap_or_else(|| panic!("{id} is not there"))
}

fn load_order(setting: &Setting) -> Vec<&str> {
    let packs = setting.packs().iter();
    packs.map(|pack| pack.manifest.id.as_str()).collect()
}

/// Clause 1: "Packs load in a set order": each after its dependencies, and else as the setting
/// lists them. The last one that sets a field gives its value, so the order shows in the game.
#[test]
fn packs_load_in_a_set_order() {
    for (setting, order, name) in [
        ("setting.toml", ["world", "town", "lights"], "Lit Knoll"),
        (
            "other-order.toml",
            ["world", "lights", "town"],
            "Settled Knoll",
        ),
    ] {
        let core = new_game(&load(setting));
        assert_eq!(load_order(core.setting()), order);
        let moon = core.setting().record(RecordType::Body, MOON).unwrap();
        assert_eq!(moon.get("name"), Some(&Value::from(name)));
    }
}

/// Clause 2: "a later pack changes single fields of an earlier pack's record".
#[test]
fn a_later_pack_changes_single_fields_and_the_others_stay() {
    let setting = load("setting.toml");
    let field = |record_type, id, field| {
        let record = setting.record(record_type, id).unwrap();
        record.get(field).cloned()
    };
    let moon = |name| field(RecordType::Body, MOON, name);
    assert_eq!(moon("name"), Some(Value::from("Lit Knoll")));
    assert_eq!(moon("kind"), Some(Value::from("moon")));
    assert_eq!(moon("radius"), Some(Value::from(2_000.0)));
    assert_eq!(moon("region_grid"), Some(Value::from(4)));
    let kind = |id| field(RecordType::ItemKind, id, "name");
    assert_eq!(kind("lantern"), Some(Value::from("Storm lantern")));
    assert_eq!(kind("hand-bell"), Some(Value::from("Hand bell")));
}

/// Clause 3: "an authored location overrides generation", at its path and with everything
/// that was generated there.
#[test]
fn an_authored_site_is_there_in_place_of_the_generated_one() {
    let yard = id(YARD);
    let generated = PathId::new(Layer::Gen, yard.path()).unwrap();
    let region = id("gen:/tally/brae/knoll/r0-1-1");
    let ids = |core: &Core, parent: &PathId| -> Vec<PathId> {
        let inside = core.contents(parent).unwrap().into_iter();
        inside.map(|entity| entity.id).collect()
    };

    // Without `town` a generator makes the site, with buildings in it.
    let without = new_game(&load("without-town.toml"));
    let site = entity(&without, &generated);
    assert_eq!(site.kind, EntityKind::Site(SiteKind::Settlement));
    let buildings = ids(&without, &generated);
    assert!(!buildings.is_empty());
    assert!(ids(&without, &region).contains(&generated));
    assert_eq!(without.entity(&yard), Ok(None));

    let with = new_game(&load("setting.toml"));
    assert_eq!(entity(&with, &yard).kind, EntityKind::Site(SiteKind::Ruin));
    assert_eq!(ids(&with, &yard), [id(LANTERN), id(SHED)]);
    assert_eq!(ids(&with, &id(SHED)), [id(BELL)]);
    for gone in buildings.iter().chain([&generated]) {
        assert_eq!(with.entity(gone), Ok(None), "{gone}");
        assert_eq!(ids(&with, gone), [], "{gone}");
    }
    let sites = ids(&with, &region);
    assert!(sites.contains(&yard) && !sites.contains(&generated));
    // The other sites of the region are generated as before.
    let others = |sites: Vec<PathId>| -> Vec<PathId> {
        let others = sites.into_iter().filter(|site| site.path() != yard.path());
        others.collect()
    };
    let others_with = others(sites);
    assert!(!others_with.is_empty());
    assert_eq!(others_with, others(ids(&without, &region)));
    for site in &others_with {
        assert_eq!(entity(&with, site), entity(&without, site));
        assert_eq!(with.contents(site), without.contents(site));
    }
}

/// Clause 4: "a missing dependency is reported", by name.
#[test]
fn a_missing_dependency_is_reported_by_name() {
    let Err(Problems(problems)) = read("without-world.toml") else {
        panic!("a setting without a pack that another one needs loads");
    };
    let [
        Problem {
            pack,
            field,
            message,
            ..
        },
    ] = &problems[..]
    else {
        panic!("{problems:?}");
    };
    assert_eq!(pack.as_deref(), Some("town"));
    assert_eq!(field.as_deref(), Some("dependencies"));
    assert!(message.contains("`world`"), "{message}");
}

/// Clause 5: "the conflict report names the pack that set each field".
#[test]
fn the_conflict_report_names_the_pack_that_set_each_field() {
    let setting = load("setting.toml");
    let report = setting.conflict_report();
    // By record type, ID and field: the packs that set it, the last one first.
    let named: BTreeMap<_, Vec<&str>> = report
        .iter()
        .map(|source| {
            let packs = source.overrode.iter().map(|pack| &**pack);
            let packs = packs.chain([source.pack]).rev().collect();
            ((source.record_type, source.id, source.field), packs)
        })
        .collect();
    assert_eq!(named.len(), report.len(), "a field is there twice");

    let of = |record_type, id, field| named[&(record_type, id, field)].clone();
    assert_eq!(
        of(RecordType::Body, MOON, "name"),
        ["lights", "town", "world"]
    );
    assert_eq!(of(RecordType::Body, MOON, "radius"), ["world"]);
    assert_eq!(
        of(RecordType::ItemKind, "lantern", "name"),
        ["lights", "world"]
    );
    assert_eq!(of(RecordType::Site, YARD, "name"), ["town"]);

    // Every field, as the packs themselves have them.
    let mut set: BTreeMap<_, Vec<&str>> = BTreeMap::new();
    for pack in setting.packs().iter().rev() {
        for ((record_type, id), record) in &pack.records {
            for field in record.fields.keys() {
                let packs = set.entry((*record_type, &**id, &**field)).or_default();
                packs.push(&pack.manifest.id);
            }
        }
    }
    assert_eq!(named, set);
}

/// Clause 6: "a save loaded with one of its packs removed reports it and keeps its facts", and
/// its promoted entities. `town` is removed, which made two of the three items, and the site and
/// the building that two of the three were dropped in.
#[test]
fn a_save_without_one_of_its_packs_reports_it_and_keeps_its_facts() {
    let mut core = new_game(&load("setting.toml"));
    let shed = entity(&core, &id(SHED)).position;
    let generated_items = |core: &Core| -> Vec<PathId> {
        let near = core.nearby(5_000.0).unwrap();
        let items = near
            .iter()
            .filter(|e| matches!(e.kind, EntityKind::Item(_)));
        let generated = items.filter(|e| e.id.layer() == Layer::Gen);
        generated.map(|e| e.id.clone()).collect()
    };
    let generated = generated_items(&core)[0].clone();
    let items = [id(BELL), id(LANTERN), generated];
    let play = |core: &mut Core, command| core.command(command).unwrap();
    for item in &items {
        let to = entity(&core, item).position;
        play(&mut core, Command::Teleport { to });
        play(&mut core, Command::Take { item: item.clone() });
    }
    play(&mut core, Command::Teleport { to: shed });
    for item in [&items[0], &items[2]] {
        play(&mut core, Command::Drop { item: item.clone() });
        assert_eq!(entity(&core, item).parent, id(SHED));
    }
    // The lantern is still with the player.
    let save = core.save().unwrap();

    let without = load("without-town.toml");
    let (loaded, report) = Core::load(without, &save).unwrap_or_else(|error| panic!("{error}"));
    // The yard is gone too, so what was in the shed is in the region.
    let region = id("gen:/tally/brae/knoll/r0-1-1");
    let moved = |item: &PathId| Difference::ItemParent {
        item: item.clone(),
        saved: id(SHED),
        here: Some(region.clone()),
    };
    let missing = Difference::PackMissing {
        id: "town".to_owned(),
        version: "2.1.0".parse().unwrap(),
    };
    assert_eq!(
        report.differences,
        [missing, moved(&items[0]), moved(&items[2])]
    );
    assert_eq!(load_order(loaded.setting()), ["world", "lights"]);

    // Every fact, also of a thing that no pack has now.
    assert!(core.facts().len() >= 6);
    assert_eq!(loaded.facts(), core.facts());
    assert!(loaded.setting().record(RecordType::Item, BELL).is_none());
    // And every promoted entity: the same thing at the same place.
    assert_eq!(loaded.player(), core.player());
    for item in &items {
        let (mut before, after) = (entity(&core, item), entity(&loaded, item));
        if before.parent != id(PLAYER) {
            before.parent = region.clone();
        }
        assert_eq!(after, before);
    }
    assert_eq!(loaded.state_hash(), core.state_hash());
    // What nobody touched goes with its pack.
    for gone in [YARD, SHED] {
        assert_eq!(loaded.entity(&id(gone)), Ok(None));
    }
}
