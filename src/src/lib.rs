// rust 1.96 + tauri 2 + axum 0.8 + tokio 1.54
// App 的組裝：讀設定、建立共用狀態、註冊畫面指令、啟動系統匣與背景服務。

mod core;
mod ui;
mod web_terminal;

// 讓各模組可以用 crate::state、crate::config 這類短路徑
use crate::core::{autostart, config, forwarder, i18n, pairing, platform, state, terminal};
use crate::ui::{commands, tray};

use std::path::PathBuf;

use tauri::{Manager, WindowEvent};
use tracing::{error, info};

use crate::commands::AppCtx;
use crate::config::Config;
use crate::i18n::Lang;
use crate::state::{AppState, UserEntry};

pub fn run() {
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
	// 網頁終端機要有 token：第一次沒有就產生並存回設定檔
	if config_error.is_none()
		&& config.web_terminal
		&& config.web_token.trim().is_empty()
		&& let Ok(token) = config::generate_token()
	{
		let _ = config::save_string(&config_path, "web_token", &token);
		config.web_token = token;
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
			commands::set_web_terminal,
			commands::open_web_terminal,
			commands::regenerate_token,
			commands::set_allow_remote,
			commands::set_autostart,
			commands::set_language,
			commands::open_config_file,
			commands::terminal_open,
			commands::terminal_write,
			commands::terminal_resize,
			commands::terminal_close,
		])
		// 按視窗的關閉鈕只是收進系統匣，轉發繼續跑；真的要結束用系統匣選單的「結束」
		.on_window_event(|window, event| {
			if let WindowEvent::CloseRequested { api, .. } = event {
				api.prevent_close();
				let _ = window.hide();
			}
		})
		.setup(|app| {
			let handle = app.handle().clone();
			tray::create(&handle)?;
			commands::start_forwarder(&handle);
			commands::sync_web_terminals(&handle);
			commands::start_watcher(&handle);
			// 開機自動啟動時帶 --hidden，只放系統匣，不彈出視窗
			let hidden: bool = std::env::args().any(|argument| argument == "--hidden");
			if hidden && let Some(window) = app.get_webview_window("main") {
				let _ = window.hide();
			}
			Ok(())
		})
		.run(tauri::generate_context!());
	if let Err(error) = result {
		error!("tauri failed to run: {error}");
	}
}
