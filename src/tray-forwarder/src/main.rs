// rust 1.96 + tray-icon 0.28 + tao 0.38 + axum 0.8 + tokio 1.54
// 進入點：把設定、共用狀態、轉發器、網頁、系統匣組起來。
// Windows 的 release 版不顯示黑色 console 視窗。
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod autostart;
mod config;
mod forwarder;
mod i18n;
mod state;
mod terminal;
mod tray;
mod web;

use std::path::PathBuf;
use std::sync::Arc;

use tao::event::{Event, StartCause};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tokio::runtime::Runtime;
use tracing::{error, info, warn};
use tray_icon::TrayIconEvent;
use tray_icon::menu::MenuEvent;

use crate::config::Config;
use crate::i18n::Lang;
use crate::state::{AppState, SharedState};
use crate::tray::{Action, TrayUi, UserEvent};
use crate::web::{WebContext, WebSettings};

fn main() {
	tracing_subscriber::fmt().with_target(false).init();

	let config_path: PathBuf = config::default_path();
	info!("config file: {}", config_path.display());

	// 設定壞了也要讓使用者看得到：用預設值把系統匣開起來，錯誤寫在圖示提示文字
	let (config, config_error): (Config, Option<String>) = match config::load(&config_path) {
		Ok(config) => (config, None),
		Err(error) => {
			error!("{error}");
			(Config::default(), Some(error.to_string()))
		}
	};

	// 語系：設定檔寫了就用，auto 就看系統。設定檔壞掉時用預設值（auto）
	let lang: Lang = Lang::resolve(&config.language);
	let config_error: Option<String> = config_error.map(|detail| lang.err_config(&detail));

	let state: SharedState = match AppState::new(config.users.clone(), &config.current_user) {
		Ok(state) => state,
		Err(error) => {
			error!("{error}");
			return;
		}
	};

	let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
	let proxy: EventLoopProxy<UserEvent> = event_loop.create_proxy();

	// 系統匣的點擊事件轉進事件迴圈，迴圈才會被喚醒
	let menu_proxy = proxy.clone();
	MenuEvent::set_event_handler(Some(Arc::new(move |event| {
		let _ = menu_proxy.send_event(UserEvent::Menu(event));
	})));
	let tray_proxy = proxy.clone();
	TrayIconEvent::set_event_handler(Some(move |event| {
		let _ = tray_proxy.send_event(UserEvent::Tray(event));
	}));

	let runtime: Runtime = match Runtime::new() {
		Ok(runtime) => runtime,
		Err(error) => {
			error!("cannot create tokio runtime: {error}");
			return;
		}
	};

	if config_error.is_none() {
		start_forwarder(&runtime, &state, &proxy, &config, lang);
		start_web(&runtime, &state, &proxy, &config, lang);
	}
	// 設定檔讀不進來時不能存檔，否則會用預設值蓋掉使用者寫壞的檔案
	let save_path: Option<PathBuf> = if config_error.is_none() {
		Some(config_path)
	} else {
		None
	};
	start_state_watcher(&runtime, &state, &proxy, config.clone(), save_path);

	let control_port: u16 = config.control_port;
	let allow_lan: bool = config.allow_lan;
	let mut tray_ui: Option<TrayUi> = None;
	let mut pending_error: Option<String> = config_error;

	event_loop.run(move |event, _target, control_flow| {
		*control_flow = ControlFlow::Wait;
		// runtime 要活到程式結束，放進閉包裡持有
		let _keep_runtime_alive: &Runtime = &runtime;

		match event {
			// 系統匣在事件迴圈開始時才建，macOS 要求如此，其他平台也可以
			Event::NewEvents(StartCause::Init) => {
				match TrayUi::new(&state.snapshot(), autostart::is_enabled(), lang, allow_lan) {
					Ok(ui) => {
						if let Some(message) = pending_error.take() {
							ui.show_error(&message);
						}
						tray_ui = Some(ui);
					}
					Err(message) => {
						error!("cannot create tray icon: {message}");
						*control_flow = ControlFlow::Exit;
					}
				}
			}
			Event::UserEvent(UserEvent::Menu(menu_event)) => {
				if let Some(ui) = &tray_ui
					&& let Some(action) = ui.action_for(&menu_event)
					&& handle_action(action, &state, ui, control_port)
				{
					*control_flow = ControlFlow::Exit;
				}
			}
			Event::UserEvent(UserEvent::Tray(tray_event)) => {
				if tray::is_left_click(&tray_event) {
					state.toggle();
				}
			}
			Event::UserEvent(UserEvent::StateChanged) => {
				if let Some(ui) = &tray_ui {
					ui.refresh(&state.snapshot());
				}
			}
			Event::UserEvent(UserEvent::Fatal(message)) => {
				error!("{message}");
				match &tray_ui {
					Some(ui) => ui.show_error(&message),
					None => pending_error = Some(message),
				}
			}
			_ => {}
		}
	});
}

