//! The universe inspector: the files in a directory of saves, and what is in one of them. The
//! core decides whether a file is a save of the setting. Then a page shows what the lines of the
//! save of the loaded game hold. Nothing here writes a file.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Display,
    fs::{self, File},
    io::{self, Read},
    path::Path,
};

use palimpsest_core::{
    clock::GameTime,
    command::{Command, Core, MOST_WAIT},
    fact::Cause,
    market::Market,
    record::RecordType,
    save::{Difference, LoadReport, MOST_BYTES},
    setting::Setting,
};
use serde_json::Value;

use crate::{
    http::Answer,
    pages::{Query, escape, link, list, message, page_with, row, table},
};

/// The most macro ticks of a run forward: one for each whole hour of the longest wait.
const MOST_TICKS: u64 = MOST_WAIT.0 / GameTime::HOUR.0;

/// The columns of a table of facts, and the parts of a fact in them.
const FACT: [&str; 4] = ["Seq", "Time", "Cause", "Kind"];
const FACT_PARTS: [&str; 4] = ["seq", "time", "cause", "kind"];

/// The most characters that the load report shows of a name.
const MOST_NAME: usize = 200;

/// The page with the names of the saves in `directory`.
pub fn saves(directory: Option<&Path>) -> Answer {
    let Some(directory) = directory else {
        let how = "To see saves here, start the editors with --saves <directory>.";
        return Answer::new(200, message("Saves", how));
    };
    let names = match names(directory) {
        Ok(names) => names,
        Err(error) => return unreadable(error),
    };
    let links = names.iter().map(|name| {
        let link = link("/save", &[("name", name)], name);
        format!("<li>{link}</li>\n")
    });
    let links: String = links.collect();
    let body = match &links[..] {
        "" => "<p>There is no file in it.</p>".to_owned(),
        links => format!("<ul>\n{links}</ul>"),
    };
    let intro = format!("<p>The files in {}</p>", escape(directory.display()));
    Answer::new(200, page_with("Saves", "", &format!("{intro}\n{body}")))
}

/// The page of the save that a query names: its header, its entities, its facts and its markets,
/// and what differs between it and the setting.
pub fn save(setting: Setting, directory: Option<&Path>, query: &Query) -> Option<Answer> {
    let name = query.get("name")?;
    let (core, report, header, save) = match load(setting, directory?, name)? {
        Ok(loaded) => loaded,
        Err(answer) => return Some(answer),
    };
    let header = header.as_object().into_iter().flatten();
    let header: String = header
        .map(|(name, value)| row(&[name.clone(), say(value)]))
        .collect();
    let differences = match &report.differences[..] {
        [] => "<p>No difference between the save and the setting.</p>".to_owned(),
        differences => list(differences.iter().map(difference)),
    };
    let markets = markets(&core).into_iter().map(|(id, market)| {
        let (stock, price) = (market.stock.to_string(), market.price.to_string());
        row(&[id, market.good, stock, price])
    });
    let entities = rows(&save, "entity", &["id", "kind", "state"]);
    let facts = rows(&save, "fact", &FACT_PARTS);
    let body = format!(
        "{}\n{}\n<h2>Header</h2>\n{}\n<h2>Load report</h2>\n{differences}\n\
         <h2>Macro state</h2>\n{}\n<h2>Stored entities</h2>\n{}\n<h2>Fact log</h2>\n{}",
        run_form(name, "24"),
        units(),
        table(&["Field", "Value"], &header),
        table(
            &["Market", "Good", "Stock", "Price"],
            &markets.collect::<String>()
        ),
        table(&["ID", "Kind", "State"], &entities.collect::<String>()),
        table(&FACT, &facts.collect::<String>()),
    );
    let title = format!("Save {name}");
    Some(Answer::new(200, page_with(&title, "", &body)))
}

