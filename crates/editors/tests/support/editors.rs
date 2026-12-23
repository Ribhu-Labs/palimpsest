//! The editors' server, as a user starts it.

use std::{
    ffi::OsStr,
    io::{BufRead, BufReader},
    path::Path,
    process::{Child, Command, Stdio},
};

pub const PROGRAM: &str = env!("CARGO_BIN_EXE_palimpsest-editors");

pub struct Editors {
    process: Child,
    /// The first line it prints, such as `http://127.0.0.1:41234/`.
    pub url: String,
}

impl Editors {
    pub fn start(setting: &Path) -> Self {
        Self::launch(&["--setting".as_ref(), setting.as_ref()]).expect("the editors start")
    }

    /// The exit code, if they end without printing a URL.
    pub fn launch(arguments: &[&OsStr]) -> Result<Self, Option<i32>> {
        Self::run(Command::new(PROGRAM).args(arguments))
    }

    pub fn run(command: &mut Command) -> Result<Self, Option<i32>> {
        let process = command
            .stdout(Stdio::piped())
            .spawn()
            .expect("the program runs");
        // Made first, so that a panic below stops the process.
        let mut editors = Self {
            process,
            url: String::new(),
        };
        let stdout = editors.process.stdout.as_mut().expect("it is piped");
        BufReader::new(stdout).read_line(&mut editors.url).unwrap();
        if editors.url.is_empty() {
            return Err(editors.process.wait().unwrap().code());
        }
        editors.url.truncate(editors.url.trim_end().len());
        Ok(editors)
    }
}

impl Drop for Editors {
    fn drop(&mut self) {
        _ = self.process.kill();
        _ = self.process.wait();
    }
}
