//! The settings file, `headroom.toml`.

use std::{
	fs::{self, File},
	io::{self, ErrorKind, Write},
	path::Path,
};

use homeport::{Homeport, InstallKind};
use key_chord::KeyChord;
use serde::{Deserialize, Serialize};
use toml::{de, from_str, to_string};

const FILE_NAME: &str = "headroom.toml";
/// A copy of the last settings that couldn't be read.
const BACKUP_NAME: &str = "headroom.toml.bak";
const UNFINISHED_NAME: &str = "headroom.toml.tmp";

/// Written as `"none"` when the user has cleared it, so that clearing it survives a restart
/// instead of falling back to the default.
const NO_HOTKEY: &str = "none";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
	read_status_hotkey: String,
	/// Whether to look for a newer release each time Headroom starts.
	check_for_updates: bool,
	/// Whether to be offered each build of main, rather than only tagged releases.
	development_builds: bool,
}

impl Default for Config {
	fn default() -> Self {
		Self {
			read_status_hotkey: default_hotkey().to_shortcut_string(),
			check_for_updates: true,
			development_builds: false,
		}
	}
}

impl Config {
	/// Reads the settings, or the defaults when there are none yet. When there are some that can't be
	/// read, it's the defaults and what to tell the user, since they'd otherwise find their settings
	/// ignored without a word.
	pub fn load() -> (Self, Option<String>) {
		Self::load_from(&home().config_dir())
	}

	fn load_from(dir: &Path) -> (Self, Option<String>) {
		let path = dir.join(FILE_NAME);
		let problem = match fs::read_to_string(&path) {
			Ok(text) => match from_str(&text) {
				Ok(config) => return (config, None),
				Err(error) => describe(&error, &text),
			},
			Err(error) if error.kind() == ErrorKind::NotFound => return (Self::default(), None),
			Err(error) => error.to_string(),
		};
		// The next save replaces the file, and what the user wrote in it with it.
		let backup = dir.join(BACKUP_NAME);
		let kept = fs::copy(&path, &backup)
			.map_or_else(|_| String::new(), |_| format!(" A copy of them is in {}.", backup.display()));
		let message = format!(
			"Headroom couldn't read its settings in {}, so it's using the defaults.{kept}\n\n{problem}",
			path.display()
		);
		(Self::default(), Some(message))
	}

	pub fn save(&self) -> io::Result<()> {
		self.save_to(&home().create_config_dir()?)
	}

	/// Written beside the old file and then swapped in, so being cut off can't leave half a file.
	fn save_to(&self, dir: &Path) -> io::Result<()> {
		let text = to_string(self).map_err(io::Error::other)?;
		let unfinished = dir.join(UNFINISHED_NAME);
		let written = File::create(&unfinished).and_then(|mut file| {
			file.write_all(text.as_bytes())?;
			file.sync_all()
		});
		written.and_then(|()| fs::rename(&unfinished, dir.join(FILE_NAME))).inspect_err(|_| {
			let _ = fs::remove_file(&unfinished);
		})
	}

	pub fn hotkey(&self) -> Option<KeyChord> {
		KeyChord::parse(&self.read_status_hotkey)
	}

	pub const fn check_for_updates(&self) -> bool {
		self.check_for_updates
	}

	pub const fn set_check_for_updates(&mut self, check: bool) {
		self.check_for_updates = check;
	}

	pub const fn development_builds(&self) -> bool {
		self.development_builds
	}

	pub const fn set_development_builds(&mut self, development: bool) {
		self.development_builds = development;
	}

	pub fn set_hotkey(&mut self, chord: Option<&KeyChord>) {
		self.read_status_hotkey = chord.map_or_else(|| NO_HOTKEY.into(), KeyChord::to_shortcut_string);
	}
}

/// Alt+Shift+B reads the battery status from anywhere.
pub fn default_hotkey() -> KeyChord {
	KeyChord::new(false, true, true, "B")
}

/// Whether this copy was installed or keeps its settings beside it, which decides how an update
/// replaces it.
pub fn install_kind() -> InstallKind {
	home().kind()
}

fn home() -> Homeport {
	Homeport::new("Headroom").with_config_override("HEADROOM_CONFIG_DIR")
}

/// What's wrong and on which line, without the drawing of it that `Display` adds, which reads badly
/// in speech.
fn describe(error: &de::Error, text: &str) -> String {
	let line = error.span().and_then(|span| text.get(..span.start)).map(|before| before.matches('\n').count() + 1);
	line.map_or_else(|| error.message().to_owned(), |line| format!("Line {line}: {}", error.message()))
}