/// The page of a run forward: what a wait of some hours does to the entity lines of a save and to
/// the macro state, and what it adds to the facts. The game is in memory only, and the file stays
/// as it is.
pub fn forward(setting: Setting, directory: Option<&Path>, query: &Query) -> Option<Answer> {
    let name = query.get("save")?;
    let (mut core, _, _, before) = match load(setting, directory?, name)? {
        Ok(loaded) => loaded,
        Err(answer) => return Some(answer),
    };
    let title = format!("Run forward: {name}");
    let typed = query.get("ticks").map_or("", |ticks| ticks);
    let refused = |why: String| {
        let form = run_form(name, typed);
        let body = format!("<h2>Not run</h2>\n{}\n{form}", list([why]));
        Some(Answer::new(422, page_with(&title, "", &body)))
    };
    // Compared before it is multiplied, which could go past the largest number.
    let ticks = typed.trim().parse().ok();
    let Some(ticks) = ticks.filter(|ticks| (1..=MOST_TICKS).contains(ticks)) else {
        return refused(format!("field `ticks`: must be {}", ticks_allowed()));
    };
    let (facts, old) = (core.facts().to_vec(), markets(&core));
    let duration = GameTime(ticks * GameTime::HOUR.0);
    if let Err(error) = core.command(Command::Wait { duration }) {
        return refused(error.to_string());
    }
    let save = match core.save() {
        Ok(save) => save,
        Err(error) => return refused(error.to_string()),
    };

    // A wait right after another one is added to that one's fact.
    let pairs = facts.iter().zip(core.facts());
    let same = pairs.take_while(|(old, new)| old == new).count();
    let mut notes = String::new();
    if same < facts.len() {
        notes += "<p>The save ends with a wait. The new one makes that fact longer, so it is the \
                  first fact here.</p>\n";
    }
    let added = &core.facts()[same..];
    if !added
        .iter()
        .any(|fact| matches!(fact.cause(), Cause::Rule(_)))
    {
        notes += "<p>No rule changed anything in this time.</p>\n";
    }
    let added: String = rows(&save, "fact", &FACT_PARTS).skip(same).collect();
    let entities = changed(&before, &save);
    let markets = old.into_iter().zip(markets(&core));
    let markets = markets.map(|((id, old), (_, new))| {
        let numbers = [old.stock, new.stock, old.price, new.price];
        let numbers = numbers.map(|number| number.to_string());
        row(&[&[id, old.good][..], &numbers].concat())
    });
    let head = [
        "Market",
        "Good",
        "Stock before",
        "Stock after",
        "Price before",
        "Price after",
    ];
    let body = format!(
        "<p>Macro ticks: {ticks}, one at each whole hour of the wait. The file of the save is as it \
         was.</p>\n{}\n{}\n<h2>Macro state</h2>\n{}\n<h2>Changed entities</h2>\n{}\n\
         <h2>Facts added</h2>\n{notes}{}",
        run_form(name, typed),
        units(),
        table(&head, &markets.collect::<String>()),
        table(&["ID", "Kind", "State before", "State after"], &entities),
        table(&FACT, &added),
    );
    Some(Answer::new(200, page_with(&title, "", &body)))
}

fn ticks_allowed() -> String {
    format!("a whole number from 1 to {MOST_TICKS}")
}

/// The form that runs a save forward, with `ticks` in its field.
fn run_form(name: &str, ticks: &str) -> String {
    format!(
        "<h2>Run forward</h2>\n<p>It shows what would change by itself in the next hours: the \
         markets at each macro tick, and the outcome of a consult that is still open. A tick can also \
         stop a line that a market supplies, or let it run again, which is among the facts added. \
         Nothing is written to the save.</p>\n<form action=\"/forward\">\n\
         <input type=\"hidden\" name=\"save\" value=\"{}\">\n\
         <p><label>ticks<br>\n<input name=\"ticks\" value=\"{}\"> <small>{}</small></label></p>\n\
         <p><button>Run forward</button></p>\n</form>",
        escape(name),
        escape(ticks),
        ticks_allowed(),
    )
}

fn units() -> String {
    let hour = GameTime::HOUR.0;
    format!("<p>Times and durations are in time units: {hour} are one game hour.</p>")
}

/// The names of the files in the directory, in order. A link can lead out of it and a pipe can
/// have no end, so they are left out, and so is a name that is not UTF-8.
fn names(directory: &Path) -> io::Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        if entry.file_type()?.is_file()
            && let Ok(name) = entry.file_name().into_string()
        {
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}

