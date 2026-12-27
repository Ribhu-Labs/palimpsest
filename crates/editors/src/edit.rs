//! Changes a field of a record in the text of a pack's file, and writes that file.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    ops::Range,
    os::unix::fs::OpenOptionsExt,
    path::Path,
};

use palimpsest_core::record::RecordType;
use toml_edit::{Document, DocumentMut, InlineTable, Item, Table, Value};

/// The type and the ID of a record.
pub type Key<'a> = (RecordType, &'a str);

/// Which one of the records of its type it is in the file.
fn find(file: &Table, (record_type, id): Key) -> Option<usize> {
    let list = file.get(record_type.name())?;
    let mut records = (0..).map_while(|k| list.get(k));
    records.position(|record| record.get("id").and_then(Item::as_str) == Some(id))
}

/// The table that a field is in, if there is one, and the name of the field there.
fn table<'a, 'b>(record: &'a Item, path: &'b str) -> (Option<&'a Item>, &'b str) {
    match path.split_once('.') {
        Some((table, name)) => (record.get(table), name),
        None => (Some(record), path),
    }
}

/// The value of each field as `text`, that of a record file, has it: with the author's own
/// digits and comments. It is empty if the record does not have the field.
pub fn values<'a>(text: &'a str, key: Key, paths: &[&str]) -> Option<Vec<&'a str>> {
    let file = Document::parse(text).ok()?;
    let record = &file[key.0.name()][find(&file, key)?];
    let value = |path: &&str| {
        let (table, name) = table(record, path);
        let span = table?.get(name)?.span()?;
        text.get(span)
    };
    Some(paths.iter().map(|p| value(p).unwrap_or("")).collect())
}

/// Where the name of a field and its value are in the text that `record` was read from.
fn spans(record: &Item, path: &str) -> Option<(Range<usize>, Range<usize>)> {
    let (table, name) = table(record, path);
    let (name, value) = table?.as_table_like()?.get_key_value(name)?;
    Some((name.span()?, value.span()?))
}

/// `text`, that of a record file, with this value for a field of a record, or without the
/// field. `None` if anything else would change. What belongs to the field is in
/// `docs/adr/0014-editors-front-end-and-browser-test.md`, "Changing a field", D1.
pub fn with_field(text: &str, key: Key, path: &str, value: Option<Value>) -> Option<String> {
    let parsed = Document::parse(text).ok()?;
    let (list, number) = (key.0.name(), find(&parsed, key)?);
    let record = &parsed[list][number];
    let (found, name) = table(record, path);
    let old = spans(record, path);
    let typed = value.as_ref().map(Value::to_string);
    if typed.is_none() {
        let Some((name, old)) = &old else {
            return Some(text.to_owned());
        };
        if !record.is_inline_table() && !found?.is_inline_table() {
            // For `toml_edit` the comments above a field are a part of it. Only the lines
            // of the field go.
            return Some(without_lines(text, name.start..old.end));
        }
    }

    let mut file = parsed.clone().into_mut();
    let mut table = file[list][number].as_table_like_mut()?;
    if let Some((outer, _)) = path.split_once('.') {
        if !table.contains_key(outer) {
            let mut dotted = InlineTable::new();
            dotted.set_dotted(true);
            table.insert(outer, Item::Value(dotted.into()));
        }
        table = table.get_mut(outer)?.as_table_like_mut()?;
    }
    match (value, table.get_mut(name)) {
        (Some(mut new), Some(old)) => {
            *new.decor_mut() = old.as_value()?.decor().clone();
            *old = new.into();
        }
        (Some(new), None) => _ = table.insert(name, new.into()),
        (None, _) => _ = table.remove(name),
    }
    let new = written(&file, text);
    // It can take hundreds of MB, and so can the next one.
    drop(file);
    let kept = match (old, typed) {
        (Some((_, old)), Some(typed)) => new
            .strip_prefix(&text[..old.start])
            .and_then(|rest| rest.strip_suffix(&text[old.end..]))
            .is_some_and(|value| value.replace('\r', "") == typed),
        (Some(_), None) => differ_in(text, &new, key, path)?,
        (None, _) => differ_in(&new, text, key, path)?,
    };
    kept.then_some(new)
}

