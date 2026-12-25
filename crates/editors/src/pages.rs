//! The pages, as HTML, and the save of a changed field. Each answer is made from the setting's
//! files as they are now.

use std::{borrow::Cow, collections::BTreeMap, fmt::Display, fs, path::Path};

use palimpsest_core::{
    pack::{Pack, Problems},
    record::RecordType,
    setting::Setting,
};
use toml_edit::Value;

use crate::{
    edit::{self, Key},
    http::Answer,
    inspector, preview,
};

/// The part of a URL after the `?`, or a form.
pub type Query<'a> = BTreeMap<Cow<'a, str>, Cow<'a, str>>;

const EDIT: &str = "/edit";

/// Whether the page of `url` takes a post.
pub fn takes_form(url: &str) -> bool {
    url.split('?').next() == Some(EDIT)
}

/// The answer to a GET of `url`, or to a post of `form` to a page that takes one. `path` is that
/// of the setting, and `saves` that of the directory of the saves.
pub fn answer(path: &Path, saves: Option<&Path>, url: &str, form: Option<&[u8]>) -> Answer {
    let (page, query) = url.split_once('?').unwrap_or((url, ""));
    let query: Query = form_urlencoded::parse(query.as_bytes()).collect();
    let setting = match Setting::load(path) {
        Ok(setting) => setting,
        Err(problems) => {
            // For who posts a form, this is why nothing is saved.
            let status = if form.is_some() { 422 } else { 200 };
            let title = "The setting does not load";
            return Answer::new(status, page_with(title, "", &list(problems.0)));
        }
    };
    let shown = |html| Answer::new(200, html);
    let answer = match (page, form) {
        ("/", None) => Some(shown(packs(&setting))),
        ("/pack", None) => pack(&setting, &query).map(shown),
        ("/record", None) => record(&setting, &query).map(shown),
        (EDIT, None) => edit(&setting, &query),
        (EDIT, Some(form)) => save(path, &setting, &query, form),
        ("/preview", None) => preview::answer(&setting, &query),
        ("/saves", None) => Some(inspector::saves(saves)),
        ("/save", None) => inspector::save(setting, saves, &query),
        ("/forward", None) => inspector::forward(setting, saves, &query),
        _ => None,
    };
    answer.unwrap_or_else(|| {
        let html = message("Not found", "The editors have no such page.");
        Answer::new(404, html)
    })
}

/// A page that only says something.
pub fn message(title: &str, text: &str) -> String {
    page_with(title, "", &format!("<p>{}</p>", escape(text)))
}

pub fn list(problems: impl IntoIterator<Item = impl Display>) -> String {
    let problems = problems.into_iter();
    let list: String = problems
        .map(|problem| format!("<li><pre>{}</pre></li>\n", escape(problem)))
        .collect();
    format!("<ul>\n{list}</ul>")
}

/// The setting's packs in load order.
fn packs(setting: &Setting) -> String {
    let mut rows = String::new();
    for pack in setting.packs() {
        let manifest = &pack.manifest;
        let needs = manifest.dependencies.iter();
        let needs: Vec<_> = needs
            .map(|needed| format!("{} {} or later", needed.id, needed.version))
            .collect();
        rows += &format!(
            "<tr><th scope=\"row\">{}</th><td>{}</td><td>{}</td></tr>\n",
            pack_link(&manifest.id),
            manifest.version,
            escape(needs.join(", "))
        );
    }
    let body = format!(
        "<p>The packs in load order: a later one changes the records of those before it.</p>\n\
         {}",
        table(&["Pack", "Version", "Needs"], &rows)
    );
    page_with(&format!("Setting {}", setting.id()), "", &body)
}

/// The records of one pack, by type.
fn pack(setting: &Setting, query: &Query) -> Option<String> {
    let id = query.get("id")?;
    let pack = setting.packs().iter().find(|p| p.manifest.id == *id)?;
    let mut body = format!("<p>Version {}</p>\n", pack.manifest.version);
    for record_type in RecordType::ALL {
        let ids = pack.records.keys().filter(|(t, _)| *t == record_type);
        let links: String = ids
            .map(|(_, id)| format!("<li>{}</li>\n", record_link(record_type, id)))
            .collect();
        if !links.is_empty() {
            body += &format!("<h2>{}</h2>\n<ul>\n{links}</ul>\n", record_type.name());
        }
    }
    Some(page_with(&format!("Pack {id}"), "", &body))
}

