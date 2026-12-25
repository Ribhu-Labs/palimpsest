//! A14: in a real browser, the editors open the demo pack, change a field, write a valid pack
//! file, show the merged record and its source pack, preview a generator by seed, and open the
//! fact log of a save. The world is a copy of the demo, and the save is made here, through the
//! core. What of the demo and of the pages this needs is in
//! `docs/adr/0014-editors-front-end-and-browser-test.md`, "What A14 relies on".

use std::{
    collections::{BTreeMap, BTreeSet},
    fs, mem,
    path::Path,
};

use palimpsest_core::{
    clock::GameTime,
    command::{Command, Core},
    fact::{Cause, FactKind, MacroFact, PlayerFact},
    generators::{GeneratorSet, Params},
    pack::{PackRecord, RecordKey},
    record::RecordType,
    setting::Setting,
};

use crate::{browser::Browser, directory::Directory, editors::Editors};

const PACK: &str = "demo";
/// A record of that pack, whose name no other pack of the demo sets.
const REALM: &str = "auth:/corrowan";
const NAME: &str = "A name of the A14 test";
const SAVE: &str = "a14.jsonl";

fn load(setting: &Path) -> Setting {
    Setting::load(setting).unwrap_or_else(|problems| panic!("{problems}"))
}

/// The records of each pack, by its ID.
fn records(setting: &Setting) -> BTreeMap<String, BTreeMap<RecordKey, PackRecord>> {
    let packs = setting.packs().iter();
    let packs = packs.map(|pack| (pack.manifest.id.clone(), pack.records.clone()));
    packs.collect()
}

#[test]
fn the_editors_change_a_pack_preview_a_generator_and_show_the_facts_of_a_save() {
    let (copy, setting) = Directory::with_demo("a14");
    let before = load(&setting);
    let mut expected = records(&before);
    let realm = (RecordType::Realm, REALM.to_owned());
    let realm = expected.get_mut(PACK).unwrap().get_mut(&realm).unwrap();
    let old = mem::replace(realm.fields.get_mut("name").unwrap(), NAME.into());
    assert_ne!(old, NAME.into());

    let mut game = Core::new_game(before, 7).unwrap();
    let duration = GameTime(2 * GameTime::HOUR.0);
    game.command(Command::Wait { duration }).unwrap();
    let saves = copy.0.join("saves");
    fs::create_dir(&saves).unwrap();
    fs::write(saves.join(SAVE), game.save().unwrap()).unwrap();

    let arguments = ["--setting".as_ref(), setting.as_ref()];
    let arguments = [arguments, ["--saves".as_ref(), saves.as_ref()]].concat();
    let editors = Editors::launch(&arguments).expect("the editors start");
    let browser = Browser::start();

    // It opens the demo pack and changes a field.
    browser.open(&editors.url);
    browser.click_link(PACK);
    browser.click_link(REALM);
    browser.click_link(&format!("Edit in {PACK}"));
    let typed = format!("\"{NAME}\"");
    browser.fill("//*[@name='name']", &typed);
    browser.click("//button[.='Save']");

    // It sees the merged record and its source pack.
    browser.see("//tr[th='name']/td[1]", &typed);
    browser.see("//tr[th='name']/td[2]", PACK);

    // The file of the pack is valid. It has the new value, and nothing else is another.
    let after = load(&setting);
    assert_eq!(records(&after), expected);

    // In a record that two packs share, it sees the merged value and the source of each field.
    let report = after.conflict_report();
    let shared = report.iter().find(|source| !source.overrode.is_empty());
    let shared = shared.expect("a pack of the demo overrides a field of another");
    browser.open(&editors.url);
    browser.click_link(shared.pack);
    browser.click_link(shared.id);
    let record = after.record(shared.record_type, shared.id).unwrap();
    let merged = record.get(shared.field).unwrap().to_string();
    browser.see(&format!("//tr[th='{}']/td[1]", shared.field), &merged);
    for source in &report {
        if (source.record_type, source.id) == (shared.record_type, shared.id) {
            browser.see(&format!("//tr[th='{}']/td[2]", source.field), source.pack);
        }
    }

    // It previews a generator by seed: the hash is the one that the core gives.
    let bodies = after.records(RecordType::Body).map(|(id, _)| id);
    // The last one, because the form can start with the first.
    let parent = bodies.filter(|id| after.body(id).is_some()).last().unwrap();
    let params = Params::Terrain {
        body: after.body(parent).unwrap(),
        params: after.generator_params().terrain.clone(),
    };
    browser.click_link("Generators");
    browser.click_link("terrain");
    let mut hashes = BTreeSet::new();
    // A float cannot hold the second one.
    for seed in [7, (1 << 53) + 1] {
        let set = GeneratorSet::standard();
        let content = set.generate(seed, &parent.parse().unwrap(), &params);
        let hash = content.unwrap().hash().unwrap();
        browser.fill("//input[@name='seed']", &seed.to_string());
        browser.fill("//input[@name='parent']", parent);
        browser.click("//button[.='Run']");
        browser.see("//main//*", &hash);
        browser.find("//main//*[@role='img']");
        hashes.insert(hash);
    }
    assert_eq!(hashes.len(), 2);

    // It opens the fact log of the save, and sees each fact with its cause.
    browser.click_link("Saves");
    browser.click_link(SAVE);
    let facts = game.facts();
    let by_rule = facts.iter().filter(|f| matches!(f.cause(), Cause::Rule(_)));
    assert!((1..facts.len()).contains(&by_rule.count()));
    for fact in facts {
        // Of a cause or a kind that a later version adds, only the row is needed.
        let cause = match fact.cause() {
            Cause::Player => "player",
            Cause::Rule(rule) => rule,
            _ => "",
        };
        let kind = match fact.kind() {
            FactKind::Player(PlayerFact::Waited { .. }) => "waited",
            FactKind::Macro(MacroFact::Markets(_)) => "markets",
            _ => "",
        };
        let row = format!("//tr[th='{}']", fact.seq());
        // The number as a word: another one that contains its digits is another time.
        let words = "concat(' ', normalize-space(td[1]), ' ')";
        let time = format!("[contains({words}, ' {} ')]", fact.time().0);
        let rest = format!("[contains(td[2], '{cause}')][contains(td[3], '{kind}')]");
        browser.find(&format!("{row}{time}{rest}"));
    }
}
