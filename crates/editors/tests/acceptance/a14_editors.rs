//! A14: in a real browser, the editors open the demo pack, change a field, write a valid pack
//! file, show the merged record and its source pack, preview a generator by seed, and open the
//! fact log of a save. The world is a copy of the demo, and the save is made here, through the
//! core. What of the demo and of the pages this needs is in
//! `docs/adr/0014-editors-front-end-and-browser-test.md`, "What A14 relies on".

use std::{collections::BTreeSet, fs, path::Path};

use palimpsest_core::{
    clock::GameTime,
    command::{Command, Core},
    generators::{GeneratorSet, Params},
    record::RecordType,
    setting::Setting,
};
use serde_json::Value;

use crate::{browser::Browser, directory::Directory, editors::Editors};

const PACK: &str = "demo";
/// A record of that pack, whose name no other pack of the demo sets.
const REALM: &str = "auth:/corrowan";
const NAME: &str = "A name of the A14 test";
const SAVE: &str = "a14.jsonl";

fn load(setting: &Path) -> Setting {
    Setting::load(setting).unwrap_or_else(|problems| panic!("{problems}"))
}

/// The name of the realm in the pack, and in the merged record.
fn names(setting: &Setting) -> [&str; 2] {
    let pack = setting.packs().iter().find(|p| p.manifest.id == PACK);
    let written = &pack.unwrap().records[&(RecordType::Realm, REALM.to_owned())];
    let merged = setting.record(RecordType::Realm, REALM).unwrap();
    [&written.fields["name"], merged.get("name").unwrap()].map(|name| name.as_str().unwrap())
}

/// The seq, the time, the cause and the kind of each fact in a save. A cause or a kind with more
/// to it is an object with its name: the name of a rule is what the cause is.
fn facts(save: &[u8]) -> Vec<[String; 4]> {
    let lines = str::from_utf8(save).unwrap().lines();
    let lines = lines.map(|line| serde_json::from_str::<Value>(line).unwrap());
    let facts = lines.filter_map(|mut line| line.get_mut("fact").map(Value::take));
    facts
        .map(|fact| {
            let cause = match &fact["cause"] {
                Value::Object(cause) => cause.values().next().unwrap(),
                cause => cause,
            };
            let kind = fact["kind"].as_object().unwrap().keys().next().unwrap();
            [
                fact["seq"].to_string(),
                fact["time"].to_string(),
                cause.as_str().unwrap().to_owned(),
                kind.clone(),
            ]
        })
        .collect()
}

#[test]
fn the_editors_change_a_pack_preview_a_generator_and_show_the_facts_of_a_save() {
    let (copy, setting) = Directory::with_demo("a14");
    let before = load(&setting);
    assert!(!names(&before).contains(&NAME));

    let mut game = Core::new_game(before, 7).unwrap();
    let duration = GameTime(5 * GameTime::HOUR.0);
    game.command(Command::Wait { duration }).unwrap();
    let save = game.save().unwrap();
    let saves = copy.0.join("saves");
    fs::create_dir(&saves).unwrap();
    fs::write(saves.join(SAVE), &save).unwrap();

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
    browser.fill("//textarea[@name='name']", &typed);
    browser.click("//button[.='Save']");

    // It sees the merged record and its source pack.
    browser.see("//tr[th='name']/td[1]", &typed);
    browser.see("//tr[th='name']/td[2]", PACK);

    // The file of the pack is valid, and has the new value.
    let after = load(&setting);
    assert_eq!(names(&after), [NAME; 2]);

    // It previews a generator by seed: the hash is the one that the core gives.
    let mut bodies = after.records(RecordType::Body).map(|(id, _)| id);
    let parent = bodies.find(|id| after.body(id).is_some()).unwrap();
    let params = Params::Terrain {
        body: after.body(parent).unwrap(),
        params: after.generator_params().terrain.clone(),
    };
    browser.click_link("Generators");
    browser.click_link("terrain");
    let mut hashes = BTreeSet::new();
    for seed in [7, u64::MAX] {
        let set = GeneratorSet::standard();
        let content = set.generate(seed, &parent.parse().unwrap(), &params);
        let hash = content.unwrap().hash().unwrap();
        browser.fill("//input[@name='seed']", &seed.to_string());
        browser.fill("//input[@name='parent']", parent);
        browser.click("//button[.='Run']");
        browser.see("//main//*", &hash);
        hashes.insert(hash);
    }
    assert_eq!(hashes.len(), 2);

    // It opens the fact log of the save, and sees each fact with its cause.
    browser.click_link("Saves");
    browser.click_link(SAVE);
    let facts = facts(&save);
    let causes: BTreeSet<_> = facts.iter().map(|[_, _, cause, _]| &cause[..]).collect();
    assert!(causes.is_superset(&BTreeSet::from(["player", "market"])));
    for [seq, time, cause, kind] in &facts {
        let row = format!("//tr[th='{seq}'][td[1]='{time}']");
        let shown = format!("[contains(td[2], '{cause}')][contains(td[3], '{kind}')]");
        browser.find(&format!("{row}{shown}"));
    }
}
