//! Content packs: a directory with a manifest, `pack.toml`, and record files,
//! `records/*.toml` (`docs/adr/0004-content-pack-format.md`).

use std::{
    collections::BTreeMap,
    fmt, fs,
    io::{self, Read},
    panic::resume_unwind,
    path::Path,
    str::FromStr,
    thread,
};

use serde::{Deserialize, Serialize};
use toml::{Table, Value};

use crate::{
    determinism::ContentHasher,
    narrator,
    record::{Kind, RecordType},
};

/// `major.minor.patch`
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

impl FromStr for Version {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let mut parts = text.split('.').map(|part| part.parse().ok());
        let mut part = || parts.next().flatten();
        let version = (|| {
            Some(Self {
                major: part()?,
                minor: part()?,
                patch: part()?,
            })
        })();
        // Written back, `01.0.0`, `+1.0.0` and `1.0.0.0` differ from the text.
        version
            .filter(|version| version.to_string() == text)
            .ok_or_else(|| format!("{text:?} is not a version: major.minor.patch"))
    }
}

impl TryFrom<String> for Version {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        text.parse()
    }
}

impl From<Version> for String {
    fn from(version: Version) -> Self {
        version.to_string()
    }
}

/// The content of `pack.toml`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub id: String,
    pub version: Version,
    #[serde(default)]
    pub dependencies: Vec<Dependency>,
}

/// A pack that must load before this one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dependency {
    pub id: String,
    /// The lowest version that will do.
    pub version: Version,
}

/// The key of a record: its type and its ID.
pub type RecordKey = (RecordType, String);

/// A content pack, before it is merged with others. A mod is one too.
#[derive(Clone, Debug, PartialEq)]
pub struct Pack {
    pub manifest: Manifest,
    pub records: BTreeMap<RecordKey, PackRecord>,
}

/// What one pack says of a record: the fields it sets.
#[derive(Clone, Debug, PartialEq)]
pub struct PackRecord {
    /// The file it is in, relative to the pack.
    pub file: String,
    /// By path: a field in a table is `<table>.<field>`.
    pub fields: BTreeMap<String, Value>,
}

/// One mistake in a setting or a pack, and where it is. The fields hold text as the
/// author wrote it, whole; [`fmt::Display`] bounds it, and escapes what rule 4 of D3 in ADR 0011
/// refuses.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Problem {
    /// The pack's ID, or its directory if the ID could not be read.
    pub pack: Option<String>,
    /// Relative to the pack, or the setting's file.
    pub file: Option<String>,
    /// The record's type and ID.
    pub record: Option<String>,
    pub field: Option<String>,
    pub message: String,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for (what, name) in [
            ("pack", &self.pack),
            ("file", &self.file),
            ("record", &self.record),
            ("field", &self.field),
        ] {
            if let Some(name) = name {
                write!(f, "{what} `{}`: ", shown(name))?;
            }
        }
        // `toml` shows a mistake over several lines. All but the first are indented,
        // so that no text of a pack looks like the start of another problem.
        let mut lines = self.message.split('\n').map(shown);
        let mut first: Vec<_> = lines.by_ref().take(MOST_LINES).collect();
        if lines.next().is_some() {
            first.push(CUT.to_owned());
        }
        f.write_str(&first.join("\n    "))
    }
}

/// The most bytes that an error shows of a name, or of a line of its message.
const MOST_SHOWN: usize = 1024;

/// The most lines that a problem shows of its message. `toml` needs 5 for a mistake.
const MOST_LINES: usize = 8;

/// Stands for the text that is left out.
const CUT: &str = "... [cut]";

/// What an error shows of `text`, which a pack or a save from anyone may hold: at most
/// [`MOST_SHOWN`] bytes, with each character of [`narrator::is_refused`] escaped: it could be obeyed
/// by a terminal, or turn, break or hide the line.
pub(crate) fn shown(text: &str) -> String {
    let mut shown = String::new();
    // As far as there is room for the mark.
    let mut end = 0;
    for c in text.chars() {
        if narrator::is_refused(c) {
            shown.extend(c.escape_default());
        } else {
            shown.push(c);
        }
        if shown.len() > MOST_SHOWN {
            shown.truncate(end);
            shown.push_str(CUT);
            break;
        }
        if shown.len() <= MOST_SHOWN - CUT.len() {
            end = shown.len();
        }
    }
    shown
}

