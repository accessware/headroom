//! The settings file, `headroom.toml`.

use std::{io, sync::LazyLock};

use homeport::{Homeport, InstallKind, Loaded, Store};
use key_chord::KeyChord;
use serde::{Deserialize, Serialize};
use toml::{de, from_str, to_string};

const FILE_NAME: &str = "headroom.toml";

/// Written as `"none"` when the user has cleared it, so that clearing it survives a restart
/// instead of falling back to the default.
const NO_HOTKEY: &str = "none";

/// The one store for the settings file, since it remembers whether saving over it is safe.
static STORE: LazyLock<Store> = LazyLock::new(|| home().store(FILE_NAME));

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
	read_status_hotkey: String,
	/// Whether to look for a newer release each time Headroom starts.
	check_for_updates: bool,
}

impl Default for Config {
	fn default() -> Self {
		Self { read_status_hotkey: default_hotkey().to_string(), check_for_updates: true }
	}
}

impl Config {
	/// Reads the settings, or the defaults when there are none yet. When there are some that can't be
	/// read, it's the defaults and what to tell the user, since they'd otherwise find their settings
	/// ignored without a word.
	pub fn load() -> (Self, Option<String>) {
		Self::load_from(&STORE)
	}

	fn load_from(store: &Store) -> (Self, Option<String>) {
		let problem = match store.load(|text| from_str(text).map_err(|error| describe(&error, text))) {
			Loaded::Loaded(config) => return (config, None),
			Loaded::Missing => return (Self::default(), None),
			Loaded::SetAside { error, path } => format!(
				"Headroom couldn't read its settings, so it's using the defaults. Your old settings are now in {}.\n\n{error}",
				path.display()
			),
			Loaded::Unreadable(error) => format!(
				"Headroom couldn't read its settings in {}, so it's using the defaults. Until Headroom restarts, it won't save changes to the settings.\n\n{error}",
				store.path().display()
			),
		};
		(Self::default(), Some(problem))
	}

	pub fn save(&self) -> io::Result<()> {
		self.save_to(&STORE)
	}

	fn save_to(&self, store: &Store) -> io::Result<()> {
		store.save(&to_string(self).map_err(io::Error::other)?)
	}

	/// `None` when it's been cleared, and also when it can't be read, which the user finds out from the
	/// hint in the window saying no hotkey is set.
	pub fn hotkey(&self) -> Option<KeyChord> {
		KeyChord::parse_optional(&self.read_status_hotkey).ok().flatten()
	}

	pub const fn check_for_updates(&self) -> bool {
		self.check_for_updates
	}

	pub const fn set_check_for_updates(&mut self, check: bool) {
		self.check_for_updates = check;
	}

	pub fn set_hotkey(&mut self, chord: Option<KeyChord>) {
		self.read_status_hotkey = chord.map_or_else(|| NO_HOTKEY.into(), |chord| chord.to_string());
	}
}

/// Alt+Shift+B reads the battery status from anywhere.
pub fn default_hotkey() -> KeyChord {
	KeyChord::new("B").alt().shift()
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
	use std::{env, fs, path::PathBuf, process};

	use homeport::Store;
	use toml::{from_str, to_string};

	use super::{Config, FILE_NAME, default_hotkey};

	const ASIDE_NAME: &str = "headroom.toml.bad";

	/// A folder of its own for one test, removed after it.
	struct Folder(PathBuf);

	impl Folder {
		fn new(name: &str) -> Self {
			let path = env::temp_dir().join(format!("headroom-{name}-{}", process::id()));
			let _ = fs::remove_dir_all(&path);
			fs::create_dir_all(&path).unwrap();
			Self(path)
		}

		fn store(&self) -> Store {
			Store::new(self.0.join(FILE_NAME))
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
		assert_eq!(default_hotkey().to_string(), "Alt+Shift+B");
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
	fn no_settings_yet_is_not_a_problem() {
		let folder = Folder::new("none");
		assert_eq!(Config::load_from(&folder.store()), (Config::default(), None));
		assert_eq!(Config::load_from(&Store::new("Z:/nowhere/at/all")), (Config::default(), None));
		assert_eq!(folder.names().len(), 0);
	}

	#[test]
	fn saved_settings_are_loaded_again() {
		let folder = Folder::new("save");
		let store = folder.store();
		let _ = Config::load_from(&store);
		without_updates().save_to(&store).unwrap();
		assert_eq!(Config::load_from(&folder.store()), (without_updates(), None));
		assert_eq!(folder.names(), [FILE_NAME]);
	}

	#[test]
	fn settings_with_a_mistake_are_reported_and_survive_the_next_save() {
		let folder = Folder::new("mistake");
		let written = "read_status_hotkey = \"Ctrl+Alt+H\"\ncheck_for_updates = flase\n";
		fs::write(folder.0.join(FILE_NAME), written).unwrap();
		let store = folder.store();
		let (config, problem) = Config::load_from(&store);
		assert_eq!(config, Config::default());
		let problem = problem.unwrap();
		assert!(problem.contains("Line 2: ") && problem.contains(ASIDE_NAME), "{problem}");

		config.save_to(&store).unwrap();
		assert_eq!(fs::read_to_string(folder.0.join(ASIDE_NAME)).unwrap(), written);
		assert_eq!(Config::load_from(&store), (Config::default(), None));
	}

	#[test]
	fn settings_that_cannot_be_read_are_reported_and_never_replaced() {
		let folder = Folder::new("unreadable");
		// A folder can't be read as a file.
		fs::create_dir(folder.0.join(FILE_NAME)).unwrap();
		let store = folder.store();
		let (config, problem) = Config::load_from(&store);
		assert!(problem.unwrap().contains("won't save"));
		assert!(config.save_to(&store).is_err());
		assert_eq!(folder.names(), [FILE_NAME]);
	}

	#[test]
	fn settings_that_are_not_text_are_reported() {
		let folder = Folder::new("not-text");
		fs::write(folder.0.join(FILE_NAME), [0xff, 0xfe, 0x41, 0x00]).unwrap();
		assert!(Config::load_from(&folder.store()).1.is_some());
		assert_eq!(folder.names(), [ASIDE_NAME]);
	}
}
