// rust 1.96 + tauri 2 + tokio 1.54
// App 的組裝：讀設定、建立共用狀態、註冊畫面指令、啟動系統匣與背景服務。

mod core;
mod ui;

// 讓各模組可以用 crate::state、crate::config 這類短路徑
use crate::core::{
	autostart, config, forwarder, history, hub, i18n, platform, remote_auth, state, tailscale,
	terminal, transfer, unix_history,
};
use crate::ui::{commands, tray};

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{Manager, WindowEvent};
use tracing::{error, info, warn};

use crate::commands::AppCtx;
use crate::config::Config;
use crate::i18n::Lang;
use crate::state::{AppState, UserEntry};

/// True when the tray icon was created. Without a tray the window is the only way in, so closing it quits.
/// 系統匣圖示建好了才為 true。沒有系統匣時視窗是唯一入口，所以關視窗就結束程式。
static TRAY_ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn run() {
	// First, before any thread starts: make sure HOME is set. 最先做，在任何執行緒啟動前：確保 HOME 有設
	platform::ensure_home();
	tracing_subscriber::fmt().with_target(false).init();

	let config_path: PathBuf = config::default_path();
	info!("config file: {}", config_path.display());

	// 設定壞了也要讓使用者看得到：用預設值把 App 開起來，錯誤顯示在畫面與系統匣
	let (config, config_error, first_run): (Config, Option<String>, bool) =
		match config::load(&config_path) {
			Ok((config, first_run)) => (config, None, first_run),
			Err(error) => {
				error!("{error}");
				(Config::default(), Some(error.to_string()), false)
			}
		};
	let mut config: Config = config;
	// 舊設定裡不是這台電腦真實帳號的使用者（例如範例的 alice、bob）直接移除
	if config_error.is_none() {
		let real: Vec<String> = platform::system_users();
		let fallback = UserEntry {
			name: platform::default_user(),
			target_port: 3000,
		};
		let (users, current, changed) =
			config::keep_real_users(&config.users, &config.current_user, &real, &fallback);
		if changed {
			config.users = users;
			config.current_user = current;
			let _ = config::save_users(&config_path, &config.users);
			let _ = config::save_current_user(&config_path, &config.current_user);
		}
	}
	let lang: Lang = Lang::resolve(&config.language);
	let config_error: Option<String> = config_error.map(|detail| lang.err_config(&detail));

	let state = match AppState::new(config.users.clone(), &config.current_user) {
		Ok(state) => state,
		Err(error) => {
			error!("{error}");
			return;
		}
	};
	let ctx = AppCtx::new(state, config, config_path, config_error, first_run, lang);

	let result = tauri::Builder::default()
		.manage(ctx)
		.invoke_handler(tauri::generate_handler![
			commands::get_view,
			commands::set_enabled,
			commands::select_user,
			commands::list_system_users,
			commands::add_user,
			commands::remove_user,
			commands::set_autostart,
			commands::set_history_days,
			commands::set_listen_port,
			commands::set_language,
			commands::open_config_file,
			commands::terminal_open,
			commands::terminal_write,
			commands::transfer_run,
			commands::terminal_resize,
			commands::terminal_close,
			commands::remote_status,
			commands::remote_set,
			commands::remote_install,
			commands::remote_open_download,
		])
		// 按視窗的關閉鈕只是收進系統匣，轉發繼續跑；真的要結束用系統匣選單的「結束」
		.on_window_event(|window, event| {
			if let WindowEvent::CloseRequested { api, .. } = event
				&& TRAY_ACTIVE.load(Ordering::Relaxed)
			{
				api.prevent_close();
				let _ = window.hide();
			}
		})
		.setup(|app| {
			let handle = app.handle().clone();
			// The tray is optional: no session bus, no GNOME extension, or --no-tray must not stop the app.
			// 系統匣是選配：沒有 session bus、GNOME 沒裝擴充功能或帶 --no-tray 都不能讓程式起不來。
			let want_tray: bool = !std::env::args().any(|argument| argument == "--no-tray");
			if want_tray {
				match tray::create(&handle) {
					Ok(()) => TRAY_ACTIVE.store(true, Ordering::Relaxed),
					Err(error) => warn!("no tray icon, using the window only: {error}"),
				}
			}
			commands::start_forwarder(&handle);
			commands::start_watcher(&handle);
			// 開機自動啟動時帶 --hidden，只放系統匣，不彈出視窗
			// Without a tray a hidden window could never be reopened, so show it. 沒有系統匣時藏起來就叫不回來，所以照常顯示
			let hidden: bool = std::env::args().any(|argument| argument == "--hidden");
			if hidden
				&& TRAY_ACTIVE.load(Ordering::Relaxed)
				&& let Some(window) = app.get_webview_window("main")
			{
				let _ = window.hide();
			}
			Ok(())
		})
		.run(tauri::generate_context!());
	if let Err(error) = result {
		error!("tauri failed to run: {error}");
	}
}