impl Problem {
    /// The problem `message` in this place, and in `field` of it if there is one.
    pub(crate) fn with(&self, field: Option<&str>, message: impl Into<String>) -> Self {
        Self {
            field: field.map(str::to_owned),
            message: message.into(),
            ..self.clone()
        }
    }
}

/// Why a setting does not load: the mistakes found, at most [`Problems::MOST`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Problems(pub Vec<Problem>);

impl fmt::Display for Problems {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.0
            .iter()
            .try_for_each(|problem| writeln!(f, "{problem}"))
    }
}

impl std::error::Error for Problems {}

impl Problems {
    /// Each problem repeats the names of its place, and a pack can make those long.
    pub const MOST: usize = 100;

    /// Adds a problem, or drops it if there are enough.
    pub(crate) fn push(&mut self, problem: Problem) {
        if self.0.len() < Self::MOST {
            self.0.push(problem);
        }
    }

    /// `value`, if there are no problems.
    pub(crate) fn or<T>(self, value: T) -> Result<T, Self> {
        if self.0.is_empty() {
            Ok(value)
        } else {
            Err(self)
        }
    }
}

const MANIFEST: &str = "pack.toml";

/// Runs `work`, which reads TOML from a pack or a setting, with a stack that is large
/// enough. `toml` limits how deep values are nested and how many parts a key has, but
/// not both together, so a few KB of text give thousands of tables in each other. A
/// stack that overflows ends the process.
pub(crate) fn with_large_stack<T: Send>(work: impl FnOnce() -> T + Send) -> io::Result<T> {
    // The deepest text that `toml` reads passed with 32 MiB in a debug build and with 8
    // in a release build, and not with 24 and 6. This is address space: only what the
    // thread uses takes memory.
    let builder = thread::Builder::new().stack_size(128 << 20);
    thread::scope(|scope| {
        let thread = builder.spawn_scoped(scope, work)?;
        Ok(thread.join().unwrap_or_else(|panic| resume_unwind(panic)))
    })
}

/// The most text that a pack or a setting's file has, in bytes. Parsed, a byte can take
/// more than 500 bytes of memory.
pub(crate) const MOST_TEXT: u64 = 1 << 20;

/// The text of `file`, which takes its length from what is `left`.
pub(crate) fn read_text(file: impl Read, left: &mut u64) -> io::Result<String> {
    let mut text = Vec::new();
    file.take(*left + 1).read_to_end(&mut text)?;
    let after = left.checked_sub(text.len() as u64);
    *left = after.ok_or_else(|| {
        let most = MOST_TEXT >> 20;
        io::Error::other(format!(
            "a pack or a setting has more than {most} MiB of text"
        ))
    })?;
    String::from_utf8(text).map_err(io::Error::other)
}

/// A text that the loader takes in place of what is in a record file.
pub(crate) struct NewText<'a> {
    /// The pack's ID.
    pub pack: &'a str,
    /// As [`PackRecord::file`] has it.
    pub file: &'a str,
    pub text: &'a str,
    /// Whether a pack that was read has the file.
    pub found: bool,
}

impl Pack {
    /// Reads the text of each file, by its path in the pack: `pack.toml` and
    /// `records/<name>.toml`. A problem in it names the pack `name` until its ID is
    /// known.
    pub fn parse(name: &str, files: &BTreeMap<String, String>) -> Result<Self, Problems> {
        with_large_stack(|| Self::parse_here(name, files)).unwrap_or_else(|error| {
            let problem = Problem {
                pack: Some(name.to_owned()),
                message: format!("cannot start a thread to read it: {error}"),
                ..Problem::default()
            };
            Err(Problems(vec![problem]))
        })
    }

    fn parse_here(name: &str, files: &BTreeMap<String, String>) -> Result<Self, Problems> {
        let place = |pack: &str, file: &str| Problem {
            pack: Some(pack.to_owned()),
            file: Some(file.to_owned()),
            ..Problem::default()
        };
        let mut problems = Problems::default();
        let at = place(name, MANIFEST);
        let manifest = match files.get(MANIFEST).map(|text| toml::from_str(text)) {
            None => Err(at.with(None, "is missing")),
            Some(Err(error)) => Err(at.with(None, error.to_string().trim_end())),
            Some(Ok(manifest)) => {
                let manifest: Manifest = manifest;
                match Kind::PlainName.check(&manifest.id.clone().into()) {
                    Err(message) => Err(at.with(Some("id"), message)),
                    Ok(()) => Ok(manifest),
                }
            }
        };
        let manifest = manifest.map_err(|problem| problems.push(problem)).ok();
        let pack = manifest.as_ref().map_or(name, |manifest| &manifest.id);

        let mut records = BTreeMap::new();
        for (file, text) in files.iter().filter(|(file, _)| *file != MANIFEST) {
            let at = place(pack, file);
            match text.parse::<Table>() {
                Err(error) => problems.push(at.with(None, error.to_string().trim_end())),
                Ok(table) => read_records(table, &at, &mut records, &mut problems),
            }
        }
        match manifest {
            Some(manifest) => problems.or(Self { manifest, records }),
            None => Err(problems),
        }
    }

