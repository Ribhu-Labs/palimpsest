//! The universe inspector: the lines of a save, and what a run forward changes of them. The rules
//! are in `docs/adr/0014-editors-front-end-and-browser-test.md`, "Previews and saves".

use std::{fs, path::PathBuf, process::Command};

use palimpsest_core::{command::Core, narrator::FakeProvider, setting::Setting};
use serde_json::Value;

// The helpers are shared with other targets, and each may have a part that no test here uses.
#[allow(dead_code)]
#[path = "support/directory.rs"]
mod directory;
#[allow(dead_code)]
#[path = "support/editors.rs"]
mod editors;
#[path = "support/pages.rs"]
mod pages;
#[allow(dead_code)]
#[path = "support/saves.rs"]
mod saves;

use directory::Directory;
use pages::{page, rows_below, section};
use saves::{DEPOT, Saves, a_game, consult, fixture, new_game_of, text_of, wait};

fn one_market() -> PathBuf {
    fixture("one-market")
}

/// The state of the line of the market, as a page shows it.
fn market_state(game: &Core) -> String {
    let market = game.market(&format!("{DEPOT}/market").parse().unwrap());
    let market = market.unwrap();
    format!("{{\"price\":{},\"stock\":{}}}", market.price, market.stock)
}

/// The state of the line of the shift, as the fact of the last outcome gives it.
fn shift_state(game: &Core) -> String {
    let save = text_of(game.save().unwrap());
    let shift = save.lines().rev().find_map(|line| {
        let line: Value = serde_json::from_str(line).unwrap();
        line["fact"]["kind"]["fallback_shift"]["percent"].as_i64()
    });
    format!("percent: {}", shift.expect("a consult has ended"))
}

/// The rows of the changed entities of a run forward of one hour, which `game` then makes too.
fn run_forward(saves: &Saves, game: &mut Core) -> Vec<Vec<String>> {
    fs::write(saves.saves.join("one"), game.save().unwrap()).unwrap();
    let html = page(&saves.editors, "/forward?save=one&ticks=1");
    wait(game, 1);
    rows_below(&html, "Changed entities")
}

/// A1 of #273: a changed line has its state before and after, and an unchanged one is not there.
#[test]
fn a_run_forward_shows_each_entity_line_that_changed() {
    let saves = Saves::on("inspector-changed", &one_market());
    let market = format!("{DEPOT}/market");
    let row = |kind: &str, before: &str, after: &str| {
        [&market[..], kind, before, after].map(str::to_owned)
    };

    // No tick has changed the market of a new game, so it has no line yet.
    let mut game = new_game_of(&one_market());
    let shown = run_forward(&saves, &mut game);
    let after = market_state(&game);
    assert_eq!(shown, [row("market", "not stored", &after)]);

    // It has a line of the player and one of an item too, and the wait leaves both as they are.
    // Its third consult stays open, because its provider never answers. The second is only there
    // because its fallback has the percent of the first.
    let mut game = a_game(&one_market());
    consult(&mut game);
    let silent = FakeProvider::from_transcript(r#"[{"reply":"never"}]"#).unwrap();
    game.set_provider(Some(Box::new(silent)));
    consult(&mut game);
    let (shift, state) = (shift_state(&game), market_state(&game));
    let shown = run_forward(&saves, &mut game);
    let (new_shift, new_state) = (shift_state(&game), market_state(&game));
    assert_ne!(shift, new_shift);
    assert_ne!(state, new_state);
    let expected = [
        row("demand", &shift, &new_shift),
        row("market", &state, &new_state),
    ];
    assert_eq!(shown, expected);
}

/// Only the header comes from the file. The other lines are those that the core writes of the
/// game, so a number that the file has in another form reads as the core writes it.
#[test]
fn the_page_of_a_save_shows_the_lines_that_the_core_writes() {
    let saves = Saves::on("inspector-written", &one_market());
    let mut game = new_game_of(&one_market());
    wait(&mut game, 2);
    let save = text_of(game.save().unwrap());
    // Only the line of the player has a position. Its numbers are written without a point here.
    let (start, rest) = save.split_once("\"coordinates\":[").unwrap();
    let (_, end) = rest.split_once(']').unwrap();
    let typed = format!("{start}\"coordinates\":[-189247,3888720,228133]{end}");
    let entities = rows_below(&saves.page_of(typed), "Stored entities");
    let player = entities.iter().find(|row| row[1] == "player").unwrap();
    let written = "\"coordinates\":[-189247.0,3888720.0,228133.0]";
    assert!(player[2].contains(written), "{player:?}");
}

/// A2 of #273: the pack with the site, the item and the market is taken out of the setting.
#[test]
fn a_save_loaded_without_a_pack_shows_every_line_of_its_file() {
    let less = Directory::new("inspector-less-setting");
    let from = one_market().with_file_name(".");
    let mut cp = Command::new("cp");
    cp.arg("-r").args([&from, &less.0]);
    assert!(cp.status().unwrap().success());
    let setting = less.0.join("setting.toml");
    fs::write(&setting, "id = \"one-market\"\npacks = [\"base\"]\n").unwrap();

    let save = text_of(a_game(&one_market()).save().unwrap());
    let whole = Saves::on("inspector-whole", &one_market()).page_of(&save);
    let without = Saves::on("inspector-less", &setting).page_of(&save);
    let report = section(&without, "Load report");
    assert!(
        report.contains("pack `trade`: version 0.1.0 in the save, none here"),
        "{report}"
    );
    let header = rows_below(&without, "Header");
    let packs = header.iter().find(|row| row[0] == "packs").unwrap();
    assert!(packs[1].contains("\"id\":\"trade\""), "{packs:?}");

    let mut shown = 0;
    for heading in ["Stored entities", "Fact log"] {
        let rows = rows_below(&without, heading);
        assert_eq!(rows, rows_below(&whole, heading));
        shown += rows.len();
    }
    // Every line but the header.
    assert_eq!(shown, save.lines().count() - 1);

    // The game that is loaded writes the same lines, so the page needs no list of lost ones.
    let (game, _) = Core::load(Setting::load(&setting).unwrap(), save.as_bytes()).unwrap();
    let written = text_of(game.save().unwrap());
    assert_eq!(
        written.lines().skip(1).collect::<Vec<_>>(),
        save.lines().skip(1).collect::<Vec<_>>()
    );
}
