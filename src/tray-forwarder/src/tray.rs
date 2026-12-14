// rust 1.96 + tray-icon 0.28 + tao 0.38
// 系統匣：圖示、選單，以及把選單點擊翻譯成「動作」。
// 這裡只管畫面，不改狀態；改狀態由 main.rs 依動作去做。

use std::process::Command;

use tray_icon::menu::{
	CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu,
};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::i18n::Lang;
use crate::state::Snapshot;

/// 丟進 tao 事件迴圈的訊息。
pub enum UserEvent {
	Menu(MenuEvent),
	Tray(TrayIconEvent),
	/// 共用狀態變了（可能是網頁改的），要重畫圖示與選單
	StateChanged,
	/// 啟動失敗之類的嚴重錯誤，顯示在圖示提示文字上
	Fatal(String),
}

/// 使用者在系統匣做的動作。
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
	Toggle,
	SelectUser(String),
	OpenWeb,
	ShowQr,
	ShowLanQr,
	ToggleAutostart,
	Quit,
}

pub struct TrayUi {
	tray: TrayIcon,
	toggle_item: CheckMenuItem,
	user_items: Vec<(String, CheckMenuItem)>,
	open_web_id: MenuId,
	qr_id: MenuId,
	lan_qr_id: Option<MenuId>,
	autostart_item: CheckMenuItem,
	quit_id: MenuId,
	lang: Lang,
}

/// 圖示的三種顏色：開（綠）、關（灰）、錯誤（紅）。
#[derive(Clone, Copy, PartialEq, Eq)]
enum IconKind {
	On,
	Off,
	Error,
}

impl TrayUi {
	pub fn new(
		snapshot: &Snapshot,
		autostart_enabled: bool,
		lang: Lang,
		allow_lan: bool,
	) -> Result<TrayUi, String> {
		let menu = Menu::new();

		let toggle_item = CheckMenuItem::new(lang.menu_toggle(), true, snapshot.enabled, None);
		let users_menu = Submenu::new(lang.menu_users(), true);
		let mut user_items: Vec<(String, CheckMenuItem)> = Vec::new();
		for user in &snapshot.users {
			let label: String = format!("{} → 127.0.0.1:{}", user.name, user.target_port);
			let checked: bool = user.name == snapshot.current_user;
			let item = CheckMenuItem::new(label, true, checked, None);
			users_menu
				.append(&item)
				.map_err(|error| error.to_string())?;
			user_items.push((user.name.clone(), item));
		}
		let open_web = MenuItem::new(lang.menu_open_web(), true, None);
		let qr_item = MenuItem::new(lang.menu_show_qr(), true, None);
		let lan_qr_item = MenuItem::new(lang.menu_show_lan_qr(), true, None);
		let autostart_item =
			CheckMenuItem::new(lang.menu_autostart(), true, autostart_enabled, None);
		let quit = MenuItem::new(lang.menu_quit(), true, None);

		let separator_a = PredefinedMenuItem::separator();
		let separator_b = PredefinedMenuItem::separator();
		let separator_c = PredefinedMenuItem::separator();
		menu.append(&toggle_item)
			.map_err(|error| error.to_string())?;
		menu.append(&separator_a)
			.map_err(|error| error.to_string())?;
		menu.append(&users_menu)
			.map_err(|error| error.to_string())?;
		menu.append(&separator_b)
			.map_err(|error| error.to_string())?;
		menu.append(&open_web).map_err(|error| error.to_string())?;
		menu.append(&qr_item).map_err(|error| error.to_string())?;
		if allow_lan {
			menu.append(&lan_qr_item)
				.map_err(|error| error.to_string())?;
		}
		menu.append(&autostart_item)
			.map_err(|error| error.to_string())?;
		menu.append(&separator_c)
			.map_err(|error| error.to_string())?;
		menu.append(&quit).map_err(|error| error.to_string())?;

		let kind: IconKind = if snapshot.enabled {
			IconKind::On
		} else {
			IconKind::Off
		};
		let tray = TrayIconBuilder::new()
			.with_menu(Box::new(menu))
			.with_menu_on_left_click(false)
			.with_tooltip(tooltip_of(snapshot, lang))
			.with_icon(make_icon(kind)?)
			.build()
			.map_err(|error| error.to_string())?;

		Ok(TrayUi {
			tray,
			toggle_item,
			user_items,
			open_web_id: open_web.id().clone(),
			qr_id: qr_item.id().clone(),
			lan_qr_id: if allow_lan {
				Some(lan_qr_item.id().clone())
			} else {
				None
			},
			autostart_item,
			quit_id: quit.id().clone(),
			lang,
		})
	}