    /// Reads the pack in the directory `dir`, which the setting calls `name`, and gives it
    /// with its content hash. If it is the pack of `new`, that text is in its file.
    pub(crate) fn read(
        dir: &Path,
        name: &str,
        mut new: Option<&mut NewText>,
    ) -> Result<(Self, String), Problems> {
        let mut problems = Problems::default();
        let mut problem = |file: &str, error: io::Error| {
            problems.push(Problem {
                pack: Some(name.to_owned()),
                file: Some(file.to_owned()),
                message: error.to_string(),
                ..Problem::default()
            });
        };
        // By name: a directory has no order of its own.
        let mut paths = BTreeMap::from([(MANIFEST.to_owned(), dir.join(MANIFEST))]);
        let records = dir.join("records");
        let entries = check_type(&records, fs::FileType::is_dir)
            .and_then(|()| fs::read_dir(records)?.collect::<Result<Vec<_>, _>>());
        match entries {
            Ok(entries) => {
                for entry in entries {
                    let name = entry.file_name();
                    let file = format!("records/{}", name.to_string_lossy());
                    if !file.ends_with(".toml") {
                        continue;
                    }
                    // Two such names can look the same, and one would hide the other.
                    if name.to_str().is_none() {
                        problem(&file, io::Error::other("the file's name is not UTF-8"));
                        continue;
                    }
                    paths.insert(file, entry.path());
                }
            }
            // A pack can have no records.
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => problem("records", error),
        }
        let mut files = BTreeMap::new();
        let mut left = MOST_TEXT;
        // Whether this is the pack of `new`. The manifest says it, and is read first.
        let mut is_changed = false;
        for (file, path) in paths {
            let new_text = match &mut new {
                Some(new) if is_changed && new.file == file => {
                    new.found = true;
                    Some(new.text)
                }
                _ => None,
            };
            let text = check_type(&path, fs::FileType::is_file).and_then(|()| {
                let on_disk = fs::File::open(&path)?;
                let text = match new_text {
                    Some(text) => read_text(text.as_bytes(), &mut left)?,
                    None => read_text(on_disk, &mut left)?,
                };
                if file == MANIFEST
                    && let Some(new) = &new
                {
                    let manifest = with_large_stack(|| toml::from_str::<Manifest>(&text).ok())?;
                    is_changed = manifest.is_some_and(|manifest| manifest.id == new.pack);
                }
                Ok(text)
            });
            match text {
                Ok(text) => _ = files.insert(file, text),
                Err(error) => problem(&file, error),
            }
        }
        problems.or(())?;
        Ok((Self::parse(name, &files)?, content_hash(&files)))
    }

    /// The text of each file of this pack, as [`Pack::parse`] reads it. Comments and
    /// the order of the records in the files it came from are not kept.
    pub fn write(&self) -> BTreeMap<String, String> {
        let manifest = toml::to_string(&self.manifest).expect("a manifest is text only");
        let mut tables: BTreeMap<&str, Table> = BTreeMap::new();
        for ((record_type, id), record) in &self.records {
            let mut table = Table::from_iter([("id".to_owned(), id.clone().into())]);
            for (path, value) in &record.fields {
                let (table, name) = match path.split_once('.') {
                    None => (&mut table, path.as_str()),
                    Some((inner, name)) => {
                        let inner = table.entry(inner).or_insert_with(|| Table::new().into());
                        (inner.as_table_mut().expect("no field is a table"), name)
                    }
                };
                table.insert(name.to_owned(), value.clone());
            }
            let file = tables.entry(&record.file).or_default();
            let list = file
                .entry(record_type.name())
                .or_insert_with(|| Value::Array(Vec::new()));
            let list = list.as_array_mut().expect("made as an array");
            list.push(table.into());
        }
        let mut files = BTreeMap::from([(MANIFEST.to_owned(), manifest)]);
        files.extend(
            tables
                .iter()
                .map(|(file, table)| ((*file).to_owned(), table.to_string())),
        );
        files
    }
}

