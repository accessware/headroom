# Changelog

Each release's notes are the section under its version, which the release workflow copies into the GitHub release. The updater shows the commits since the running build instead.

## Unreleased

- Supports the Arctis Nova 7 (`1038:2202`), showing its headset battery level.
- Supports the Arctis Nova Pro Omni (`1038:2290`), showing its headset and spare battery levels as exact percentages.
- When `headroom.toml` can't be read, such as when another program has it locked, Headroom says so and leaves it alone instead of replacing it at the next change. A file with a mistake in it is now moved to `headroom.toml.bad`, and no longer replaces one kept earlier.

## 0.2.0

- Supports the Arctis Nova 7X (`1038:2206`), showing its headset battery level.
- Supports the Arctis Nova 7X Gen 2 (`1038:229e`), showing its headset battery level as an exact percentage.
- Supports the Arctis Nova Elite (`1038:2244`), showing its headset and spare battery levels as exact percentages.
- Supports the Arctis Nova 5 (`1038:2232`) and Nova 5X (`1038:2253`), showing their headset battery level as an exact percentage.
- The window no longer shows a Dock line for headsets that have no spare battery, or while no headset is connected.
- Choosing Exit from the notification area menu no longer crashes Headroom.
- The hotkey keeps up with your screen reader. It used to stay with whatever was running when Headroom started, so starting a screen reader later left it on a system voice, and closing one left it silent.
- The battery status in the window has a label, which screen readers read with it.
- A problem with one device no longer hides a headset connected alongside it.
- One missed reading no longer replaces the battery level with an error. Headroom tries again a second later, and only then says the headset is unavailable.
- A mistake in `headroom.toml` is reported, with a copy of the file kept, instead of quietly going back to the defaults and overwriting it later.
- Change Hotkey and Check for Updates are in a menu, opened by the Menu button.
- Updates are offered as soon as each change is built, such as support for a new headset, instead of waiting for the next version.
- Check for Updates at Startup, in the menu, turns that check on or off, which used to take editing `headroom.toml`.
- Holding the hotkey down reads the battery status once, instead of starting it over and over.
- Change Hotkey goes straight to asking for the new key.

## 0.1.0

- Shows the Arctis Nova Pro Wireless headset and spare battery levels, read straight from the base station, without SteelSeries GG.
- Alt+Shift+B reads them from anywhere, through your screen reader or a system voice, and to a braille display. Change Hotkey picks another key, or none.
- Escape hides Headroom in the notification area. Click its icon, or launch it again, to bring it back.
- Checks for updates when it starts, and installs them once you agree.
