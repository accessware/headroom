//! macOS HID transport, through `IOKit` by way of `hidapi`. Only the B0 status query is sent to the
//! headset's base station or dongle.

use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail, ensure};
use hidapi::{DeviceInfo, HidApi, HidDevice};

use crate::battery::{Battery, PROFILES, Profile};

/// The longest report any profile uses.
const MAX_REPORT_LEN: usize = 65;
const IO_TIMEOUT: Duration = Duration::from_millis(1500);

/// The interface number a profile names, such as 3 for `mi_03`.
fn interface_number(profile: &Profile) -> Option<i32> {
	profile.interface.strip_prefix("mi_")?.parse().ok()
}

/// The profile whose status interface this device is, if any. Nothing else is opened.
fn candidate_profile(device: &DeviceInfo) -> Option<&'static Profile> {
	PROFILES.into_iter().find(|profile| {
		device.vendor_id() == profile.vendor_id
			&& profile.product_ids.contains(&device.product_id())
			&& device.usage_page() == profile.usage_page
			&& device.usage() == 1
			// IOKit may not report the interface number, in which case the usage decides.
			&& (device.interface_number() < 0 || Some(device.interface_number()) == interface_number(profile))
	})
}

/// The first headset among `attempts` that opened, whatever went wrong with those before it. When
/// none did, the last error, if there was one, says more than that there's no headset.
fn first_accessible<T>(attempts: impl IntoIterator<Item = Result<Option<T>>>) -> Result<T> {
	let mut last_error = None;
	for attempt in attempts {
		match attempt {
			Ok(Some(headset)) => return Ok(headset),
			Ok(None) => (),
			Err(error) => last_error = Some(error),
		}
	}
	Err(last_error.unwrap_or_else(|| anyhow!("No supported SteelSeries headset is connected")))
}

fn find_headset() -> Result<(HidDevice, &'static Profile)> {
	let api = HidApi::new().context("Could not enumerate HID interfaces")?;
	first_accessible(api.device_list().map(|info| {
		let Some(profile) = candidate_profile(info) else {
			return Ok(None);
		};
		let device = info.open_device(&api).context("Could not open the headset")?;
		Ok(Some((device, profile)))
	}))
}

pub fn read_battery() -> Result<Battery> {
	let (device, profile) = find_headset()?;
	let mut request = [0; MAX_REPORT_LEN];
	let request = &mut request[..profile.report_len];
	request[..2].copy_from_slice(&profile.header);
	ensure!(
		device.write(request).context("HID transfer failed")? == profile.report_len,
		"Incomplete HID status request"
	);
	let deadline = Instant::now() + IO_TIMEOUT;
	loop {
		let remaining = deadline.saturating_duration_since(Instant::now());
		ensure!(!remaining.is_zero(), "Headset did not return a matching status report");
		// The first byte is the report id, 0 since these reports aren't numbered. IOKit leaves it off.
		let mut report = [0; MAX_REPORT_LEN];
		let timeout = i32::try_from(remaining.as_millis()).unwrap_or(i32::MAX);
		let length = device.read_timeout(&mut report[1..profile.report_len], timeout).context("HID transfer failed")?;
		if length == 0 {
			bail!("Headset status request timed out");
		}
		let report = &report[..=length];
		if report.starts_with(&profile.header) {
			return profile.decode(report);
		}
	}
}

#[cfg(test)]
mod tests {
	use anyhow::anyhow;

	use super::{first_accessible, interface_number, read_battery};
	use crate::battery::NOVA_ELITE;

	#[test]
	fn the_interface_number_is_read_from_the_profile() {
		assert_eq!(interface_number(&NOVA_ELITE), Some(3));
	}

	#[test]
	fn a_headset_that_does_not_open_does_not_hide_the_next() {
		let mut tried = 0;
		let attempts = [Ok(None), Err(anyhow!("Access is denied")), Ok(Some("second")), Ok(Some("third"))];
		assert_eq!(first_accessible(attempts.into_iter().inspect(|_| tried += 1)).unwrap(), "second");
		assert_eq!(tried, 3, "the ones after it aren't opened");
	}

	#[test]
	fn a_headset_that_does_not_open_is_reported_over_there_being_none() {
		let denied = first_accessible::<()>([Err(anyhow!("Access is denied")), Ok(None)]).unwrap_err();
		assert_eq!(denied.to_string(), "Access is denied");
		let none = first_accessible::<()>([Ok(None)]).unwrap_err();
		assert_eq!(none.to_string(), "No supported SteelSeries headset is connected");
	}

	#[test]
	#[ignore = "Requires a connected supported headset"]
	fn live_hid_status() {
		println!("{}", read_battery().expect("Direct HID battery query failed"));
	}
}
