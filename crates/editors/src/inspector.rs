//! The universe inspector: the files in a directory of saves, and what is in one of them. The
//! core decides whether a file is a save of the setting. Then a page shows its lines as they are.
//! Nothing here writes a file.

use std::{
    fs::{self, File},
    io::{self, Read},
    path::Path,
};

use palimpsest_core::{
    clock::GameTime,
    command::Core,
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
    let (core, report, save) = match load(setting, directory?, name)? {
        Ok(loaded) => loaded,
        Err(answer) => return Some(answer),
    };
    let header = lines(&save).next().unwrap_or_default();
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
    let facts = rows(&save, "fact", &["seq", "time", "cause", "kind"]);
    let body = format!(
        "<p>Times and durations are in time units: {} are one game hour.</p>\n\
         <h2>Header</h2>\n{}\n<h2>Load report</h2>\n{differences}\n\
         <h2>Macro state</h2>\n{}\n<h2>Stored entities</h2>\n{}\n<h2>Fact log</h2>\n{}",
        GameTime::HOUR.0,
        table(&["Field", "Value"], &header),
        table(
            &["Market", "Good", "Stock", "Price"],
            &markets.collect::<String>()
        ),
        table(&["ID", "Kind", "State"], &entities.collect::<String>()),
        table(
            &["Seq", "Time", "Cause", "Kind"],
            &facts.collect::<String>()
        ),
    );
    let title = format!("Save {name}");
    Some(Answer::new(200, page_with(&title, "", &body)))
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

/// The game of a save, the load report and the bytes, or the answer that says why there is none.
/// `None` if the directory has no such file.
type Loaded = Result<(Core, LoadReport, Vec<u8>), Answer>;

fn load(setting: Setting, directory: &Path, name: &str) -> Option<Loaded> {
    let save = match read(directory, name) {
        Ok(save) => save?,
        Err(error) => return Some(Err(unreadable(error))),
    };
    Some(match Core::load(setting, &save) {
        Ok((core, report)) => Ok((core, report, save)),
        // As for a setting that does not load, the reason is what the user came for.
        Err(error) => {
            let body = format!("<h2>The save does not load</h2>\n{}", list([error]));
            let title = format!("Save {name}");
            Err(Answer::new(200, page_with(&title, "", &body)))
        }
    })
}

/// The lines of a save that the core has read, so each of them is JSON.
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
        } => format!("item {item}: dropped in {saved}, which is not here. It is now in {here}"),
        Difference::ItemParent { item, saved, .. } => format!(
            "item {item}: dropped in {saved}, on a body that is not here. It is only in the save"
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
}
