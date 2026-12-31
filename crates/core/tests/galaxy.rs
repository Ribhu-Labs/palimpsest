//! The systems in reach and the bodies to choose from, through the core's API. The decisions are
//! in `docs/adr/0019-generated-systems.md`.

use std::{path::Path, sync::LazyLock};

use palimpsest_core::{command::Core, path_id::PathId, record::RecordType, setting::Setting};

fn load(path: &str) -> Setting {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    Setting::load(&root.join(path)).unwrap_or_else(|e| panic!("{e}"))
}

static DEMO: LazyLock<Setting> = LazyLock::new(|| load("../../settings/demo/setting.toml"));
/// A realm `auth:/rim` with a grid of 16.
static GENERATED: LazyLock<Setting> =
    LazyLock::new(|| load("tests/fixtures/saves/v1-generated/setting.toml"));

fn id(text: &str) -> PathId {
    text.parse().unwrap()
}

fn new_game(setting: &Setting, seed: u64) -> Core {
    Core::new_game(setting.clone(), seed).unwrap_or_else(|e| panic!("{e}"))
}

/// R2: each body of a system, of a pack or generated, has what a player chooses by.
#[test]
fn the_bodies_of_a_system_have_a_name_a_kind_and_whether_they_have_regions() {
    let demo = new_game(&DEMO, 7);
    for (name, record) in DEMO.records(RecordType::Body) {
        let body = demo.body(&id(name)).unwrap();
        let said = record.get("name").and_then(|name| name.as_str());
        assert_eq!(Some(body.name.as_str()), said, "{name}");
        let regions = record.get("region_grid").is_some();
        assert_eq!(body.region_grid.is_some(), regions, "{name}");
    }

    let core = new_game(&GENERATED, 7);
    let bodies = core.system(&id("gen:/rim/s0-1"));
    assert!(bodies.len() > 2, "{bodies:?}");
    for body in &bodies {
        let slot = body.id.path().strip_prefix("rim/s0-1/").unwrap();
        assert_eq!(body.name, format!("RIM 0-1 {slot}"), "{}", body.id);
        assert_eq!(core.body(&body.id).as_ref(), Some(body));
        // Only a star has no regions.
        assert_eq!(body.region_grid.is_none(), slot == "star", "{}", body.id);
    }
}
