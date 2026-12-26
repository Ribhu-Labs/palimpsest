//! The provider of the narrator, and its answers.

use std::{fs, path::Path};

use godot::prelude::*;
use palimpsest_core::{command, narrator::FakeProvider};
use palimpsest_narrator_http::{Config, HttpProvider};

use crate::{Core, shared::said};

#[godot_api(secondary)]
impl Core {
    /// Takes an answer of the narrator, if there is one. The client calls it in each frame: it never
    /// waits. It answers as a command does.
    #[func]
    fn pump(&mut self) -> GString {
        self.game.pump();
        "ok".into()
    }

    /// Sets the provider of `narrator.toml`, if that file is beside the setting. Without it the
    /// provider stays as it is: none after `new_game` and `load`, and then the fallback answers. It
    /// answers as a command does, but it is none. No session script calls it (ADR 0016, M6).
    #[func]
    fn read_narrator(&mut self, setting: GString) -> GString {
        said(read_narrator(
            &mut self.game,
            Path::new(&setting.to_string()),
        ))
    }

    /// Sets the recorded fake of the core, for a session. `transcript` is a path of the operating
    /// system. It answers as a command does, but it is none.
    #[func]
    fn set_recorded_narrator(&mut self, transcript: GString) -> GString {
        let text = fs::read_to_string(transcript.to_string()).map_err(|error| error.to_string());
        let fake = text.and_then(|text| {
            FakeProvider::from_transcript(&text).map_err(|error| error.to_string())
        });
        said(fake.map(|fake| self.game.set_provider(Some(Box::new(fake)))))
    }
}

/// `Core::read_narrator` with no Godot type, so that a test can call it (ADR 0015, D7).
pub(crate) fn read_narrator(game: &mut command::Core, setting: &Path) -> Result<(), String> {
    let file = setting.with_file_name("narrator.toml");
    if !file.exists() {
        return Ok(());
    }
    let config = Config::load(&file)?;
    let provider = HttpProvider::new(config).map_err(|error| error.to_string())?;
    game.set_provider(Some(Box::new(provider)));
    Ok(())
}
