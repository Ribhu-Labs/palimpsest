//! The editors in a real browser, which `scripts/ci-install.sh` installs.

use std::{fs, path::Path};

use palimpsest_core::{
    clock::GameTime,
    command::{Command, Core, MOST_WAIT},
    record::RecordType,
    setting::Setting,
};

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

/// The editors on a copy of the demo, with a save of a new game that waited two hours. `change`
/// gives the text of the save that is written.
fn with_save(test: &str, change: fn(String) -> String) -> (Directory, Core, Editors) {
    let (copy, setting) = Directory::with_demo(test);
    with_save_of(copy, &setting, change)
}

/// As [`with_save`], on this setting, with the save in `copy`.
fn with_save_of(
    copy: Directory,
    setting: &Path,
    change: fn(String) -> String,
) -> (Directory, Core, Editors) {
    let mut game = Core::new_game(Setting::load(setting).unwrap(), 7).unwrap();
    wait(&mut game, 2);
    let saves = copy.0.join("saves");
    fs::create_dir(&saves).unwrap();
    let save = String::from_utf8(game.save().unwrap()).unwrap();
    fs::write(saves.join("one.jsonl"), change(save)).unwrap();
    let arguments = ["--setting".as_ref(), setting.as_ref()];
    let arguments = [arguments, ["--saves".as_ref(), saves.as_ref()]].concat();
    let editors = Editors::launch(&arguments).expect("the editors start");
    (copy, game, editors)
}

fn wait(game: &mut Core, hours: u64) {
    let duration = GameTime(hours * GameTime::HOUR.0);
    game.command(Command::Wait { duration }).unwrap();
}

/// The stock and the price of the one market of the setting.
fn market(game: &Core) -> [String; 2] {
    let (id, _) = game.setting().records(RecordType::Market).next().unwrap();
    let market = game.market(&id.parse().unwrap()).unwrap();
    [market.stock, market.price].map(|number| number.to_string())
}

/// A3: the run is in memory, and the save stays as it is. The setting is a small one with one
/// market, so that the facts of the run can be counted.
#[test]
fn a_save_runs_forward_and_stays_as_it_is() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let setting = manifest.join("tests/fixtures/one-market/setting.toml");
    let copy = Directory::new("browser-forward");
    let (copy, mut game, editors) = with_save_of(copy, &setting, |save| save);
    let file = copy.0.join("saves/one.jsonl");
    let save = fs::read(&file).unwrap();
    let browser = Browser::start();

    browser.open(&editors.url);
    browser.click_link("Saves");
    browser.click_link("one.jsonl");
    browser.fill("//input[@name='ticks']", "24");
    browser.click("//button[.='Run forward']");

    let (old, first) = (market(&game), game.facts().len());
    wait(&mut game, 24);
    let new = market(&game);
    assert_ne!(old, new);
    let changed = [&old[0], &new[0], &old[1], &new[1]];
    for (at, number) in changed.into_iter().enumerate() {
        browser.see(
            &format!("//tr[th[contains(., '/market')]]/td[{}]", at + 2),
            number,
        );
    }
    // A3 of #273: the line of the market is among the changed entities.
    let row = "//h2[.='Changed entities']/following-sibling::table[1]\
               //tr[th[contains(., '/market')]]";
    browser.see(&format!("{row}/td[1]"), "market");
    for (column, [stock, price]) in [(2, &old), (3, &new)] {
        let state = format!("{{\"price\":{price},\"stock\":{stock}}}");
        browser.see(&format!("{row}/td[{column}]"), &state);
    }
    // One wait of the player and one fact for each tick.
    let added = &game.facts()[first..];
    assert_eq!(added.len(), 25);
    for fact in added {
        let row = format!("//tr[th='{}']", fact.seq());
        browser.see(&format!("{row}/td[1]"), &fact.time().0.to_string());
    }
    browser.see(&format!("//tr[th='{first}']/td[2]"), "player");
    browser.see(&format!("//tr[th='{}']/td[2]", first + 24), "rule: market");
    assert_eq!(fs::read(&file).unwrap(), save);
}

#[test]
fn too_many_ticks_are_refused_with_the_limit() {
    let (_copy, _, editors) = with_save("browser-ticks", |save| save);
    let most = MOST_WAIT.0 / GameTime::HOUR.0;
    let browser = Browser::start();

    browser.open(&editors.url);
    browser.click_link("Saves");
    browser.click_link("one.jsonl");
    browser.fill("//input[@name='ticks']", &(most + 1).to_string());
    browser.click("//button[.='Run forward']");
    browser.see("//h2", "Not run");
    let why = format!("field `ticks`: must be a whole number from 1 to {most}");
    browser.see("//li", &why);
}

#[test]
fn a_save_from_other_packs_shows_its_load_report() {
    let other = |save: String| save.replacen("\"id\":\"demo-addon\"", "\"id\":\"gone\"", 1);
    let (_copy, game, editors) = with_save("browser-report", other);
    let version = game.setting().packs()[1].manifest.version;
    let browser = Browser::start();

    browser.open(&editors.url);
    browser.click_link("Saves");
    browser.click_link("one.jsonl");
    let gone = format!("pack `gone`: version {version} in the save, none here");
    browser.see("//li", &gone);
    let added = format!("pack `demo-addon`: none in the save, version {version} here");
    browser.see("//li", &added);
}

/// Of the helper itself: XPath has no escape for a quote in a text.
#[test]
fn a_text_with_both_kinds_of_quotes_is_seen() {
    let browser = Browser::start();
    browser.open("data:text/html,<p>\"Kell's \"</p>");
    browser.see("//p", "\"Kell's \"");
}