/// One record as all packs together give it, and the pack that set each field.
fn record(setting: &Setting, query: &Query) -> Option<String> {
    let (record_type, id) = key(query)?;
    let record = setting.record(record_type, id)?;
    let mut rows = String::new();
    for source in setting.conflict_report() {
        if (source.record_type, source.id) != (record_type, id) {
            continue;
        }
        let overrode: Vec<_> = source.overrode.iter().map(|pack| pack_link(pack)).collect();
        rows += &format!(
            "<tr><th scope=\"row\">{}</th><td>{}</td><td>{}</td><td>{}</td></tr>\n",
            escape(source.field),
            escape(record.get(source.field)?),
            pack_link(source.pack),
            overrode.join(", ")
        );
    }
    let body = table(&["Field", "Value", "Set by", "Overrode"], &rows);
    let has_it = |pack: &&Pack| pack.records.contains_key(&(record_type, id.to_owned()));
    let packs = setting.packs().iter().filter(has_it);
    let edits: String = packs
        .map(|pack| {
            let pack = &pack.manifest.id;
            let name = record_type.name();
            let query = [("pack", &pack[..]), ("type", name), ("id", id)];
            link(EDIT, &query, &format!("Edit in {pack}"))
        })
        .collect();
    let title = format!("{} {id}", record_type.name());
    Some(page_with(&title, &edits, &body))
}

/// The record that a query names.
fn key<'a>(query: &'a Query) -> Option<Key<'a>> {
    let (name, id) = (query.get("type")?, query.get("id")?);
    let record_type = RecordType::ALL.into_iter().find(|t| t.name() == *name)?;
    Some((record_type, id))
}

/// A record as one pack has it.
struct Source<'a> {
    pack: &'a str,
    key: Key<'a>,
    /// The directory of the pack, and the file in it.
    directory: &'a Path,
    file: &'a str,
    text: String,
    /// The paths of its fields.
    fields: Vec<&'static str>,
}

impl<'a> Source<'a> {
    /// What a query names, or the answer if the file cannot be read. The text of the query is
    /// only compared with the names that the loader found.
    fn find(setting: &'a Setting, query: &'a Query) -> Option<Result<Self, Answer>> {
        let (id, key) = (query.get("pack")?, key(query)?);
        let pack = setting.packs().iter().find(|p| p.manifest.id == *id)?;
        let record = pack.records.get(&(key.0, key.1.to_owned()))?;
        let directory = setting.directory(id)?;
        let text = match fs::read_to_string(directory.join(&record.file)) {
            Ok(text) => text,
            Err(error) => {
                let why = format!("cannot read `{}`: {error}", record.file);
                return Some(Err(Answer::new(500, message("Not read", &why))));
            }
        };
        Some(Ok(Self {
            pack: id,
            key,
            directory,
            file: &record.file,
            text,
            fields: key.0.field_paths(key.1),
        }))
    }

    /// The form, below why it was not saved, if it was not. A field has the value that
    /// `typed` has for it, or else that of the file.
    fn form(&self, problems: &[String], typed: &Query) -> Option<String> {
        let mut body = String::new();
        if !problems.is_empty() {
            body += &format!("<h2>Not saved</h2>\n{}\n", list(problems));
        }
        body += "<p>Each value is TOML, as in the pack's file. A field that is left empty is \
                 not set by this pack.</p>\n<form method=\"post\">\n";
        let values = edit::values(&self.text, self.key, &self.fields)?;
        for (field, value) in self.fields.iter().zip(values) {
            let value = typed.get(*field).map_or(value, |typed| typed);
            // HTML drops the first line end in the field.
            body += &format!(
                "<p><label>{field}<br>\n\
                 <textarea name=\"{field}\" rows=\"2\" cols=\"72\">\n{}</textarea></label></p>\n",
                escape(value)
            );
        }
        body += "<p><button>Save</button></p>\n</form>";
        let (record_type, id) = self.key;
        let title = format!("Edit {} {id} in {}", record_type.name(), self.pack);
        let merged = link("/record", &record_query(self.key), "Merged record");
        Some(page_with(&title, &merged, &body))
    }

    /// Writes the fields that `typed` has, if the setting at `path` loads with them.
    fn save(&self, path: &Path, typed: &Query) -> Result<(), (u16, Vec<String>)> {
        let mut problems = Vec::new();
        let mut text = Some(self.text.clone());
        for field in &self.fields {
            let Some(value) = typed.get(*field) else {
                continue;
            };
            // A browser sends every line end as CR LF.
            let value = value.replace("\r\n", "\n");
            let value = match value.trim() {
                "" => None,
                value => match value.parse::<Value>() {
                    Ok(value) => Some(value),
                    Err(error) => {
                        let why = error.to_string();
                        problems.push(format!("field `{field}`: {}", why.trim_end()));
                        continue;
                    }
                },
            };
            text = text.and_then(|text| edit::with_field(&text, self.key, field, value));
        }
        if !problems.is_empty() {
            return Err((422, problems));
        }
        let text = text.ok_or_else(|| {
            let why = format!(
                "`{}` is written in a way that the editors cannot keep: more than the field \
                 would change. Change it by hand.",
                self.file
            );
            (409, vec![why])
        })?;
        Setting::load_with_text(path, self.pack, self.file, &text).map_err(
            |Problems(problems)| (422, problems.iter().map(|p| p.to_string()).collect()),
        )?;
        edit::write(self.directory, self.file, &self.text, &text)
            .map_err(|(status, why)| (status, vec![why]))
    }
}

/// The form for a record in one pack.
fn edit(setting: &Setting, query: &Query) -> Option<Answer> {
    Some(match Source::find(setting, query)? {
        Ok(source) => Answer::new(200, source.form(&[], &Query::new())?),
        Err(unreadable) => unreadable,
    })
}

