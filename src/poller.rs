//! Reading the headset on a background thread, so a slow or missing device never blocks the window.

use std::{
	mem,
	sync::{
		PoisonError,
		mpsc::{self, RecvTimeoutError, Sender},
	},
	thread,
	time::Duration,
};

use anyhow::Result;

use crate::{app::Latest, battery::Battery, hid::read_battery};

const POLL_INTERVAL: Duration = Duration::from_secs(5);
/// How soon to try again after a reading fails for the first time.
const RETRY_DELAY: Duration = Duration::from_secs(1);

/// Stores each reading in `latest`. Sending on, or dropping, the returned sender stops the thread.
pub fn spawn(latest: Latest) -> Sender<()> {
	let (stop_tx, stop_rx) = mpsc::channel::<()>();
	thread::spawn(move || {
		let mut readings = Readings::default();
		loop {
			let (text, wait) = readings.next(read_battery());
			if let Some(text) = text {
				*latest.lock().unwrap_or_else(PoisonError::into_inner) = text;
			}
			if !matches!(stop_rx.recv_timeout(wait), Err(RecvTimeoutError::Timeout)) {
				break;
			}
		}
	});
	stop_tx
}

#[derive(Default)]
struct Readings {
	/// The last reading worked.
	working: bool,
}

impl Readings {
	/// What to show now, or `None` to leave what's there, and how long to wait before reading again.
	///
	/// A headset that was just working can miss one reading, as when another program is talking to
	/// it too. Its last level stays up for the second it takes to try again.
	fn next(&mut self, reading: Result<Battery>) -> (Option<String>, Duration) {
		let was_working = mem::replace(&mut self.working, reading.is_ok());
		match reading {
			Ok(battery) => (Some(battery.to_string()), POLL_INTERVAL),
			Err(_) if was_working => (None, RETRY_DELAY),
			Err(error) => (Some(format!("Headset: Unavailable — {error:#}")), POLL_INTERVAL),
		}
	}
}

#[cfg(test)]
mod tests {
	use anyhow::{Result, anyhow};

	use super::{POLL_INTERVAL, RETRY_DELAY, Readings};
	use crate::battery::{Battery, NOVA_5};

	fn level(percent: u8) -> Result<Battery> {
		NOVA_5.decode(&[0x00, 0xb0, 0x03, 0x02, percent, 0x03])
	}

	fn timeout() -> Result<Battery> {
		Err(anyhow!("Headset status request timed out"))
	}

	fn shown(percent: u8) -> String {
		format!("Headset: {percent}% — On battery")
	}

	#[test]
	fn one_missed_reading_leaves_the_last_one_up_and_is_retried_soon() {
		let mut readings = Readings::default();
		assert_eq!(readings.next(level(50)), (Some(shown(50)), POLL_INTERVAL));
		assert_eq!(readings.next(timeout()), (None, RETRY_DELAY));
		assert_eq!(readings.next(level(49)), (Some(shown(49)), POLL_INTERVAL));
		assert_eq!(readings.next(timeout()), (None, RETRY_DELAY), "each miss after a reading is forgiven");
	}

	#[test]
	fn a_headset_that_stays_away_is_reported_until_it_is_back() {
		let gone = Some("Headset: Unavailable — Headset status request timed out".to_owned());
		let mut readings = Readings::default();
		assert_eq!(readings.next(timeout()), (gone.clone(), POLL_INTERVAL), "nothing to leave up at startup");
		assert_eq!(readings.next(level(50)), (Some(shown(50)), POLL_INTERVAL));
		assert_eq!(readings.next(timeout()), (None, RETRY_DELAY));
		assert_eq!(readings.next(timeout()), (gone.clone(), POLL_INTERVAL));
		assert_eq!(readings.next(timeout()), (gone, POLL_INTERVAL));
		assert_eq!(readings.next(level(50)), (Some(shown(50)), POLL_INTERVAL));
	}
}
