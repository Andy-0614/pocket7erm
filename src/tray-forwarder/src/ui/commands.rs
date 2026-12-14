// rust 1.96 + tauri 2
// 視窗畫面呼叫的所有指令，加上啟動各項服務的函數。
// 指令失敗時回傳「錯誤代碼」字串，畫面依代碼顯示對應語系的文字。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use serde::Serialize;
use tauri::async_runtime::JoinHandle;
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager, State};
use tracing::{info, warn};

use crate::config::{self, Config, ConfigError};
use crate::i18n::Lang;
use crate::pairing::{self, Address};
use crate::remote::{self, WebContext, WebSettings};
use crate::state::{SharedState, UserEntry};
use crate::terminal::{self, Session};
use crate::{autostart, forwarder, platform, tray};

/// 整個 App 共用的資料，Tauri 管理它，指令用 State 取得。
pub struct AppCtx {
	pub state: SharedState,
	pub config: Mutex<Config>,
	pub config_path: PathBuf,
	/// 設定檔讀不進來的原因。有值時用預設值開起來，但不啟動服務、不存檔
	pub config_error: Option<String>,
	pub first_run: bool,
	pub lang: Mutex<Lang>,
	/// 執行中才有的錯誤，例如端口被占用
	pub error: Mutex<Option<String>>,
	pub remote: Mutex<Option<JoinHandle<()>>>,
	pub terminals: Mutex<HashMap<u32, Session>>,
	pub next_terminal: AtomicU32,
}

/// 鎖被其他執行緒 panic 弄壞時，資料本身還是好的，照樣取出來用。
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
	mutex
		.lock()
		.unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl AppCtx {
	pub fn new(
		state: SharedState,
		config: Config,
		config_path: PathBuf,
		config_error: Option<String>,
		first_run: bool,
		lang: Lang,
	) -> AppCtx {
		AppCtx {
			state,
			config: Mutex::new(config),
			config_path,
			config_error,
			first_run,
			lang: Mutex::new(lang),
			error: Mutex::new(None),
			remote: Mutex::new(None),
			terminals: Mutex::new(HashMap::new()),
			next_terminal: AtomicU32::new(1),
		}
	}

	/// 把設定寫回檔案。設定檔壞掉時不寫，避免蓋掉使用者還沒修好的檔案。
	fn persist<F>(&self, write: F) -> Result<(), String>
	where
		F: FnOnce(&std::path::Path) -> Result<(), ConfigError>,
	{
		if self.config_error.is_some() {
			return Err("config_broken".to_string());
		}
		write(&self.config_path).map_err(|error| {
			warn!("{error}");
			"save_failed".to_string()
		})
	}
}

/// 畫面需要的全部資料。每次狀態改變就整份送出去。
#[derive(Clone, Serialize)]
pub struct AppView {
	pub enabled: bool,
	pub current_user: String,
	pub users: Vec<UserEntry>,
	pub listen_port: u16,
	pub allow_lan: bool,
	pub terminal_enabled: bool,
	pub autostart: bool,
	pub language: String,
	pub config_path: String,
	pub first_run: bool,
	pub error: Option<String>,
}

pub fn build_view(ctx: &AppCtx) -> AppView {
	let snapshot = ctx.state.snapshot();
	let config: Config = lock(&ctx.config).clone();
	let runtime_error: Option<String> = lock(&ctx.error).clone();
	AppView {
		enabled: snapshot.enabled,
		current_user: snapshot.current_user,
		users: snapshot.users,
		listen_port: config.listen_port,
		allow_lan: config.allow_lan,
		terminal_enabled: config.terminal_enabled,
		autostart: autostart::is_enabled(),
		language: config.language,
		config_path: ctx.config_path.display().to_string(),
		first_run: ctx.first_run,
		error: ctx.config_error.clone().or(runtime_error),
	}
}

pub fn emit_view(app: &AppHandle) {
	let ctx = app.state::<AppCtx>();
	let _ = app.emit("view-changed", build_view(&ctx));
}

/// 記錄執行中的錯誤並通知畫面。
pub fn set_error(app: &AppHandle, message: String) {
	let ctx = app.state::<AppCtx>();
	*lock(&ctx.error) = Some(message);
	emit_view(app);
}

// ---------- 啟動服務 ----------

/// 啟動轉發器。設定檔壞掉時不啟動。
pub fn start_forwarder(app: &AppHandle) {
	let ctx = app.state::<AppCtx>();
	if ctx.config_error.is_some() {
		return;
	}
	let (port, lan): (u16, bool) = {
		let config = lock(&ctx.config);
		(config.listen_port, config.listen_lan)
	};
	let lang: Lang = *lock(&ctx.lang);
	let state: SharedState = Arc::clone(&ctx.state);
	let app_handle: AppHandle = app.clone();
	tauri::async_runtime::spawn(async move {
		match forwarder::bind(port, lan).await {
			Ok(listener) => {
				info!("forwarder listening on port {port} (LAN: {lan})");
				forwarder::serve(listener, state).await;
			}
			Err(error) => set_error(&app_handle, lang.err_forward_port(port, &error.to_string())),
		}
	});
}

