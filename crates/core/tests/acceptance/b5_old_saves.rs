//! B5: every sample save of milestone 1 under `golden/saves/` loads with all its facts and
//! promoted entities, and its report names only generators that were added.

use std::{fs, path::Path};

use palimpsest_core::{command::Core, save::Difference, setting::Setting};

/// The sample saves that milestone 1 wrote. Each has the setting of its name.
const OF_MILESTONE_1: [&str; 3] = ["v1", "v1-market", "v1-narrator"];

#[test]
fn every_sample_save_of_milestone_1_loads_with_all_that_it_has() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for name in OF_MILESTONE_1 {
        let save = root.join(format!("../../golden/saves/{name}.jsonl"));
        let save = fs::read_to_string(save).unwrap();
        let setting = root.join(format!("tests/fixtures/saves/{name}/setting.toml"));
        let setting = Setting::load(&setting).unwrap_or_else(|e| panic!("{e}"));
        let (core, report) =
            Core::load(setting, save.as_bytes()).unwrap_or_else(|e| panic!("{name}: {e}"));
        for difference in &report.differences {
            let added = matches!(
                difference,
                Difference::Generator {
                    saved: None,
                    here: Some(_),
                    ..
                }
            );
            assert!(added, "{name}: {difference:?}");
        }
        // Each line after the header is a promoted entity or a fact, and the game writes each
        // as it was.
        let again = String::from_utf8(core.save().unwrap()).unwrap();
        let body = |text: &str| text.lines().skip(1).map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(body(&again), body(&save), "{name}");
        let facts = body(&save);
        let facts = facts.iter().filter(|line| line.starts_with("{\"fact\":"));
        assert_eq!(core.facts().len(), facts.count(), "{name}");
    }
}