	/// 狀態變了，重畫圖示、提示文字與勾選。
	pub fn refresh(&self, snapshot: &Snapshot) {
		self.toggle_item.set_checked(snapshot.enabled);
		for (name, item) in &self.user_items {
			item.set_checked(*name == snapshot.current_user);
		}
		let kind: IconKind = if snapshot.enabled {
			IconKind::On
		} else {
			IconKind::Off
		};
		if let Ok(icon) = make_icon(kind) {
			let _ = self.tray.set_icon(Some(icon));
		}
		let _ = self.tray.set_tooltip(Some(tooltip_of(snapshot, self.lang)));
	}

	/// 顯示錯誤：圖示變紅，提示文字寫原因。
	pub fn show_error(&self, message: &str) {
		if let Ok(icon) = make_icon(IconKind::Error) {
			let _ = self.tray.set_icon(Some(icon));
		}
		let _ = self
			.tray
			.set_tooltip(Some(self.lang.tooltip_error(message)));
	}

	pub fn set_autostart_checked(&self, checked: bool) {
		self.autostart_item.set_checked(checked);
	}

	/// 把選單點擊翻成動作。不認得的 id 回傳 None。
	pub fn action_for(&self, event: &MenuEvent) -> Option<Action> {
		let id: &MenuId = &event.id;
		if *id == *self.toggle_item.id() {
			return Some(Action::Toggle);
		}
		for (name, item) in &self.user_items {
			if *id == *item.id() {
				return Some(Action::SelectUser(name.clone()));
			}
		}
		if *id == self.open_web_id {
			return Some(Action::OpenWeb);
		}
		if *id == self.qr_id {
			return Some(Action::ShowQr);
		}
		if self.lan_qr_id.as_ref() == Some(id) {
			return Some(Action::ShowLanQr);
		}
		if *id == *self.autostart_item.id() {
			return Some(Action::ToggleAutostart);
		}
		if *id == self.quit_id {
			return Some(Action::Quit);
		}
		None
	}
}

/// 左鍵放開算「切換開關」。
pub fn is_left_click(event: &TrayIconEvent) -> bool {
	matches!(
		event,
		TrayIconEvent::Click {
			button: MouseButton::Left,
			button_state: MouseButtonState::Up,
			..
		}
	)
}

fn tooltip_of(snapshot: &Snapshot, lang: Lang) -> String {
	match snapshot.target_port() {
		Some(port) => lang.tooltip_on(&snapshot.current_user, port),
		None => lang.tooltip_off(&snapshot.current_user),
	}
}

/// 畫一個 32x32 的圓點當圖示，邊緣做一點柔化。顏色用 Tokyo Night 的綠、灰、紅。
fn make_icon(kind: IconKind) -> Result<Icon, String> {
	const SIZE: u32 = 32;
	let (red, green, blue): (u8, u8, u8) = match kind {
		IconKind::On => (0x9e, 0xce, 0x6a),
		IconKind::Off => (0x56, 0x5f, 0x89),
		IconKind::Error => (0xf7, 0x76, 0x8e),
	};
	let center: f32 = (SIZE as f32 - 1.0) / 2.0;
	let radius: f32 = 13.0;
	let mut pixels: Vec<u8> = Vec::with_capacity((SIZE * SIZE * 4) as usize);
	for y in 0..SIZE {
		for x in 0..SIZE {
			let dx: f32 = x as f32 - center;
			let dy: f32 = y as f32 - center;
			let distance: f32 = (dx * dx + dy * dy).sqrt();
			let coverage: f32 = (radius + 0.5 - distance).clamp(0.0, 1.0);
			pixels.push(red);
			pixels.push(green);
			pixels.push(blue);
			pixels.push((coverage * 255.0) as u8);
		}
	}
	Icon::from_rgba(pixels, SIZE, SIZE).map_err(|error| error.to_string())
}

/// 用系統預設瀏覽器開網址。不經過 shell，Windows 也不會閃黑視窗。
pub fn open_in_browser(url: &str) {
	let mut command: Command;
	if cfg!(windows) {
		command = Command::new("rundll32");
		command.args(["url.dll,FileProtocolHandler", url]);
		#[cfg(windows)]
		{
			use std::os::windows::process::CommandExt;
			const CREATE_NO_WINDOW: u32 = 0x0800_0000;
			command.creation_flags(CREATE_NO_WINDOW);
		}
	} else if cfg!(target_os = "macos") {
		command = Command::new("open");
		command.arg(url);
	} else {
		command = Command::new("xdg-open");
		command.arg(url);
	}
	if let Err(error) = command.spawn() {
		tracing::warn!("cannot open browser: {error}");
	}
}