/// 執行一個系統匣動作。回傳 true 表示要結束程式。
fn handle_action(action: Action, state: &SharedState, ui: &TrayUi, control_port: u16) -> bool {
	match action {
		Action::Toggle => {
			state.toggle();
		}
		Action::SelectUser(name) => {
			if let Err(error) = state.select_user(&name) {
				warn!("{error}");
			}
		}
		Action::OpenWeb => tray::open_in_browser(&format!("http://127.0.0.1:{control_port}")),
		Action::ShowLanQr => {
			tray::open_in_browser(&format!("http://127.0.0.1:{control_port}/qr?kind=lan"));
		}
		Action::ShowQr => tray::open_in_browser(&format!("http://127.0.0.1:{control_port}/qr")),
		Action::ToggleAutostart => {
			let target: bool = !autostart::is_enabled();
			if let Err(error) = autostart::set_enabled(target) {
				warn!("cannot change autostart: {error}");
			}
			// 以系統實際的結果為準，不是以我們以為的
			ui.set_autostart_checked(autostart::is_enabled());
		}
		Action::Quit => return true,
	}
	false
}

fn start_forwarder(
	runtime: &Runtime,
	state: &SharedState,
	proxy: &EventLoopProxy<UserEvent>,
	config: &Config,
	lang: Lang,
) {
	let port: u16 = config.listen_port;
	let lan: bool = config.listen_lan;
	let state: SharedState = Arc::clone(state);
	let proxy: EventLoopProxy<UserEvent> = proxy.clone();
	runtime.spawn(async move {
		match forwarder::bind(port, lan).await {
			Ok(listener) => {
				info!(
					"forwarder listening on {}:{port}",
					if lan { "0.0.0.0" } else { "127.0.0.1" }
				);
				forwarder::serve(listener, state).await;
			}
			Err(error) => {
				let message: String = lang.err_forward_port(port, &error.to_string());
				let _ = proxy.send_event(UserEvent::Fatal(message));
			}
		}
	});
}

fn start_web(
	runtime: &Runtime,
	state: &SharedState,
	proxy: &EventLoopProxy<UserEvent>,
	config: &Config,
	lang: Lang,
) {
	let settings = WebSettings {
		allowed_logins: config.allowed_logins.clone(),
		terminal_enabled: config.terminal_enabled,
		shell: config.shell.clone(),
		public_url: config.public_url.clone(),
		allow_lan: config.allow_lan,
		lan_token: config.lan_token.clone(),
		control_port: config.control_port,
	};
	let context = WebContext {
		state: Arc::clone(state),
		settings: Arc::new(settings),
	};
	let proxy: EventLoopProxy<UserEvent> = proxy.clone();
	let port: u16 = config.control_port;
	let lan: bool = config.allow_lan;
	runtime.spawn(async move {
		let listener = match web::bind(port, lan).await {
			Ok(listener) => listener,
			Err(error) => {
				let message: String = lang.err_control_port(port, &error.to_string());
				let _ = proxy.send_event(UserEvent::Fatal(message));
				return;
			}
		};
		info!("web console on port {port} (LAN access: {lan})");
		if let Err(error) = web::serve(listener, context).await {
			let message: String = lang.err_web_stopped(&error.to_string());
			let _ = proxy.send_event(UserEvent::Fatal(message));
		}
	});
}

/// 狀態一變就通知系統匣重畫，並把選的使用者存回設定檔，下次開機接著用。
fn start_state_watcher(
	runtime: &Runtime,
	state: &SharedState,
	proxy: &EventLoopProxy<UserEvent>,
	config: Config,
	save_path: Option<PathBuf>,
) {
	let mut receiver = state.subscribe();
	let proxy: EventLoopProxy<UserEvent> = proxy.clone();
	let mut saved_user: String = state.snapshot().current_user;
	runtime.spawn(async move {
		while receiver.changed().await.is_ok() {
			let snapshot = receiver.borrow_and_update().clone();
			let _ = proxy.send_event(UserEvent::StateChanged);
			let Some(path) = &save_path else {
				continue;
			};
			if snapshot.current_user != saved_user {
				let mut updated: Config = config.clone();
				updated.current_user = snapshot.current_user.clone();
				match config::save(path, &updated) {
					Ok(()) => saved_user = snapshot.current_user,
					Err(error) => warn!("{error}"),
				}
			}
		}
	});
}
