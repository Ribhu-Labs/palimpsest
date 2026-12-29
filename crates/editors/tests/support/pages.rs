//! The pages of the editors, as a test reads them.

use std::time::Duration;

use crate::editors::Editors;

/// The status and the text of a page.
pub fn get(editors: &Editors, path: &str) -> (u16, String) {
    let agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .proxy(None)
        .timeout_global(Some(Duration::from_secs(30)))
        .build();
    let url = format!("{}{}", editors.url, path.trim_start_matches('/'));
    let mut answer = ureq::Agent::from(agent).get(url).call().unwrap();
    let html = answer.body_mut().read_to_string().unwrap();
    (answer.status().as_u16(), html)
}

/// The title of the page that the server gives, also with status 200, when it cannot load
/// the setting.
pub const NOT_LOADED: &str = "The setting does not load";

/// A page that shows something of the setting.
#[track_caller]
pub fn page(editors: &Editors, path: &str) -> String {
    let (status, html) = get(editors, path);
    assert_eq!(status, 200, "{path}: {html}");
    assert_ne!(text(&html)[0], NOT_LOADED, "{path}: {html}");
    html
}

/// Each piece of text in the main part of a page.
pub fn text(html: &str) -> Vec<&str> {
    let (_, main) = html.split_once("<main>").unwrap();
    let pieces = main.split('<').filter_map(|part| part.split_once('>'));
    let pieces = pieces.map(|(_, text)| text.trim());
    pieces.filter(|text| !text.is_empty()).collect()
}

/// The part of a page below this heading, up to the next one.
#[track_caller]
pub fn section<'a>(html: &'a str, heading: &str) -> &'a str {
    let (_, rest) = html
        .split_once(&format!("<h2>{heading}</h2>"))
        .unwrap_or_else(|| panic!("no {heading}: {html}"));
    rest.split("<h2>").next().unwrap()
}

pub fn plain(html: &str) -> String {
    let html = html.replace("&quot;", "\"").replace("&lt;", "<");
    html.replace("&gt;", ">")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

/// The table of a page: its cells, row by row, without the head.
pub fn cells(html: &str) -> Vec<Vec<String>> {
    let body = html.split_once("<tbody>").map_or("", |(_, rest)| rest);
    let body = body.split("</tbody>").next().unwrap();
    let rows = body.split("<tr>").skip(1);
    let cell = |cell: &str| cell.split_once('>').unwrap().1.trim().to_owned();
    rows.map(|row| {
        let cells = row.split("</t").map(|part| part.rsplit_once("<t"));
        cells.flatten().map(|(_, text)| cell(text)).collect()
    })
    .collect()
}

/// The rows below a heading, as text.
#[track_caller]
pub fn rows_below(html: &str, heading: &str) -> Vec<Vec<String>> {
    let mut rows = cells(section(html, heading));
    rows.iter_mut()
        .flatten()
        .for_each(|cell| *cell = plain(cell));
    rows
}