/// 依目前設定啟動、重啟或停止「手機連線」服務。
pub fn apply_remote(app: &AppHandle) {
	let ctx = app.state::<AppCtx>();
	if let Some(old) = lock(&ctx.remote).take() {
		old.abort();
	}
	if ctx.config_error.is_some() {
		return;
	}
	let config: Config = lock(&ctx.config).clone();
	if !config.allow_lan {
		return;
	}
	let settings = WebSettings {
		allowed_logins: config.allowed_logins.clone(),
		terminal_enabled: config.terminal_enabled,
		shell: config.shell.clone(),
		allow_lan: true,
		lan_token: config.lan_token.clone(),
	};
	let context = WebContext {
		state: Arc::clone(&ctx.state),
		settings: Arc::new(settings),
	};
	let lang: Lang = *lock(&ctx.lang);
	let port: u16 = config.control_port;
	let app_handle: AppHandle = app.clone();
	let handle = tauri::async_runtime::spawn(async move {
		let listener = match remote::bind(port, true).await {
			Ok(listener) => listener,
			Err(error) => {
				set_error(&app_handle, lang.err_remote_port(port, &error.to_string()));
				return;
			}
		};
		info!("phone access listening on port {port}");
		if let Err(error) = remote::serve(listener, context).await {
			warn!("phone access stopped: {error}");
		}
	});
	*lock(&ctx.remote) = Some(handle);
}

/// 狀態一變就存檔、重畫系統匣、通知畫面。
pub fn start_watcher(app: &AppHandle) {
	let ctx = app.state::<AppCtx>();
	let mut receiver = ctx.state.subscribe();
	let mut previous = ctx.state.snapshot();
	let can_save: bool = ctx.config_error.is_none();
	let path: PathBuf = ctx.config_path.clone();
	let app_handle: AppHandle = app.clone();
	tauri::async_runtime::spawn(async move {
		while receiver.changed().await.is_ok() {
			let snapshot = receiver.borrow_and_update().clone();
			if can_save {
				if snapshot.users != previous.users
					&& let Err(error) = config::save_users(&path, &snapshot.users)
				{
					warn!("{error}");
				}
				if snapshot.current_user != previous.current_user
					&& let Err(error) = config::save_current_user(&path, &snapshot.current_user)
				{
					warn!("{error}");
				}
			}
			previous = snapshot;
			tray::refresh(&app_handle);
			emit_view(&app_handle);
		}
	});
}

// ---------- 畫面呼叫的指令：狀態 ----------

#[tauri::command]
pub fn get_view(ctx: State<'_, AppCtx>) -> AppView {
	build_view(&ctx)
}

#[tauri::command]
pub fn set_enabled(ctx: State<'_, AppCtx>, enabled: bool) -> AppView {
	ctx.state.set_enabled(enabled);
	build_view(&ctx)
}

#[tauri::command]
pub fn select_user(ctx: State<'_, AppCtx>, name: String) -> Result<AppView, String> {
	ctx.state
		.select_user(&name)
		.map_err(|error| error.code().to_string())?;
	Ok(build_view(&ctx))
}

/// 可以加進清單的使用者：這台電腦真實存在的帳號。
#[tauri::command]
pub fn list_system_users() -> Vec<String> {
	platform::system_users()
}

#[tauri::command]
pub fn add_user(ctx: State<'_, AppCtx>, name: String, target_port: u32) -> Result<AppView, String> {
	let is_real: bool = platform::system_users()
		.iter()
		.any(|item| item == name.trim());
	if !is_real {
		return Err("not_system_user".to_string());
	}
	let port: u16 = u16::try_from(target_port).map_err(|_| "bad_port".to_string())?;
	let reserved: Vec<u16> = {
		let config = lock(&ctx.config);
		vec![config.listen_port, config.control_port]
	};
	let entry = UserEntry {
		name,
		target_port: port,
	};
	ctx.state
		.add_user(entry, &reserved)
		.map_err(|error| error.code().to_string())?;
	Ok(build_view(&ctx))
}

#[tauri::command]
pub fn remove_user(ctx: State<'_, AppCtx>, name: String) -> Result<AppView, String> {
	ctx.state
		.remove_user(&name)
		.map_err(|error| error.code().to_string())?;
	Ok(build_view(&ctx))
}

// ---------- 畫面呼叫的指令：設定 ----------

/// 允許或停止手機連線。第一次開啟會自動產生 token。
#[tauri::command]
pub fn set_allow_lan(
	app: AppHandle,
	ctx: State<'_, AppCtx>,
	enabled: bool,
) -> Result<AppView, String> {
	let needs_token: bool = enabled && lock(&ctx.config).lan_token.trim().is_empty();
	if needs_token {
		let token: String = config::generate_token().map_err(|_| "save_failed".to_string())?;
		ctx.persist(|path| config::save_string(path, "lan_token", &token))?;
		lock(&ctx.config).lan_token = token;
	}
	ctx.persist(|path| config::save_bool(path, "allow_lan", enabled))?;
	lock(&ctx.config).allow_lan = enabled;
	apply_remote(&app);
	Ok(build_view(&ctx))
}

