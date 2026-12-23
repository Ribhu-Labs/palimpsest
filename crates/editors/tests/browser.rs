//! The editors in a real browser, which `scripts/ci-install.sh` installs.

use std::{fs, path::Path};

use palimpsest_core::{record::RecordType, setting::Setting};

#[path = "support/browser.rs"]
mod browser;
#[path = "support/directory.rs"]
mod directory;
#[path = "support/editors.rs"]
mod editors;

use browser::Browser;
use directory::Directory;
use editors::Editors;

const SITE: &str = "auth:/corrowan/dassery/tannerow/r2-1100-960/site-0";

#[test]
fn a_merged_record_shows_its_values_and_the_pack_that_set_each() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let editors = Editors::start(&root.join("settings/demo/setting.toml"));
    let browser = Browser::start();

    browser.open(&editors.url);
    browser.click_link("demo-addon");
    browser.click_link(SITE);

    // The add-on changes the name and leaves the kind.
    browser.see("//tr[th='name']/td[1]", "\"Gantry Nine Depot\"");
    browser.see("//tr[th='name']/td[2]", "demo-addon");
    browser.see("//tr[th='name']/td[3]", "demo");
    browser.see("//tr[th='kind']/td[1]", "\"settlement\"");
    browser.see("//tr[th='kind']/td[2]", "demo");
}

#[test]
fn a_changed_field_is_written_to_its_pack_and_shown_in_the_merged_record() {
    let (copy, setting) = Directory::with_demo("browser-edit");
    let file = copy.0.join("packs/demo-addon/records/changes.toml");
    let before = fs::read_to_string(&file).unwrap();
    let editors = Editors::start(&setting);
    let browser = Browser::start();

    browser.open(&editors.url);
    browser.click_link("demo-addon");
    browser.click_link(SITE);
    browser.click_link("Edit in demo-addon");
    browser.fill("//textarea[@name='name']", "\"Gantry Nine Yard\"");
    browser.click("//button[.='Save']");

    browser.see("//tr[th='name']/td[1]", "\"Gantry Nine Yard\"");
    browser.see("//tr[th='name']/td[2]", "demo-addon");
    browser.see("//tr[th='name']/td[3]", "demo");

    let after = fs::read_to_string(&file).unwrap();
    let lines = before.lines().zip(after.lines());
    let changed: Vec<_> = lines.filter(|(old, new)| old != new).collect();
    let line = (
        "name = \"Gantry Nine Depot\"",
        "name = \"Gantry Nine Yard\"",
    );
    assert_eq!(changed, [line]);
    // No line is new or gone, and the line ends are the same.
    assert_eq!(after, before.replace(line.0, line.1));

    let loaded = Setting::load(&setting).unwrap();
    let site = loaded.record(RecordType::Site, SITE).unwrap();
    assert_eq!(site.get("name").unwrap().as_str(), Some("Gantry Nine Yard"));
}
