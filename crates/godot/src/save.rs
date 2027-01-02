//! The file of a save.

use std::{
    fs::{self, File},
    io::{self, Read},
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
                game: game.into(),
                differences: report.differences.len() as i64,
                outcomes: Default::default(),
            })
        }))
    }

    /// The game of the save that the last `save` to `path` kept, as `load` gives it.
    #[func]
    fn load_earlier(setting: GString, path: GString) -> Variant {
        let path = earlier(&path.to_string());
        Self::load(setting, GString::from(&path))
    }

    /// Whether there is a file for `load_earlier`.
    #[func]
    fn has_earlier_save(path: GString) -> bool {
        Path::new(&earlier(&path.to_string())).is_file()
    }

    /// How many differences between the save and the world the load that made this game found, and 0
    /// for a new game. What they are is not given: their names are texts of the save.
    #[func]
    fn differences(&self) -> i64 {
        self.differences
    }

    /// Writes a save of this game to a file, in place of what is there, and makes its directory if
    /// it is missing. What is there it keeps under a second name first, for `load_earlier`. It
    /// answers as a command does, but it is none and logs no fact. If it does not work, an older save
    /// there is as it was. A game whose player is dead it does not save: it gives the core's reason
    /// and touches no file or directory. `path` is a path of the operating system.
    #[func]
    fn save(&self, path: GString) -> GString {
        // Two saves of a dead game would take the place of the save and of the one before it.
        let bytes = if self.game.condition().dead {
            Err(command::CommandError::Dead.to_string())
        } else {
            self.game.save().map_err(|error| error.to_string())
        };
        said(bytes.and_then(|bytes| {
            write(&path.to_string(), &bytes)
                .map_err(|error| format!("the save was not written: {error}"))
        }))
    }
}

/// The second name, of the save before the one at `path`.
fn earlier(path: &str) -> String {
    format!("{path}.earlier")
}

