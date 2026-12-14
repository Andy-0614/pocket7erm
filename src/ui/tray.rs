// rust 1.96 + tauri 2
// 系統匣：圖示與選單。選單每次狀態改變就整份重建，使用者清單變了也不會出錯。
// 點圖示開視窗，選單可以一鍵開關轉發、切換使用者。

use tauri::image::Image;
use tauri::menu::{CheckMenuItemBuilder, Menu, MenuBuilder, MenuItemBuilder, SubmenuBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};
use tracing::warn;

use crate::commands::{AppCtx, emit_view, lock};
use crate::i18n::Lang;
use crate::state::Snapshot;
use crate::{autostart, platform};

const TRAY_ID: &str = "main";

/// 圖示的三種顏色：開（綠）、關（灰）、錯誤（紅）。
#[derive(Clone, Copy, PartialEq, Eq)]
enum IconKind {
	On,
	Off,
	Error,
}

/// 建立系統匣。App 啟動時呼叫一次。
pub fn create(app: &AppHandle) -> tauri::Result<()> {
	let ctx = app.state::<AppCtx>();
	let snapshot = ctx.state.snapshot();
	let lang: Lang = *lock(&ctx.lang);
	let menu = build_menu(app, &snapshot, lang)?;
	TrayIconBuilder::with_id(TRAY_ID)
		.icon(make_icon(icon_kind(&ctx, &snapshot)))
		.tooltip(tooltip_of(&ctx, &snapshot, lang))
		.menu(&menu)
		.show_menu_on_left_click(false)
		.on_menu_event(|app, event| handle_menu(app, event.id().as_ref()))
		.on_tray_icon_event(|tray, event| {
			if let TrayIconEvent::Click {
				button: MouseButton::Left,
				button_state: MouseButtonState::Up,
				..
			} = event
			{
				show_window(tray.app_handle());
			}
		})
		.build(app)?;
	Ok(())
}

/// 狀態變了，重畫圖示、提示文字與整份選單。
pub fn refresh(app: &AppHandle) {
	let Some(tray) = app.tray_by_id(TRAY_ID) else {
		return;
	};
	let ctx = app.state::<AppCtx>();
	let snapshot = ctx.state.snapshot();
	let lang: Lang = *lock(&ctx.lang);
	match build_menu(app, &snapshot, lang) {
		Ok(menu) => {
			let _ = tray.set_menu(Some(menu));
		}
		Err(error) => warn!("cannot rebuild tray menu: {error}"),
	}
	let _ = tray.set_icon(Some(make_icon(icon_kind(&ctx, &snapshot))));
	let _ = tray.set_tooltip(Some(tooltip_of(&ctx, &snapshot, lang)));
}

fn icon_kind(ctx: &AppCtx, snapshot: &Snapshot) -> IconKind {
	let has_error: bool = ctx.config_error.is_some() || lock(&ctx.error).is_some();
	if has_error {
		IconKind::Error
	} else if snapshot.enabled {
		IconKind::On
	} else {
		IconKind::Off
	}
}

fn tooltip_of(ctx: &AppCtx, snapshot: &Snapshot, lang: Lang) -> String {
	if let Some(message) = ctx
		.config_error
		.clone()
		.or_else(|| lock(&ctx.error).clone())
	{
		return lang.tooltip_error(&message);
	}
	match snapshot.target_port() {
		Some(port) => lang.tooltip_on(&snapshot.current_user, port),
		None => lang.tooltip_off(&snapshot.current_user),
	}
}

fn build_menu(app: &AppHandle, snapshot: &Snapshot, lang: Lang) -> tauri::Result<Menu<tauri::Wry>> {
	let toggle = CheckMenuItemBuilder::with_id("toggle", lang.menu_toggle())
		.checked(snapshot.enabled)
		.build(app)?;

	let mut users_menu = SubmenuBuilder::new(app, lang.menu_users());
	for user in &snapshot.users {
		let label: String = format!("{} → 127.0.0.1:{}", user.name, user.target_port);
		let item = CheckMenuItemBuilder::with_id(format!("user:{}", user.name), label)
			.checked(user.name == snapshot.current_user)
			.build(app)?;
		users_menu = users_menu.item(&item);
	}
	let users_menu = users_menu.build()?;

	let show = MenuItemBuilder::with_id("show", lang.menu_show_window()).build(app)?;
	let config = MenuItemBuilder::with_id("config", lang.menu_open_config()).build(app)?;
	let autostart_item = CheckMenuItemBuilder::with_id("autostart", lang.menu_autostart())
		.checked(autostart::is_enabled())
		.build(app)?;
	let quit = MenuItemBuilder::with_id("quit", lang.menu_quit()).build(app)?;

	MenuBuilder::new(app)
		.item(&toggle)
		.separator()
		.item(&users_menu)
		.separator()
		.item(&show)
		.item(&config)
		.item(&autostart_item)
		.separator()
		.item(&quit)
		.build()
}

fn handle_menu(app: &AppHandle, id: &str) {
	let ctx = app.state::<AppCtx>();
	match id {
		"toggle" => {
			ctx.state.toggle();
		}
		"show" => show_window(app),
		"config" => platform::open_file(&ctx.config_path),
		"autostart" => {
			if let Err(error) = autostart::set_enabled(!autostart::is_enabled()) {
				warn!("cannot change autostart: {error}");
			}
			refresh(app);
			emit_view(app);
		}
		"quit" => {
			// 先關掉所有終端機，shell 子程序才不會留在背景
			// 也把遠端頁面從 tailnet 撤下
			crate::commands::remote_stop(&ctx);
			ctx.hub.clear();
			app.exit(0);
		}
		other => {
			if let Some(name) = other.strip_prefix("user:")
				&& let Err(error) = ctx.state.select_user(name)
			{
				warn!("{error}");
			}
		}
	}
}

/// 顯示主視窗並帶到最前面。
pub fn show_window(app: &AppHandle) {
	if let Some(window) = app.get_webview_window("main") {
		let _ = window.unminimize();
		let _ = window.show();
		let _ = window.set_focus();
	}
}

/// Draw a 32x32 dot as the status icon, edges softened. Colors: mint, dusty plum, rose (as in design.md).
/// 畫一個 32x32 的圓點當狀態圖示，邊緣做一點柔化。顏色用薄荷、灰紫、玫瑰（同 design.md）。
fn make_icon(kind: IconKind) -> Image<'static> {
	const SIZE: u32 = 32;
	let (red, green, blue): (u8, u8, u8) = match kind {
		IconKind::On => (0xb5, 0xea, 0xd7),
		IconKind::Off => (0x6b, 0x5e, 0x78),
		IconKind::Error => (0xff, 0x9a, 0xa2),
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
	Image::new_owned(pixels, SIZE, SIZE)
}
