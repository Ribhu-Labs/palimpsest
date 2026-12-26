//! The file of a save.

use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
};

use godot::prelude::*;
use palimpsest_core::{command, save::MOST_BYTES, setting::Setting};

use crate::{
    Core,
    shared::{answer, said},
};

#[godot_api(secondary)]
impl Core {
    /// The game of a save, or, if it does not load, a `String` that says why. It worked only if
    /// the result `is Core`: after a panic that gdext caught it is `null` (ADR 0015, D8).
    /// `setting` and `path` are paths of the operating system. Of what the core reports
    /// of a changed world only `differences` is kept.
    #[func]
    fn load(setting: GString, path: GString) -> Variant {
        let game = Setting::load(Path::new(&setting.to_string()))
            .map_err(|problems| problems.to_string())
            .and_then(|setting| {
                let bytes = read(&path.to_string())
                    .map_err(|error| format!("the save was not read: {error}"))?;
                command::Core::load(setting, &bytes).map_err(|error| error.to_string())
            });
        answer(game.map(|(game, report)| {
            Gd::from_object(Self {
                game,
                differences: report.differences.len() as i64,
            })
        }))
    }

    /// How many differences between the save and the world the load that made this game found, and 0
    /// for a new game. What they are is not given: their names are texts of the save.
    #[func]
    fn differences(&self) -> i64 {
        self.differences
    }

    /// Writes a save of this game to a file, in place of what is there, and makes its directory if
    /// it is missing. It answers as a command does, but it is none and logs no fact. If it does not
    /// work, an older save there is as it was. `path` is a path of the operating system.
    #[func]
    fn save(&self, path: GString) -> GString {
        let bytes = self.game.save().map_err(|error| error.to_string());
        said(bytes.and_then(|bytes| {
            write(&path.to_string(), &bytes)
                .map_err(|error| format!("the save was not written: {error}"))
        }))
    }
}

/// Writes a file beside it first, so that `path` has the old bytes or all of the new ones.
fn write(path: &str, bytes: &[u8]) -> io::Result<()> {
    if let Some(directory) = Path::new(path).parent() {
        fs::create_dir_all(directory)?;
    }
    let new = format!("{path}.new");
    let mut file = File::create(&new)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(new, path)
}

/// No more than the core needs to see that it is too long: anyone can have written the file.
fn read(path: &str) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let most = MOST_BYTES as u64 + 1;
    File::open(path)?.take(most).read_to_end(&mut bytes)?;
    Ok(bytes)
}
