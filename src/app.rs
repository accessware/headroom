//! The status window, its tray icon, and the system-wide hotkey. Escape hides the window to the
//! notification area; the hotkey reads the battery status from anywhere.

use std::{
	cell::{Cell, OnceCell, RefCell},
	mem,
	rc::{Rc, Weak},
	sync::{
		Arc, Mutex, PoisonError,
		mpsc::{Receiver, Sender},
	},
};

use key_chord::KeyChord;
use wx_utils::{
	global_hotkeys::GlobalHotkeys,
	post_to_ui,
	shortcuts::{TabScope, prompt_for_shortcut},
	show_error, show_warning,
	tray::{Tray, Visibility},
};
use wxdragon::{prelude::*, timer::Timer};

use crate::{APP_NAME, config::Config, speech, update};

const UI_TICK_MS: i32 = 200;

/// The items of the menu that the Menu button opens.
mod ids {
	wx_utils::seq_ids!(100 => CHANGE_HOTKEY, CHECK_FOR_UPDATES, CHECK_AT_STARTUP, DEVELOPMENT_BUILDS);
	pub const ALL: [i32; 4] = [CHANGE_HOTKEY, CHECK_FOR_UPDATES, CHECK_AT_STARTUP, DEVELOPMENT_BUILDS];
}

/// The newest status text, written by the poller and read by the window and the hotkey.
pub type Latest = Arc<Mutex<String>>;

