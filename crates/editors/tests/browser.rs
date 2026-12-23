//! The editors in a real browser, which `scripts/ci-install.sh` installs.

use std::path::Path;

#[path = "support/browser.rs"]
mod browser;
#[path = "support/editors.rs"]
mod editors;

use browser::Browser;
use editors::Editors;

#[test]
fn a_merged_record_shows_its_values_and_the_pack_that_set_each() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let editors = Editors::start(&root.join("settings/demo/setting.toml"));
    let browser = Browser::start();

    browser.open(&editors.url);
    browser.click_link("demo-addon");
    browser.click_link("auth:/corrowan/dassery/tannerow/r2-1100-960/site-0");

    // The add-on changes the name and leaves the kind.
    browser.see("//tr[th='name']/td[1]", "\"Gantry Nine Depot\"");
    browser.see("//tr[th='name']/td[2]", "demo-addon");
    browser.see("//tr[th='name']/td[3]", "demo");
    browser.see("//tr[th='kind']/td[1]", "\"settlement\"");
    browser.see("//tr[th='kind']/td[2]", "demo");
}