/// 允許或禁止手機使用這台電腦的終端機。
#[tauri::command]
pub fn set_terminal_enabled(
	app: AppHandle,
	ctx: State<'_, AppCtx>,
	enabled: bool,
) -> Result<AppView, String> {
	ctx.persist(|path| config::save_bool(path, "terminal_enabled", enabled))?;
	lock(&ctx.config).terminal_enabled = enabled;
	apply_remote(&app);
	Ok(build_view(&ctx))
}

#[tauri::command]
pub fn set_autostart(ctx: State<'_, AppCtx>, enabled: bool) -> Result<AppView, String> {
	autostart::set_enabled(enabled).map_err(|error| {
		warn!("{error}");
		"autostart_failed".to_string()
	})?;
	Ok(build_view(&ctx))
}

/// 切換介面語言。系統匣的文字跟著換。
#[tauri::command]
pub fn set_language(
	app: AppHandle,
	ctx: State<'_, AppCtx>,
	code: String,
) -> Result<AppView, String> {
	let normalized: String = code.trim().to_ascii_lowercase();
	if normalized != "auto" && normalized != "zh-tw" && normalized != "en" {
		return Err("bad_language".to_string());
	}
	ctx.persist(|path| config::save_string(path, "language", &normalized))?;
	lock(&ctx.config).language = normalized.clone();
	*lock(&ctx.lang) = Lang::resolve(&normalized);
	tray::refresh(&app);
	Ok(build_view(&ctx))
}

#[tauri::command]
pub fn open_config_file(ctx: State<'_, AppCtx>) {
	platform::open_file(&ctx.config_path);
}

// ---------- 畫面呼叫的指令：手機配對 ----------

#[derive(Serialize)]
pub struct Pairing {
	pub addresses: Vec<AddressWithQr>,
}

#[derive(Serialize)]
pub struct AddressWithQr {
	#[serde(flatten)]
	pub address: Address,
	pub svg: String,
}

/// 手機配對資料：每個可連的位址與它的 QR Code。沒有開啟手機連線時回傳錯誤代碼。
#[tauri::command]
pub fn pairing_info(ctx: State<'_, AppCtx>) -> Result<Pairing, String> {
	let (allow, port, token): (bool, u16, String) = {
		let config = lock(&ctx.config);
		(
			config.allow_lan,
			config.control_port,
			config.lan_token.clone(),
		)
	};
	if !allow {
		return Err("phone_access_off".to_string());
	}
	let mut addresses: Vec<AddressWithQr> = Vec::new();
	for address in pairing::addresses(port, &token) {
		let svg: String = pairing::qr_svg(&address.url)?;
		addresses.push(AddressWithQr { address, svg });
	}
	Ok(Pairing { addresses })
}

// ---------- 畫面呼叫的指令：終端機 ----------

/// 開一個終端機。shell 印出的內容從 on_data 一塊一塊送給畫面；送出空的一塊代表 shell 結束了。
#[tauri::command]
pub fn terminal_open(
	ctx: State<'_, AppCtx>,
	cols: u16,
	rows: u16,
	on_data: Channel<Vec<u8>>,
) -> Result<u32, String> {
	let shell: String = terminal::pick_shell(&lock(&ctx.config).shell);
	let (session, mut output) = Session::spawn(&shell, cols.clamp(1, 500), rows.clamp(1, 500))?;
	let id: u32 = ctx.next_terminal.fetch_add(1, Ordering::Relaxed);
	lock(&ctx.terminals).insert(id, session);
	tauri::async_runtime::spawn(async move {
		while let Some(bytes) = output.recv().await {
			if on_data.send(bytes).is_err() {
				return;
			}
		}
		let _ = on_data.send(Vec::new());
	});
	Ok(id)
}

#[tauri::command]
pub fn terminal_write(ctx: State<'_, AppCtx>, id: u32, data: String) -> Result<(), String> {
	let mut terminals = lock(&ctx.terminals);
	let session = terminals
		.get_mut(&id)
		.ok_or_else(|| "no_terminal".to_string())?;
	session
		.write_input(data.as_bytes())
		.map_err(|error| error.to_string())
}

#[tauri::command]
pub fn terminal_resize(
	ctx: State<'_, AppCtx>,
	id: u32,
	cols: u16,
	rows: u16,
) -> Result<(), String> {
	let terminals = lock(&ctx.terminals);
	let session = terminals
		.get(&id)
		.ok_or_else(|| "no_terminal".to_string())?;
	session.resize(cols.clamp(1, 500), rows.clamp(1, 500))
}

/// 關閉終端機。session 被丟掉時，shell 子程序一併結束。
#[tauri::command]
pub fn terminal_close(ctx: State<'_, AppCtx>, id: u32) {
	lock(&ctx.terminals).remove(&id);
}