/// The hash of the files that the loader reads of a pack, with their names, in the order
/// of these.
fn content_hash(files: &BTreeMap<String, String>) -> String {
    let mut hasher = ContentHasher::default();
    hasher.len(files.len());
    for (file, text) in files {
        hasher.str(file);
        hasher.str(text);
    }
    hasher.finish()
}

/// Refuses what is not `wanted` at `path`, before it is opened. A FIFO or a device
/// may never end, and a link may lead out of the pack.
fn check_type(path: &Path, wanted: fn(&fs::FileType) -> bool) -> io::Result<()> {
    if wanted(&fs::symlink_metadata(path)?.file_type()) {
        Ok(())
    } else {
        let message = "a pack has only regular files and directories; links are not followed";
        Err(io::Error::other(message))
    }
}

/// Adds the records of one file, which is at `at`, to those of its pack.
fn read_records(
    file: Table,
    at: &Problem,
    records: &mut BTreeMap<RecordKey, PackRecord>,
    problems: &mut Problems,
) {
    for (type_name, list) in file {
        let at = |record: String| Problem {
            record: Some(record),
            ..at.clone()
        };
        let Some(record_type) = RecordType::ALL.into_iter().find(|t| t.name() == type_name) else {
            problems.push(at(type_name).with(None, "there is no such record type"));
            continue;
        };
        let tables = match list {
            Value::Array(list) => list
                .into_iter()
                .map(|record| match record {
                    Value::Table(table) => Some(table),
                    _ => None,
                })
                .collect::<Option<Vec<_>>>(),
            _ => None,
        };
        let Some(tables) = tables else {
            let message = format!("must be a list of tables, each under [[{type_name}]]");
            problems.push(at(type_name).with(None, message));
            continue;
        };
        for (number, mut table) in (1..).zip(tables) {
            let id = match table.remove("id") {
                Some(Value::String(id)) => id,
                other => {
                    let message = other.map_or("is missing".to_owned(), |id| {
                        format!("must be a string, not {id}")
                    });
                    let at = at(format!("{type_name} number {number}"));
                    problems.push(at.with(Some("id"), message));
                    continue;
                }
            };
            let at = at(record_name(record_type, &id));
            if let Err(message) = record_type.id_kind().check(&id.clone().into()) {
                problems.push(at.with(Some("id"), message));
                continue;
            }
            let types = record_type.fields(&id);
            let in_table = |path: &str| {
                let mut paths = types.iter().map(|field| field.path);
                paths.any(|field| {
                    field
                        .split_once('.')
                        .is_some_and(|(table, _)| table == path)
                })
            };
            let mut fields = BTreeMap::new();
            let mut set = |path: String, value: Value| {
                let checked = match types.iter().find(|field| field.path == path) {
                    Some(field) => field.kind.check(&value),
                    None if in_table(&path) => Err(format!("must be a table, not {value}")),
                    None => Err(format!("a {type_name} has no such field")),
                };
                match checked {
                    Ok(()) => _ = fields.insert(path, value),
                    Err(message) => problems.push(at.with(Some(&path), message)),
                }
            };
            for (key, value) in table {
                match value {
                    // An empty table sets nothing.
                    Value::Table(inner) if in_table(&key) => {
                        for (name, value) in inner {
                            set(format!("{key}.{}", quoted(name)), value);
                        }
                    }
                    value => set(quoted(key), value),
                }
            }
            let key = (record_type, id);
            if let Some(PackRecord { file, .. }) = records.get(&key) {
                let message = format!("the pack has this record already, in {file}");
                problems.push(at.with(Some("id"), message));
                continue;
            }
            let file = at.file.clone().unwrap_or_default();
            records.insert(key, PackRecord { file, fields });
        }
    }
}

/// How a problem names a record.
pub(crate) fn record_name(record_type: RecordType, id: &str) -> String {
    format!("{} {id:?}", record_type.name())
}

/// A key with a dot in it in quotes, so that it is not taken for a path.
fn quoted(key: String) -> String {
    if key.contains('.') {
        format!("{key:?}")
    } else {
        key
    }
}
