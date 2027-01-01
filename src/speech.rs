//! Output through the user's screen reader, or a system voice when none is running, for the
//! hotkey that works while Headroom's window is hidden.

use std::cell::RefCell;

use prismer::{Backend, Prism};

thread_local! {
	// Only used from the UI thread, and a backend isn't Send.
	static SPEAKER: RefCell<Speaker> = RefCell::new(Speaker::new(Prism::new().ok()));
}

/// Speaks and brailles `text`, interrupting whatever is being said. Does nothing when no output
/// is available.
pub fn output(text: &str) {
	SPEAKER.with_borrow_mut(|speaker| speaker.output(text));
}

struct Speaker {
	/// Leaked, since there's only ever one, and it's needed for as long as Headroom runs.
	prism: Option<&'static Prism>,
	/// Kept until the next output, since dropping a system voice cuts it off.
	backend: Option<Backend>,
}

impl Speaker {
	fn new(prism: Option<Prism>) -> Self {
		Self { prism: prism.map(|prism| &*Box::leak(Box::new(prism))), backend: None }
	}

	/// The backend is chosen again each time, since a screen reader can start, close or be swapped
	/// for another while Headroom runs. It costs next to nothing with a screen reader running, and
	/// about 50 ms to start a system voice.
	fn output(&mut self, text: &str) {
		self.backend = self.prism.and_then(|prism| prism.create_best().ok());
		if let Some(backend) = &self.backend {
			let _ = backend.output_interrupting(text);
		}
	}
}

#[cfg(test)]
mod tests {
	use std::sync::{
		Arc, Mutex,
		atomic::{AtomicBool, Ordering::Relaxed},
	};

	use prismer::{CustomBackend, Error, Features, Prism, RegistryBuilder, Result};

	use super::Speaker;

	/// A screen reader that can be started and closed, or a voice, that notes what it's given.
	struct Fake {
		name: &'static str,
		running: Arc<AtomicBool>,
		heard: Arc<Mutex<Vec<String>>>,
	}

	impl CustomBackend for Fake {
		const FEATURES: Features = Features::OUTPUT;

		fn initialize(&mut self) -> Result<()> {
			if self.running.load(Relaxed) { Ok(()) } else { Err(Error::BackendNotAvailable) }
		}

		fn output(&mut self, text: &str, _interrupt: bool) -> Result<()> {
			self.initialize()?;
			self.heard.lock().unwrap().push(format!("{}: {text}", self.name));
			Ok(())
		}
	}

	#[test]
	fn follows_screen_readers_as_they_start_and_close() {
		let heard = Arc::default();
		let mut registry = RegistryBuilder::new().unwrap();
		let mut add = |name, priority, running| {
			let running = Arc::new(AtomicBool::new(running));
			let (started, heard) = (Arc::clone(&running), Arc::clone(&heard));
			let make = move || Some(Fake { name, running: Arc::clone(&started), heard: Arc::clone(&heard) });
			registry.add_backend(name, priority, make).unwrap();
			running
		};
		// The registry has the real backends too. These come before all of them, and the voice never
		// closes, so the test can't speak.
		add("Voice", 1000, true);
		let reader = add("Reader", 2000, false);
		let prism = Prism::builder().registry(&registry.build().unwrap()).build().unwrap();
		let mut speaker = Speaker::new(Some(prism));

		speaker.output("before it starts");
		reader.store(true, Relaxed);
		speaker.output("once it starts");
		reader.store(false, Relaxed);
		speaker.output("once it closes");
		reader.store(true, Relaxed);
		speaker.output("once it's back");

		assert_eq!(
			*heard.lock().unwrap(),
			["Voice: before it starts", "Reader: once it starts", "Voice: once it closes", "Reader: once it's back"]
		);
	}
}