/// Puts the new bytes in place only when they are written and the old ones are kept, so that `path`
/// has the old bytes or all of the new ones. The old ones are copied and not moved, so they stay at
/// `path` until the new ones take their place.
fn write(path: &str, mut bytes: &[u8]) -> io::Result<()> {
    if let Some(directory) = Path::new(path).parent() {
        fs::create_dir_all(directory)?;
    }
    let new = beside(path, &mut bytes)?;
    match regular(path).and_then(|()| File::open(path)) {
        Ok(mut old) => {
            let kept = earlier(path);
            fs::rename(beside(&kept, &mut old)?, kept)?;
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    fs::rename(new, path)
}

/// Writes all of `bytes` to a file beside `path` and syncs it. Gives its name.
fn beside(path: &str, bytes: &mut impl Read) -> io::Result<String> {
    let new = format!("{path}.new");
    match regular(&new) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let mut file = File::create(&new)?;
    io::copy(bytes, &mut file)?;
    file.sync_all()?;
    Ok(new)
}

/// Refuses what is neither a regular file nor a link to one, before it is opened: opening a FIFO
/// waits for its other end. With nothing at `path`, or at the end of its links, the error is
/// `NotFound`.
fn regular(path: &str) -> io::Result<()> {
    if fs::metadata(path)?.is_file() {
        Ok(())
    } else {
        Err(io::Error::other("is not a regular file"))
    }
}

/// No more than the core needs to see that it is too long: anyone can have written the file.
fn read(path: &str) -> io::Result<Vec<u8>> {
    regular(path)?;
    let mut bytes = Vec::new();
    let most = MOST_BYTES as u64 + 1;
    File::open(path)?.take(most).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Opening a FIFO waits for its other end, so a test here has a time limit. A test here names no
/// Godot type (ADR 0015, D7).
#[cfg(test)]
mod tests {
    use std::{
        env,
        os::unix::fs::symlink,
        path::PathBuf,
        process::{self, Command},
        sync::mpsc,
        thread,
        time::Duration,
    };

    use super::*;

    /// A directory of one test, removed at its end.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let name = format!("palimpsest-godot-save-{name}-{}", process::id());
            let directory = env::temp_dir().join(name);
            fs::create_dir(&directory).unwrap();
            Self(directory)
        }

        fn path(&self, name: &str) -> String {
            self.0.join(name).to_str().unwrap().to_owned()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            _ = fs::remove_dir_all(&self.0);
        }
    }

    fn fifo(path: &str) {
        assert!(Command::new("mkfifo").arg(path).status().unwrap().success());
    }

    /// What `of` gives within a time limit, with its error as text.
    fn answered<T: Send + 'static>(
        of: impl FnOnce() -> io::Result<T> + Send + 'static,
    ) -> Result<T, String> {
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || sender.send(of().map_err(|error| error.to_string())));
        let answer = receiver.recv_timeout(Duration::from_secs(10));
        answer.expect("no answer")
    }

    fn load(path: String) -> Result<Vec<u8>, String> {
        answered(move || read(&path))
    }

    fn save(path: String, bytes: &'static [u8]) -> Result<(), String> {
        answered(move || write(&path, bytes))
    }

    fn refused<T>() -> Result<T, String> {
        Err("is not a regular file".to_owned())
    }

    #[test]
    fn a_fifo_is_not_loaded_and_so_is_a_link_to_one() {
        let dir = Scratch::new("load");
        let (pipe, link) = (dir.path("fifo"), dir.path("link"));
        fifo(&pipe);
        symlink(&pipe, &link).unwrap();
        assert_eq!(load(pipe), refused());
        assert_eq!(load(link), refused());
    }

    #[test]
    fn a_link_to_a_save_is_loaded() {
        let dir = Scratch::new("linked");
        let (file, link) = (dir.path("save"), dir.path("link"));
        fs::write(&file, "bytes").unwrap();
        symlink(&file, &link).unwrap();
        assert_eq!(load(link), Ok(b"bytes".to_vec()));
    }

    #[test]
    fn a_save_is_written_where_there_is_none_and_over_one() {
        let dir = Scratch::new("new");
        let path = dir.path("saves/save");
        assert_eq!(save(path.clone(), b"first"), Ok(()));
        assert_eq!(save(path.clone(), b"second"), Ok(()));
        assert_eq!(load(path.clone()), Ok(b"second".to_vec()));
        assert_eq!(load(earlier(&path)), Ok(b"first".to_vec()));
    }

    #[test]
    fn a_save_over_a_fifo_or_a_link_to_one_is_refused() {
        let dir = Scratch::new("over");
        let (pipe, link, path) = (dir.path("fifo"), dir.path("link"), dir.path("save"));
        fifo(&pipe);
        symlink(&pipe, &link).unwrap();
        fifo(&path);
        for path in [path, link] {
            fs::write(earlier(&path), "kept").unwrap();
            assert_eq!(save(path.clone(), b"new"), refused());
            // Still the FIFO or the link to it.
            assert!(!fs::metadata(&path).unwrap().is_file());
            assert_eq!(fs::read(earlier(&path)).unwrap(), b"kept");
        }
    }

    /// The new save and the copy of the old one are each written to a file beside their own.
    #[test]
    fn a_fifo_where_a_file_on_the_way_goes_refuses_the_save() {
        let dir = Scratch::new("way");
        let pipe = dir.path("fifo");
        fifo(&pipe);
        for (name, way) in [("a", "a.new"), ("b", "b.earlier.new")] {
            for linked in [false, true] {
                let (path, way) = (dir.path(name), dir.path(way));
                fs::write(&path, "old").unwrap();
                fs::write(earlier(&path), "kept").unwrap();
                _ = fs::remove_file(&way);
                if linked {
                    symlink(&pipe, &way).unwrap();
                } else {
                    fifo(&way);
                }
                assert_eq!(save(path.clone(), b"new"), refused(), "{way} {linked}");
                assert_eq!(fs::read(&path).unwrap(), b"old");
                assert_eq!(fs::read(earlier(&path)).unwrap(), b"kept");
            }
        }
    }
}
