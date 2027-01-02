//! `cargo xtask release`: builds Headroom and packages it for a GitHub release.

use std::{
	env,
	error::Error,
	path::{Path, PathBuf},
	process::{Command, ExitCode},
};

use shipfitter::{
	host_arch_suffix,
	macos::{self, Keychain, MacApp, Notary},
	package::{Zip, cargo_build_release, crate_version, inno_setup},
	sign::Minisign,
};

const EXE_NAME: &str = if cfg!(windows) { "headroom.exe" } else { "headroom" };
/// The app's name in Finder, so its bundle is `Headroom.app`.
const APP_NAME: &str = "Headroom";
/// The bundle identifier. Keep it stable across releases, since the updater finds the running app by it.
const BUNDLE_IDENTIFIER: &str = "accessware.headroom";

fn main() -> ExitCode {
	let result = if env::args().nth(1).as_deref() == Some("release") {
		release()
	} else {
		println!("Tasks:");
		println!(
			"	release    Build Headroom in release mode, then package it: a zip and an installer on Windows, a disk image on macOS"
		);
		Ok(())
	};
	// Printed here rather than returned from main, which would print it with Debug, in quotes.
	if let Err(error) = result {
		eprintln!("Error: {error}");
		return ExitCode::FAILURE;
	}
	ExitCode::SUCCESS
}

/// Builds Headroom, then packages it in `target/release`, named for the machine's architecture,
/// such as `x64` or `arm64`.
///
/// On Windows that's `headroom-x64.zip`, a portable copy that keeps its settings beside it, and
/// `headroom_setup-x64.exe`, which installs it. On macOS it's `headroom-arm64.dmg`, holding
/// `Headroom.app`. With the minisign key in `MINISIGN_KEY` and its password in `MINISIGN_PASSWORD`,
/// each gets a `.minisig` signature beside it, which the updater checks before installing anything.
fn release() -> Result<(), Box<dyn Error>> {
	// The key is read before anything is built, so a broken secret fails at once.
	let minisign = Minisign::from_env()?;
	let artifacts = package()?;
	match minisign {
		Some(minisign) => {
			for artifact in &artifacts {
				println!("Signed {}", minisign.sign(artifact)?.display());
			}
		}
		None => println!("MINISIGN_KEY isn't set, so nothing is signed, and the updater won't install these."),
	}
	Ok(())
}

/// Builds and packages Headroom, returning the files made.
fn package() -> Result<Vec<PathBuf>, Box<dyn Error>> {
	let root = project_root();
	cargo_build_release(&root, &["headroom"])?;
	let target_dir = root.join("target/release");
	let exe = target_dir.join(EXE_NAME);
	if !exe.exists() {
		return Err(format!("{} wasn't built", exe.display()).into());
	}
	if cfg!(target_os = "macos") {
		package_macos(&root, &target_dir, &exe)
	} else {
		package_windows(&root, &target_dir, &exe)
	}
}

fn package_windows(root: &Path, target_dir: &Path, exe: &Path) -> Result<Vec<PathBuf>, Box<dyn Error>> {
	let arch = host_arch_suffix();
	let zip_path = target_dir.join(format!("headroom-{arch}.zip"));
	let mut zip = Zip::create(&zip_path)?;
	zip.file(exe, EXE_NAME)?;
	zip.file(&root.join("README.md"), "README.md")?;
	zip.file(&root.join("LICENSE"), "LICENSE.txt")?;
	zip.finish()?;
	println!("Created zip: {}", zip_path.display());
	let mut artifacts = vec![zip_path];
	// The build script wrote the installer script beside the executable. Without Inno Setup this
	// only warns, since the zip is already made.
	if inno_setup(&target_dir.join("headroom.iss"))? {
		let installer = target_dir.join(format!("headroom_setup-{arch}.exe"));
		println!("Created installer: {}", installer.display());
		artifacts.push(installer);
	}
	Ok(artifacts)
}

/// Makes `Headroom.app`, signs it, and puts it in `headroom-arm64.dmg` or `headroom-x64.dmg`, the name
/// the updater looks for. With a Developer ID certificate in the environment, see shipfitter's
/// README, the bundle is signed with it, and the disk image is notarized when App Store Connect
/// credentials are there too. Without one, the bundle is only signed ad hoc, which runs on the
/// Mac that built it, and on others once the user allows it in System Settings.
fn package_macos(root: &Path, target_dir: &Path, exe: &Path) -> Result<Vec<PathBuf>, Box<dyn Error>> {
	let version = crate_version(root, "headroom")?;
	let app = MacApp {
		name: APP_NAME,
		identifier: BUNDLE_IDENTIFIER,
		executable: EXE_NAME,
		version: &version,
		..MacApp::default()
	};
	let readme = root.join("README.md");
	let license = root.join("LICENSE");
	let bundle = app.bundle(target_dir, exe, &[], &[&readme, &license])?;
	// Held until the end, since dropping it deletes the keychain the signing identity is in.
	let keychain = Keychain::import_from_env()?;
	match &keychain {
		Some(keychain) => macos::sign_bundle(&bundle, &[], &keychain.signer())?,
		None if macos::sign(&bundle, &[])? => (),
		None => ad_hoc_sign(&bundle)?,
	}
	let dmg = target_dir.join(format!("headroom-{}.dmg", host_arch_suffix()));
	macos::dmg(&bundle, &dmg)?;
	println!("Created disk image: {}", dmg.display());
	match Notary::from_env()? {
		Some(notary) => notary.notarize(&dmg)?,
		None => println!("The App Store Connect credentials aren't set, so the disk image isn't notarized."),
	}
	Ok(vec![dmg])
}

/// Signs `bundle` without a certificate, under its identifier, so that it holds together as one app.
fn ad_hoc_sign(bundle: &Path) -> Result<(), Box<dyn Error>> {
	let status = Command::new("codesign")
		.args(["--force", "--sign", "-", "--identifier", BUNDLE_IDENTIFIER])
		.arg(bundle)
		.status()?;
	if status.success() { Ok(()) } else { Err("Signing the bundle ad hoc failed".into()) }
}

fn project_root() -> PathBuf {
	Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("xtask lives one level below the project").to_path_buf()
}