/// The bytes of the file with this name, if the directory has one. `name` comes from a request:
/// it is only compared, and never a part of a path.
fn read(directory: &Path, name: &str) -> io::Result<Option<Vec<u8>>> {
    let names = names(directory)?;
    let Some(name) = names.iter().find(|found| *found == name) else {
        return Ok(None);
    };
    let file = File::open(directory.join(name))?;
    // One byte more than a save can have, and then the core refuses it.
    let mut save = Vec::new();
    file.take(MOST_BYTES as u64 + 1).read_to_end(&mut save)?;
    Ok(Some(save))
}

fn unreadable(error: io::Error) -> Answer {
    let why = format!("cannot read the directory of the saves or a file in it: {error}");
    Answer::new(500, message("Not read", &why))
}

/// The game of a save, the load report, the header of the file and the save that the core writes
/// of the game, or the answer that says why there is none.
type Loaded = Result<(Core, LoadReport, Value, Vec<u8>), Answer>;

/// `None` if the directory has no such file.
fn load(setting: Setting, directory: &Path, name: &str) -> Option<Loaded> {
    let file = match read(directory, name) {
        Ok(file) => file?,
        Err(error) => return Some(Err(unreadable(error))),
    };
    // As for a setting that does not load, the reason is what the user came for.
    let refused = |heading: &str, error: &dyn Display| {
        let body = format!("<h2>{heading}</h2>\n{}", list([error]));
        let title = format!("Save {name}");
        Err(Answer::new(200, page_with(&title, "", &body)))
    };
    Some(match Core::load(setting, &file) {
        Ok((core, report)) => match core.save() {
            Ok(save) => {
                let header = lines(&file).next().unwrap_or_default();
                Ok((core, report, header, save))
            }
            Err(error) => refused("The game of the save cannot be written", &error),
        },
        Err(error) => refused("The save does not load", &error),
    })
}

/// The lines of a save that the core has read or written, so each of them is JSON.
fn lines(save: &[u8]) -> impl Iterator<Item = Value> {
    let lines = save.split(|byte| *byte == b'\n');
    lines.filter_map(|line| serde_json::from_slice(line).ok())
}

/// A row of a table for each line of `save` that has a `name`, with these parts of it.
fn rows(save: &[u8], name: &str, parts: &[&str]) -> impl Iterator<Item = String> {
    lines(save).filter_map(move |line| {
        let line = line.get(name)?;
        let cells: Vec<_> = parts.iter().map(|part| say(&line[*part])).collect();
        Some(row(&cells))
    })
}

/// The states of the entity lines of a save, by ID and kind: one ID can have lines of two kinds.
fn entities(save: &[u8]) -> BTreeMap<(String, String), Value> {
    let entities = lines(save).filter_map(|mut line| {
        let entity = line.get_mut("entity")?;
        let key = (say(&entity["id"]), say(&entity["kind"]));
        Some((key, entity["state"].take()))
    });
    entities.collect()
}

/// A row for each entity line that differs between two saves, with its state in each.
fn changed(before: &[u8], after: &[u8]) -> String {
    let (before, after) = (entities(before), entities(after));
    let keys: BTreeSet<_> = before.keys().chain(after.keys()).collect();
    let keys = keys.into_iter();
    let keys = keys.filter(|key| before.get(*key) != after.get(*key));
    let rows = keys.map(|key| {
        let state = |lines: &BTreeMap<_, _>| lines.get(key).map_or("not stored".to_owned(), say);
        let (id, kind) = key.clone();
        row(&[id, kind, state(&before), state(&after)])
    });
    rows.collect()
}

/// A value as text. A name with one value to it, as a save has a cause and a kind, reads
/// `rule: market`. So no kind of a fact or of an entity has to be known here.
fn say(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Object(fields) if fields.len() == 1 => {
            let fields = fields.iter();
            let fields = fields.map(|(name, value)| format!("{name}: {}", say(value)));
            fields.collect()
        }
        value => value.to_string(),
    }
}

/// Each market that a pack has, as it is now, with its ID.
fn markets(core: &Core) -> Vec<(String, Market)> {
    let ids = core.setting().records(RecordType::Market);
    let markets = ids.filter_map(|(id, _)| Some((id.to_owned(), core.market(&id.parse().ok()?)?)));
    markets.collect()
}

