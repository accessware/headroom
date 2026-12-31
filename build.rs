use std::{env, path::Path};

use shipfitter::{
	build::{configure_file, embed_commit_info, target_profile_dir},
	windows::{VersionInfo, embed_manifest},
};

fn main() {
	println!("cargo:rerun-if-changed=build.rs");
	println!("cargo:rerun-if-changed=Cargo.toml");
	println!("cargo:rerun-if-changed=headroom.iss.in");
	embed_manifest("Headroom").expect("Could not embed the Windows application manifest");
	// The commit this is built from, which the updater compares development builds by, and which the
	// executable's properties show for one.
	let commit = embed_commit_info("HEADROOM");
	let version = env::var("CARGO_PKG_VERSION").unwrap_or_default();
	let product_version = commit.is_dev.then(|| format!("{version} ({})", commit.short_hash));
	VersionInfo {
		product_name: "Headroom",
		company: "Quin Gillespie",
		copyright: "Copyright © 2026 Quin Gillespie",
		original_filename: "headroom.exe",
		product_version: product_version.as_deref(),
		..VersionInfo::default()
	}
	.embed()
	.expect("Could not embed the Windows version information");
	// The installer script for `cargo xtask release`, beside the executable it installs, with this
	// build's version and architecture filled in.
	if let Some(target_dir) = target_profile_dir() {
		configure_file(Path::new("headroom.iss.in"), &target_dir.join("headroom.iss"), &[])
			.expect("Could not write the installer script");
	}
}
