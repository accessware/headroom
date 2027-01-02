#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod app;
mod battery;
mod config;
#[cfg_attr(windows, path = "hid.rs")]
#[cfg_attr(target_os = "macos", path = "hid_macos.rs")]
mod hid;
mod poller;
mod speech;
mod update;

use std::sync::{Arc, Mutex, mpsc};

use doorbell::{Ring, ring};
use wxdragon::main as run_app;

use crate::app::{Channels, Latest};

#[cfg(not(any(windows, target_os = "macos")))]
compile_error!("Headroom currently supports Windows and macOS only.");

const APP_NAME: &str = "Headroom";
/// Identifies the running copy to doorbell. Keep it stable across releases.
const INSTANCE_ID: &str = "headroom";

fn main() {
	// A second launch only asks the running copy to come to the front.
	let (raise_tx, raise) = mpsc::channel();
	match ring(INSTANCE_ID, &[] as &[&str]) {
		Ok(Ring::Delivered) => return,
		Ok(Ring::First(door)) => door.listen(move |_| {
			let _ = raise_tx.send(());
		}),
		// Not being able to check for another copy shouldn't stop this one.
		Err(_) => (),
	}
	let latest: Latest = Arc::new(Mutex::new("Headset: Reading…".into()));
	let stop_poller = poller::spawn(Arc::clone(&latest));
	let _ = run_app(move |_| app::run(Channels { latest, raise, stop_poller }));
}
