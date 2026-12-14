// rust 1.96 + tauri 2 + axum 0.8 + tokio 1.54
// App 的組裝：讀設定、建立共用狀態、註冊畫面指令、啟動系統匣與背景服務。

mod core;
mod remote;
mod ui;

// 讓各模組可以用 crate::state、crate::config 這類短路徑
use crate::core::{autostart, config, forwarder, i18n, pairing, platform, state, terminal};
use crate::ui::{commands, tray};

use std::path::PathBuf;

use tauri::{Manager, WindowEvent};
use tracing::{error, info};

use crate::commands::AppCtx;
use crate::config::Config;
use crate::i18n::Lang;
use crate::state::AppState;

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
			commands::set_allow_lan,
			commands::set_terminal_enabled,
			commands::set_autostart,
			commands::set_language,
			commands::open_config_file,
			commands::pairing_info,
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
			commands::apply_remote(&handle);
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
