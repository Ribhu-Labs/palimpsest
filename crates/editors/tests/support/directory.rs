//! A place for the packs that a test writes. The repository's own are never written.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{self, Command},
};

/// A directory of this run's own, because runs of a test can overlap. It starts empty, and
/// is removed when the test ends, also when it fails.
pub struct Directory(pub PathBuf);

impl Directory {
    /// `test` is the name of the test, which no other one uses.
    pub fn new(test: &str) -> Self {
        let name = format!("{test}-{}", process::id());
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        // Left by a killed run that had the same number.
        _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    /// With a copy of the demo packs, and its setting.
    pub fn with_demo(test: &str) -> (Self, PathBuf) {
        let copy = Self::new(test);
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut cp = Command::new("cp");
        cp.arg("-r").args(["packs", "settings"]).arg(&copy.0);
        assert!(cp.current_dir(root).status().unwrap().success());
        let setting = copy.0.join("settings/demo/setting.toml");
        (copy, setting)
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        _ = fs::remove_dir_all(&self.0);
    }
}
