//! The pages, as HTML. Each one is made from the setting's files as they are now.

use std::{borrow::Cow, collections::BTreeMap, fmt::Display, path::Path};

use palimpsest_core::{record::RecordType, setting::Setting};

/// The part of a URL after the `?`.
type Query<'a> = BTreeMap<Cow<'a, str>, Cow<'a, str>>;

/// The status and the page for a GET of `url`.
pub fn answer(setting: &Path, url: &str) -> (u16, String) {
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    let query: Query = form_urlencoded::parse(query.as_bytes()).collect();
    let page = match path {
        "/" => packs,
        "/pack" => pack,
        "/record" => record,
        _ => |_: &Setting, _: &Query| None,
    };
    match Setting::load(setting) {
        Ok(setting) => page(&setting, &query).map_or_else(
            || (404, message("Not found", "The setting has no such page.")),
            |html| (200, html),
        ),
        Err(problems) => {
            let problems = problems.0.iter();
            let list: String = problems
                .map(|problem| format!("<li><pre>{}</pre></li>\n", escape(problem)))
                .collect();
            let title = "The setting does not load";
            (200, page_with(title, &format!("<ul>\n{list}</ul>")))
        }
    }
}

/// A page that only says something.
pub fn message(title: &str, text: &str) -> String {
    page_with(title, &format!("<p>{}</p>", escape(text)))
}

/// The setting's packs in load order.
fn packs(setting: &Setting, _: &Query) -> Option<String> {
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
        table(["Pack", "Version", "Needs"], &rows)
    );
    Some(page_with(&format!("Setting {}", setting.id()), &body))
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
    Some(page_with(&format!("Pack {id}"), &body))
}

/// One record as all packs together give it, and the pack that set each field.
fn record(setting: &Setting, query: &Query) -> Option<String> {
    let (type_name, id) = (query.get("type")?, query.get("id")?);
    let record_type = RecordType::ALL
        .into_iter()
        .find(|t| t.name() == *type_name)?;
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
    let body = table(["Field", "Value", "Set by", "Overrode"], &rows);
    Some(page_with(&format!("{type_name} {id}"), &body))
}

fn pack_link(id: &str) -> String {
    link("/pack", &[("id", id)], id)
}

fn record_link(record_type: RecordType, id: &str) -> String {
    link("/record", &[("type", record_type.name()), ("id", id)], id)
}

fn link(path: &str, query: &[(&str, &str)], text: &str) -> String {
    let query = form_urlencoded::Serializer::new(String::new())
        .extend_pairs(query)
        .finish();
    let url = format!("{path}?{query}");
    format!("<a href=\"{}\">{}</a>", escape(url), escape(text))
}

fn table<const N: usize>(head: [&str; N], rows: &str) -> String {
    let head = head.map(|name| format!("<th scope=\"col\">{name}</th>"));
    let head = head.concat();
    format!("<table>\n<thead><tr>{head}</tr></thead>\n<tbody>\n{rows}</tbody>\n</table>")
}

/// A whole page. `title` is text and `body` is HTML.
fn page_with(title: &str, body: &str) -> String {
    let title = escape(title);
    let style = include_str!("style.css");
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<title>{title}</title>\n\
         <style>\n{style}</style>\n</head>\n<body>\n\
         <nav><a href=\"/\">All packs</a></nav>\n\
         <main>\n<h1>{title}</h1>\n{body}\n</main>\n</body>\n</html>\n"
    )
}

/// `text` as HTML. A pack may come from anyone, so all text of one goes through here.
fn escape(text: impl Display) -> String {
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