/// `text` without the lines that `span` is on.
fn without_lines(text: &str, span: Range<usize>) -> String {
    let start = text[..span.start].rfind('\n').map_or(0, |n| n + 1);
    let end = text[span.end..].find('\n');
    let end = end.map_or(text.len(), |n| span.end + n + 1);
    [&text[..start], &text[end..]].concat()
}

/// Whether a field is all that the text `with` has and the text `without` does not: its own
/// lines, or in braces on one line the field with spaces and a comma.
fn differ_in(with: &str, without: &str, key: Key, path: &str) -> Option<bool> {
    let file = Document::parse(with).ok()?;
    let record = &file[key.0.name()][find(&file, key)?];
    let (name, value) = spans(record, path)?;
    let mut rest = without_lines(with, name.start..value.end);
    end_like(with, &mut rest);
    if rest == without {
        return Some(true);
    }

    let tables = [table(record, path).0?, record];
    let mut braces = tables.iter().filter_map(|table| table.as_inline_table());
    let Some(braces) = braces.find(|table| !table.is_dotted()) else {
        return Some(false);
    };
    // The start of a dotted key is not in the span of its last part.
    let start = with[..name.start].rfind([' ', '\t', ',', '{'])? + 1;
    let space = [' ', '\t', ','];
    let before = with[..start].trim_end_matches(space);
    let after = with[value.end..].trim_start_matches(space);
    let between = without
        .strip_prefix(before)
        .and_then(|t| t.strip_suffix(after));
    let same = between.is_some_and(|text| text.trim_matches(space).is_empty());
    Some(same && !with[braces.span()?].contains('\n'))
}

/// The text of `file` in the form of `old`: `toml_edit` writes no byte order mark, ends
/// every line with a bare LF, and the last one too.
fn written(file: &DocumentMut, old: &str) -> String {
    let mut text = file.to_string();
    if old.contains("\r\n") {
        // Strings of several lines keep theirs.
        text = text.replace("\r\n", "\n").replace('\n', "\r\n");
    }
    end_like(old, &mut text);
    if old.starts_with('\u{feff}') {
        text.insert(0, '\u{feff}');
    }
    text
}

/// Takes the last line end from `text` if `old` has none.
fn end_like(old: &str, text: &mut String) {
    if !old.ends_with('\n') && text.ends_with('\n') {
        text.pop();
        text.truncate(text.trim_end_matches('\r').len());
    }
}

/// Makes the file at `path`, where nothing may be yet. Only its owner can open it then
/// (mode 0600, less the umask): `write` gives it the mode of the old file afterwards, which
/// can be wider, and nobody else may open it before that.
fn create_private(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true).mode(0o600).open(path)
}

/// Writes `new` in place of `old`, the text that `file` in the directory of a pack had when
/// it was read. The reasons are in `docs/adr/0014-editors-front-end-and-browser-test.md`,
/// "Changing a field". An error has the status of the answer, and why.
pub fn write(directory: &Path, file: &str, old: &str, new: &str) -> Result<(), (u16, String)> {
    let failed = |error: io::Error| (500, format!("cannot write `{file}`: {error}"));
    let path = directory.join(file);
    let parent = path.parent().unwrap_or(directory);
    let parent = parent.canonicalize().map_err(failed)?;
    if !parent.starts_with(directory.canonicalize().map_err(failed)?) {
        return Err(failed(io::Error::other("it is not in the pack")));
    }
    let path = parent.join(path.file_name().unwrap_or_default());
    let mut temporary = path.clone().into_os_string();
    temporary.push(".tmp");

    // Never one that is there: it can be a link that leads out of the pack.
    let mut made = create_private(temporary.as_ref()).map_err(|error| match error.kind() {
        io::ErrorKind::AlreadyExists => {
            let why = format!(
                "`{file}.tmp` is in the way: a save makes a file with this name first. Another \
                 save is at work, or something left it there. Take it away if nothing needs it."
            );
            (409, why)
        }
        _ => failed(error),
    })?;
    let mut replace = || {
        // Read again now, because no other save can be at work.
        if fs::read(&path).map_err(failed)? != old.as_bytes() {
            let why = format!("`{file}` has changed since it was read. Open the form again.");
            return Err((409, why));
        }
        let permissions = fs::metadata(&path).map_err(failed)?.permissions();
        made.set_permissions(permissions).map_err(failed)?;
        made.write_all(new.as_bytes()).map_err(failed)?;
        made.sync_all().map_err(failed)?;
        fs::rename(&temporary, &path).map_err(failed)
    };
    let replaced = replace();
    if replaced.is_err() {
        _ = fs::remove_file(&temporary);
    }
    replaced
}