pub fn read_latest(latest: &Latest) -> String {
	latest.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

pub struct Channels {
	pub latest: Latest,
	/// A second copy was started, so come to the front.
	pub raise: Receiver<()>,
	pub stop_poller: Sender<()>,
}

struct App {
	frame: Frame,
	field: TextCtrl,
	hint: StaticText,
	menu_button: Button,
	/// The item just picked from the menu, until the menu has closed and it can be acted on.
	picked: Cell<Option<i32>>,
	visibility: Rc<Visibility>,
	/// Kept for as long as the icon is up.
	tray: OnceCell<Tray>,
	/// Exit was chosen while a dialog was open. The UI timer closes the window once none is, since
	/// closing it under a modal dialog upsets wxWidgets.
	exiting: Cell<bool>,
	config: RefCell<Config>,
	hotkeys: RefCell<Option<GlobalHotkeys>>,
	latest: Latest,
}

/// The window's controls, laid out but not yet wired up.
struct Controls {
	frame: Frame,
	panel: Panel,
	field: TextCtrl,
	hint: StaticText,
	menu_button: Button,
	exit: Button,
}

pub fn run(channels: Channels) {
	let Channels { latest, raise, stop_poller } = channels;
	let (config, unreadable) = Config::load();
	let Controls { frame, panel, field, hint, menu_button, exit } =
		lay_out(&read_latest(&latest), &hint_text(config.hotkey().as_ref()));

	let app = Rc::new(App {
		frame,
		field,
		hint,
		menu_button,
		picked: Cell::new(None),
		visibility: Rc::new(Visibility::new(frame)),
		tray: OnceCell::new(),
		exiting: Cell::new(false),
		config: RefCell::new(config),
		hotkeys: RefCell::new(None),
		latest,
	});
	let (clicked, menu) = (Rc::clone(&app.visibility), Rc::clone(&app.visibility));
	let tray = Tray::builder(APP_NAME)
		.on_click(move || clicked.come_forward())
		.on_show_hide(move || menu.show_or_hide())
		.build(&app.frame);
	tray.on_exit({
		let app = Rc::downgrade(&app);
		move || with(&app, App::exit)
	});
	let _ = app.tray.set(tray);
	let missed = app.register_hotkey();

	menu_button.on_click({
		let app = Rc::downgrade(&app);
		move |_| with(&app, App::show_menu)
	});
	exit.on_click({
		let app = Rc::downgrade(&app);
		move |_| with(&app, App::exit)
	});
	app.frame.on_menu({
		let app = Rc::downgrade(&app);
		move |event| {
			if ids::ALL.contains(&event.get_id()) {
				with(&app, |app| app.picked.set(Some(event.get_id())));
			} else {
				event.skip(true);
			}
		}
	});
	app.frame.on_char_hook({
		let app = Rc::downgrade(&app);
		move |event| {
			if matches!(&event, WindowEventData::Keyboard(key) if key.get_key_code() == Some(WXK_ESCAPE)) {
				with(&app, |app| app.visibility.hide());
			} else {
				event.skip(true);
			}
		}
	});

	let timer = Timer::new(&panel);
	timer.on_tick({
		let app = Rc::downgrade(&app);
		move |_| {
			with(&app, |app| {
				if app.exiting.get() {
					app.exit();
				}
				app.refresh();
				if raise.try_iter().count() > 0 {
					app.visibility.come_forward();
				}
			});
		}
	});
	timer.start(UI_TICK_MS, false);

	app.frame.on_close({
		let app = Rc::clone(&app);
		move |event| {
			timer.stop();
			let _ = stop_poller.send(());
			// Leaked rather than dropped: dropping waits for the hotkey thread, which can hang the
			// window while it closes. Windows releases the hotkey when the process exits.
			mem::forget(app.hotkeys.borrow_mut().take());
			event.skip(true);
		}
	});
	app.frame.centre();
	app.visibility.come_forward();
	app.field.set_focus();
	update::come_forward_after_update(&app.frame);
	if let Some(problem) = unreadable {
		show_warning(&app.frame, problem, APP_NAME);
	}
	if let Some(chord) = missed {
		app.warn_unregistered(&chord);
	}
	let (check_at_startup, development) = {
		let config = app.config.borrow();
		(config.check_for_updates(), config.development_builds())
	};
	if check_at_startup {
		update::check(&app.frame, development, true);
	}
}

/// Laid out with the hint it starts with, so the window is sized to fit it.
fn lay_out(status: &str, hint: &str) -> Controls {
	let frame = Frame::builder().with_title(&format!("{APP_NAME} — SteelSeries headset")).build();
	let panel = Panel::builder(&frame).build();
	let sizer = BoxSizer::builder(Orientation::Vertical).build();
	// Screen readers name the field after the label created just before it.
	let label = StaticText::builder(&panel).with_label("&Battery status").build();
	sizer.add(&label, 0, SizerFlag::Left | SizerFlag::Right | SizerFlag::Top, 12);
	let field = TextCtrl::builder(&panel)
		.with_value(status)
		.with_style(TextCtrlStyle::ReadOnly | TextCtrlStyle::MultiLine)
		.with_size(Size::new(460, 90))
		.build();
	sizer.add(&field, 1, SizerFlag::Expand | SizerFlag::All, 12);
	let hint = StaticText::builder(&panel).with_label(hint).build();
	sizer.add(&hint, 0, SizerFlag::Expand | SizerFlag::Left | SizerFlag::Right, 12);
	let menu_button = Button::builder(&panel).with_label("&Menu").build();
	let exit = Button::builder(&panel).with_label("E&xit").build();
	let buttons = BoxSizer::builder(Orientation::Horizontal).build();
	buttons.add(&menu_button, 0, SizerFlag::Right, 8);
	buttons.add(&exit, 0, SizerFlag::empty(), 0);
	sizer.add_sizer(&buttons, 0, SizerFlag::AlignRight | SizerFlag::All, 12);
	panel.set_sizer_and_fit(sizer, true);
	let outer = BoxSizer::builder(Orientation::Vertical).build();
	outer.add(&panel, 1, SizerFlag::Expand, 0);
	frame.set_sizer_and_fit(outer, true);
	Controls { frame, panel, field, hint, menu_button, exit }
}

fn hint_text(chord: Option<&KeyChord>) -> String {
	let hotkey = chord.map_or_else(
		|| "No hotkey is set for reading the battery status.".into(),
		|chord| format!("Press {} anywhere to hear the battery status.", chord.to_display_string()),
	);
	format!("{hotkey} Escape hides {APP_NAME} in the notification area.")
}

/// Runs `f` on the app if it still exists, so handlers don't keep it alive.
fn with(app: &Weak<App>, f: impl FnOnce(&App)) {
	if let Some(app) = app.upgrade() {
		f(&app);
	}
}

/// The status as one line, which reads better in speech and braille than two.
fn spoken(status: &str) -> String {
	status.replace('\n', ". ")
}

impl App {
	/// Closes the window, which ends Headroom, once no dialog is open over it.
	fn exit(&self) {
		if self.visibility.close_dialog() {
			self.exiting.set(true);
		} else {
			self.frame.close(true);
		}
	}

	/// Opens the menu under its button, and does what's picked from it once it has closed, so no
	/// dialog opens with the menu still up.
	fn show_menu(&self) {
		let (check_at_startup, development) = {
			let config = self.config.borrow();
			(config.check_for_updates(), config.development_builds())
		};
		let mut menu = Menu::builder()
			.append_item(ids::CHANGE_HOTKEY, "Change &Hotkey…", "")
			.append_separator()
			.append_item(ids::CHECK_FOR_UPDATES, "Check for &Updates", "")
			.append_check_item(ids::CHECK_AT_STARTUP, "Check for Updates at &Startup", "")
			.append_check_item(ids::DEVELOPMENT_BUILDS, "Get &Development Builds", "")
			.build();
		menu.check_item(ids::CHECK_AT_STARTUP, check_at_startup);
		menu.check_item(ids::DEVELOPMENT_BUILDS, development);
		self.picked.set(None);
		let below = self.menu_button.client_to_screen(Point::new(0, self.menu_button.get_size().height));
		self.menu_button.popup_menu(&mut menu, Some(below));
		drop(menu);
		match self.picked.take() {
			Some(ids::CHANGE_HOTKEY) => self.change_hotkey(),
			Some(ids::CHECK_FOR_UPDATES) => update::check(&self.frame, development, false),
			Some(ids::CHECK_AT_STARTUP) => {
				self.change_settings(|config| config.set_check_for_updates(!check_at_startup));
			}
			Some(ids::DEVELOPMENT_BUILDS) => {
				self.change_settings(|config| config.set_development_builds(!development));
			}
			_ => (),
		}
	}

	fn refresh(&self) {
		let text = read_latest(&self.latest);
		if self.field.get_value() != text {
			self.field.change_value(&text);
		}
	}

	/// Registers the configured hotkey, replacing any registered before. Returns the hotkey's
	/// name if another program already holds it.
	fn register_hotkey(&self) -> Option<String> {
		drop(self.hotkeys.borrow_mut().take());
		let chord = self.config.borrow().hotkey();
		self.hint.set_label(&hint_text(chord.as_ref()));
		let chord = chord?;
		let latest = Arc::clone(&self.latest);
		let (running, failed) = GlobalHotkeys::register_without_repeat(vec![(chord.clone(), ())], move |()| {
			let text = spoken(&read_latest(&latest));
			post_to_ui(move || speech::output(&text));
		});
		*self.hotkeys.borrow_mut() = running;
		(!failed.is_empty()).then(|| chord.to_display_string())
	}

	/// Changes the settings and saves them. The change lasts until Headroom exits even if it can't be
	/// saved.
	fn change_settings(&self, change: impl FnOnce(&mut Config)) {
		let saved = {
			let mut config = self.config.borrow_mut();
			change(&mut config);
			config.save()
		};
		if let Err(error) = saved {
			show_error(&self.frame, format!("The change couldn't be saved: {error}"), APP_NAME);
		}
	}

	fn change_hotkey(&self) {
		// Unregistered while the dialog is open, so pressing the current hotkey there is captured
		// instead of being read out.
		drop(self.hotkeys.borrow_mut().take());
		let current = self.config.borrow().hotkey();
		if let Some(edited) =
			prompt_for_shortcut(&self.frame, "reading the battery status", current.as_ref(), TabScope::Global)
			&& edited != current
		{
			self.change_settings(|config| config.set_hotkey(edited.as_ref()));
		}
		if let Some(chord) = self.register_hotkey() {
			self.warn_unregistered(&chord);
		}
		self.field.set_focus();
	}

	fn warn_unregistered(&self, chord: &str) {
		show_warning(
			&self.frame,
			format!(
				"{chord} couldn't be set up, so it won't read the battery status. Another program may be using it. Choose Change Hotkey from the menu to pick a different one."
			),
			APP_NAME,
		);
	}
}