/// A line of the load report. The names of generators and packs are any text of the save.
fn difference(difference: &Difference) -> String {
    let name = |text: &str| {
        let mut shown: String = text.escape_debug().take(MOST_NAME).collect();
        if text.escape_debug().nth(MOST_NAME).is_some() {
            shown += "... [cut]";
        }
        format!("`{shown}`")
    };
    let names = |ids: &[String]| ids.iter().map(|id| name(id)).collect::<Vec<_>>().join(", ");
    match difference {
        Difference::Generator {
            name: id,
            saved,
            here,
        } => {
            let version = |version: &Option<u32>| {
                version.map_or("none".to_owned(), |number| format!("version {number}"))
            };
            let (saved, here) = (version(saved), version(here));
            format!("generator {}: {saved} in the save, {here} here", name(id))
        }
        Difference::PackMissing { id, version } => {
            format!(
                "pack {}: version {version} in the save, none here",
                name(id)
            )
        }
        Difference::PackVersion { id, saved, here } => {
            let id = name(id);
            format!("pack {id}: version {saved} in the save, version {here} here")
        }
        Difference::PackContent { id, version } => {
            format!(
                "pack {}: version {version} in both, with other files",
                name(id)
            )
        }
        Difference::PackAdded { id, version } => {
            format!(
                "pack {}: none in the save, version {version} here",
                name(id)
            )
        }
        Difference::PackOrder { saved, here } => {
            let (saved, here) = (names(saved), names(here));
            format!("the order of the packs: {saved} in the save, {here} here")
        }
        Difference::Player { saved, here } => {
            let here = here.as_ref().map_or("none", |id| id.as_str());
            format!("the player: {saved} in the save, {here} here. The game keeps {saved}")
        }
        Difference::PlayerBody { body } => {
            format!("the player is on {body}, which is no body with regions here")
        }
        Difference::ItemParent {
            item,
            saved,
            here: Some(here),
        } => format!("item {item}: was in {saved}, which is not here. It is now in {here}"),
        Difference::ItemParent { item, saved, .. } => format!(
            "item {item}: was in {saved}, on a body that is not here. It is only in the save"
        ),
        _ => "a difference that the editors have no words for".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The core gives such a kind when a later Issue adds it. Nothing here may need to know it.
    #[test]
    fn a_kind_of_fact_that_is_not_known_here_is_shown() {
        let save = b"{\"format\":1}\n\
            {\"fact\":{\"seq\":3,\"time\":5,\"cause\":{\"wind\":\"<west>\"},\"kind\":{\"sung\":{\"a\":[1,2],\"b\":null}}}}\n\
            {\"entity\":{\"id\":\"auth:/a\",\"kind\":\"song\",\"state\":\"loud\"}}\n";
        let facts: String = rows(save, "fact", &["seq", "time", "cause", "kind"]).collect();
        let kind = "sung: {&quot;a&quot;:[1,2],&quot;b&quot;:null}";
        let expected = format!(
            "<tr><th scope=\"row\">3</th><td>5</td><td>wind: &lt;west&gt;</td><td>{kind}</td></tr>\n"
        );
        assert_eq!(facts, expected);
        let entities: String = rows(save, "entity", &["id", "kind", "state"]).collect();
        let expected = "<tr><th scope=\"row\">auth:/a</th><td>song</td><td>loud</td></tr>\n";
        assert_eq!(entities, expected);
    }

    /// No command takes an entity line away today, and no kind but the known ones has a line.
    #[test]
    fn a_line_that_is_gone_new_or_changed_is_among_the_changed_ones() {
        let entity = |id: &str, kind: &str, state: u8| {
            format!("{{\"entity\":{{\"id\":\"{id}\",\"kind\":\"{kind}\",\"state\":{state}}}}}\n")
        };
        let same = entity("auth:/a", "song", 1);
        let before = [
            &same,
            &entity("auth:/b", "song", 1),
            &entity("auth:/c", "song", 1),
        ];
        let after = [
            &same,
            &entity("auth:/c", "song", 2),
            &entity("auth:/c", "tune", 3),
        ];
        let lines = |save: [&String; 3]| save.map(String::as_str).concat().into_bytes();
        let row = |cells: [&str; 4]| row(&cells.map(str::to_owned));
        let expected = [
            row(["auth:/b", "song", "1", "not stored"]),
            row(["auth:/c", "song", "1", "2"]),
            row(["auth:/c", "tune", "not stored", "3"]),
        ];
        assert_eq!(changed(&lines(before), &lines(after)), expected.concat());
    }
}
