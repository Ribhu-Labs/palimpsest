//! The narrator interface: what the core asks, and what may become of an answer
//! (`docs/adr/0011-narrator-interface.md`; AGENTS.md, rule 9).

use crate::path_id::MOST_SEGMENT;

/// The ID of the one `narrator_prompt` record that a setting can have.
pub(crate) const PROMPT: &str = "market-news";

/// The most characters in the text of a shift.
pub const MOST_TEXT: usize = 280;

/// The largest shift of the fallback, up or down.
const MOST_FALLBACK: i32 = 10;

/// Whether a shift can have this text.
fn is_text(text: &str) -> bool {
    (1..=MOST_TEXT).contains(&text.chars().count()) && !text.chars().any(char::is_control)
}

/// Whether the text of a fallback made from `template` is always one that a shift can have.
pub(crate) fn is_template(template: &str) -> bool {
    // A good is a plain name.
    is_text(template) && is_text(&fill(template, &"x".repeat(MOST_SEGMENT), MOST_FALLBACK))
}

/// Fills in a template of the fallback.
fn fill(template: &str, good: &str, percent: i32) -> String {
    let percent = percent.unsigned_abs().to_string();
    template
        .replace("{good}", good)
        .replace("{percent}", &percent)
}