#[cfg(test)]
pub mod tests {
    use std::{
        os::unix::fs::{PermissionsExt, symlink},
        path::PathBuf,
        process::Command,
    };

    use super::*;

    /// Is removed when the test ends, also when it fails.
    struct Directory(PathBuf);

    impl Drop for Directory {
        fn drop(&mut self) {
            _ = fs::remove_dir_all(&self.0);
        }
    }

    /// A pack with one record file, in a new directory that only this test has.
    pub fn with_pack(work: impl FnOnce(&Path)) {
        let made = Command::new("mktemp").arg("-d").output().unwrap().stdout;
        let made = PathBuf::from(String::from_utf8(made).unwrap().trim_end());
        assert!(made.is_dir(), "mktemp made no directory");
        let directory = Directory(made);
        fs::create_dir_all(directory.0.join("pack/records")).unwrap();
        fs::write(directory.0.join("pack/records/world.toml"), "old").unwrap();
        work(&directory.0);
    }

    fn entries(directory: &Path) -> Vec<String> {
        let entries = fs::read_dir(directory).unwrap();
        let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
        names.collect()
    }

    /// Two saves at the same time: the second one would undo the first.
    #[test]
    fn a_file_that_has_changed_since_it_was_read_is_not_written() {
        with_pack(|directory| {
            let pack = directory.join("pack");
            let file = "records/world.toml";
            let (status, why) = write(&pack, file, "older", "new").unwrap_err();
            assert_eq!(status, 409);
            assert!(why.contains("`records/world.toml`"), "{why}");
            assert_eq!(fs::read_to_string(pack.join(file)).unwrap(), "old");
            // The file that it made first is gone.
            assert_eq!(entries(&pack.join("records")), ["world.toml"]);
            write(&pack, file, "old", "new").unwrap();
            assert_eq!(fs::read_to_string(pack.join(file)).unwrap(), "new");
        });
    }

    /// A umask such as 022 would leave a file that everyone can read.
    #[test]
    fn the_temporary_file_is_made_private() {
        with_pack(|directory| {
            let made = create_private(&directory.join("made")).unwrap();
            let permissions = made.metadata().unwrap().permissions();
            assert_eq!(format!("{:o}", permissions.mode() & 0o7777), "600");
        });
    }

    /// The loader takes no such pack, so no request comes this far.
    #[test]
    fn a_link_that_leads_out_of_the_pack_is_not_followed() {
        with_pack(|directory| {
            let pack = directory.join("linked");
            fs::create_dir(&pack).unwrap();
            symlink("../pack/records", pack.join("records")).unwrap();
            let refused = write(&pack, "records/world.toml", "old", "new");
            assert_eq!(refused.unwrap_err().0, 500);
            let there = directory.join("pack/records");
            assert_eq!(fs::read_to_string(there.join("world.toml")).unwrap(), "old");
            assert_eq!(entries(&there), ["world.toml"]);
            // The pack itself can be a link.
            symlink("pack", directory.join("link")).unwrap();
            let file = "records/world.toml";
            write(&directory.join("link"), file, "old", "new").unwrap();
            assert_eq!(fs::read_to_string(there.join("world.toml")).unwrap(), "new");
        });
    }
}