#[cfg(test)]
mod tests {
	use std::{
		env, fs,
		path::{Path, PathBuf},
		process,
	};

	use toml::{from_str, to_string};

	use super::{BACKUP_NAME, Config, FILE_NAME, default_hotkey};

	/// A folder of its own for one test, removed after it.
	struct Folder(PathBuf);

	impl Folder {
		fn new(name: &str) -> Self {
			let path = env::temp_dir().join(format!("headroom-{name}-{}", process::id()));
			let _ = fs::remove_dir_all(&path);
			fs::create_dir_all(&path).unwrap();
			Self(path)
		}

		fn names(&self) -> Vec<String> {
			let mut names: Vec<_> =
				fs::read_dir(&self.0).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
			names.sort();
			names
		}
	}

	impl Drop for Folder {
		fn drop(&mut self) {
			let _ = fs::remove_dir_all(&self.0);
		}
	}

	fn without_updates() -> Config {
		let mut config = Config::default();
		config.set_check_for_updates(false);
		config
	}

	#[test]
	fn defaults_to_alt_shift_b() {
		assert_eq!(Config::default().hotkey(), Some(default_hotkey()));
		assert_eq!(default_hotkey().to_shortcut_string(), "Alt+Shift+B");
	}

	#[test]
	fn a_cleared_hotkey_stays_cleared_after_a_round_trip() {
		let mut config = Config::default();
		config.set_hotkey(None);
		let reloaded: Config = from_str(&to_string(&config).unwrap()).unwrap();
		assert_eq!(reloaded.hotkey(), None);
	}

	#[test]
	fn a_missing_or_empty_file_gives_the_defaults() {
		assert_eq!(from_str::<Config>("").unwrap(), Config::default());
	}

	#[test]
	fn development_builds_are_only_for_those_who_ask() {
		let mut config: Config = from_str("read_status_hotkey = \"none\"\ncheck_for_updates = true\n").unwrap();
		assert!(!config.development_builds(), "settings from before there were any");
		config.set_development_builds(true);
		assert!(from_str::<Config>(&to_string(&config).unwrap()).unwrap().development_builds());
	}

	#[test]
	fn no_settings_yet_is_not_a_problem() {
		let folder = Folder::new("none");
		assert_eq!(Config::load_from(&folder.0), (Config::default(), None));
		assert_eq!(Config::load_from(Path::new("Z:/nowhere/at/all")), (Config::default(), None));
		assert_eq!(folder.names().len(), 0);
	}

	#[test]
	fn settings_are_saved_over_the_old_ones_with_nothing_left_behind() {
		let folder = Folder::new("save");
		Config::default().save_to(&folder.0).unwrap();
		without_updates().save_to(&folder.0).unwrap();
		assert_eq!(Config::load_from(&folder.0), (without_updates(), None));
		assert_eq!(folder.names(), [FILE_NAME]);
	}

	#[test]
	fn a_failed_save_leaves_the_old_settings() {
		let folder = Folder::new("failed-save");
		// A folder in the way is something a file can't replace.
		fs::create_dir(folder.0.join(FILE_NAME)).unwrap();
		assert!(without_updates().save_to(&folder.0).is_err());
		assert_eq!(folder.names(), [FILE_NAME]);
	}

	#[test]
	fn unreadable_settings_are_reported_and_survive_the_next_save() {
		let folder = Folder::new("unreadable");
		let written = "read_status_hotkey = \"Ctrl+Alt+H\"\ncheck_for_updates = flase\n";
		fs::write(folder.0.join(FILE_NAME), written).unwrap();
		let (config, problem) = Config::load_from(&folder.0);
		assert_eq!(config, Config::default());
		let problem = problem.unwrap();
		assert!(problem.contains("Line 2: ") && problem.contains(BACKUP_NAME), "{problem}");

		config.save_to(&folder.0).unwrap();
		assert_eq!(fs::read_to_string(folder.0.join(BACKUP_NAME)).unwrap(), written);
		assert_eq!(Config::load_from(&folder.0), (Config::default(), None));
	}

	#[test]
	fn settings_that_are_not_text_are_reported() {
		let folder = Folder::new("not-text");
		fs::write(folder.0.join(FILE_NAME), [0xff, 0xfe, 0x41, 0x00]).unwrap();
		assert!(Config::load_from(&folder.0).1.is_some());
		assert_eq!(folder.names(), [FILE_NAME, BACKUP_NAME]);
	}
}