/// The answer to a post of that form: the merged record, or the form again.
fn save(path: &Path, setting: &Setting, query: &Query, form: &[u8]) -> Option<Answer> {
    let source = match Source::find(setting, query)? {
        Ok(source) => source,
        Err(unreadable) => return Some(unreadable),
    };
    let mut typed = Query::new();
    for (field, value) in form_urlencoded::parse(form) {
        let known = source.fields.iter().any(|path| *path == field);
        if !known || typed.insert(field, value).is_some() {
            let why = "The form has a field twice, or one that the record does not have.";
            return Some(Answer::new(400, message("Refused", why)));
        }
    }
    Some(match source.save(path, &typed) {
        Ok(()) => {
            let mut answer = Answer::new(303, message("Saved", "The merged record is next."));
            let next = url("/record", &record_query(source.key));
            answer.headers = format!("Location: {next}\r\n");
            answer
        }
        Err((status, problems)) => Answer::new(status, source.form(&problems, &typed)?),
    })
}

fn pack_link(id: &str) -> String {
    link("/pack", &[("id", id)], id)
}

fn record_link(record_type: RecordType, id: &str) -> String {
    link("/record", &record_query((record_type, id)), id)
}

fn record_query<'a>((record_type, id): Key<'a>) -> [(&'static str, &'a str); 2] {
    [("type", record_type.name()), ("id", id)]
}

fn url(path: &str, query: &[(&str, &str)]) -> String {
    let query = form_urlencoded::Serializer::new(String::new())
        .extend_pairs(query)
        .finish();
    format!("{path}?{query}")
}

pub fn link(path: &str, query: &[(&str, &str)], text: &str) -> String {
    let url = url(path, query);
    format!("<a href=\"{}\">{}</a>", escape(url), escape(text))
}

/// A row of a table, from its texts. The first one is what the row is about.
pub fn row(cells: &[String]) -> String {
    let cells = cells.iter().map(escape).enumerate();
    let cells = cells.map(|(at, text)| match at {
        0 => format!("<th scope=\"row\">{text}</th>"),
        _ => format!("<td>{text}</td>"),
    });
    format!("<tr>{}</tr>\n", cells.collect::<String>())
}

pub fn table(head: &[&str], rows: &str) -> String {
    let head = head
        .iter()
        .map(|name| format!("<th scope=\"col\">{name}</th>"));
    let head: String = head.collect();
    format!("<table>\n<thead><tr>{head}</tr></thead>\n<tbody>\n{rows}</tbody>\n</table>")
}

/// A whole page. `title` is text, and `body` and the links in `nav` are HTML.
pub fn page_with(title: &str, nav: &str, body: &str) -> String {
    let title = escape(title);
    let style = include_str!("style.css");
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<title>{title}</title>\n\
         <style>\n{style}</style>\n</head>\n<body>\n\
         <nav><a href=\"/\">All packs</a><a href=\"/preview\">Generators</a>\
         <a href=\"/saves\">Saves</a>{nav}</nav>\n\
         <main>\n<h1>{title}</h1>\n{body}\n</main>\n</body>\n</html>\n"
    )
}

/// `text` as HTML. A pack may come from anyone, so all text of one goes through here.
pub fn escape(text: impl Display) -> String {
    let mut escaped = String::new();
    for c in text.to_string().chars() {
        match c {
            '&' => escaped += "&amp;",
            '<' => escaped += "&lt;",
            '>' => escaped += "&gt;",
            '"' => escaped += "&quot;",
            '\'' => escaped += "&#39;",
            c => escaped.push(c),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::tests::with_pack;

    /// The file can go, or lose its permissions, after the setting was read.
    #[test]
    fn a_record_file_that_cannot_be_read_is_an_error_and_not_a_missing_page() {
        with_pack(|directory| {
            let path = directory.join("setting.toml");
            let file = directory.join("pack/records/world.toml");
            fs::write(&path, "id = 'one'\npacks = ['pack']\n").unwrap();
            let manifest = "id = 'pack'\nversion = '0.1.0'\n";
            fs::write(directory.join("pack/pack.toml"), manifest).unwrap();
            fs::write(&file, "[[item_kind]]\nid = 'lamp'\nname = 'Lamp'\n").unwrap();
            let setting = Setting::load(&path).unwrap();
            fs::remove_file(&file).unwrap();

            let query = b"pack=pack&type=item_kind&id=lamp";
            let query: Query = form_urlencoded::parse(query).collect();
            for (what, answer) in [
                (
                    "the save",
                    save(&path, &setting, &query, b"name=%22Rope%22"),
                ),
                ("the form", edit(&setting, &query)),
            ] {
                let answer = answer.unwrap_or_else(|| panic!("{what} gives a missing page"));
                assert_eq!(answer.status, 500, "{what}");
                let why = "cannot read `records/world.toml`: No such file";
                assert!(answer.html.contains(why), "{what}: {}", answer.html);
            }
            assert!(!file.exists());
        });
    }
}
