// rust 1.96 + tauri 2
// 視窗畫面呼叫的所有指令，加上啟動各項服務的函數。
// 指令失敗時回傳「錯誤代碼」字串，畫面依代碼顯示對應語系的文字。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager, State};
use tracing::{info, warn};

use crate::config::{self, Config, ConfigError};
use crate::i18n::Lang;
use crate::pairing;
use crate::state::{SharedState, UserEntry};
use crate::terminal::{self, Session};
use crate::web_terminal;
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
	pub terminals: Mutex<HashMap<u32, Session>>,
	/// 每個使用者端口上的網頁終端機服務（端口 -> 工作）
	pub web_servers: Mutex<HashMap<u16, tauri::async_runtime::JoinHandle<()>>>,
	/// 轉發器的工作，換綁定位址時要重啟
	pub forwarder: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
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
			terminals: Mutex::new(HashMap::new()),
			web_servers: Mutex::new(HashMap::new()),
			forwarder: Mutex::new(None),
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

/// 本機這個端口有沒有程式在聽。連得上就是有，localhost 沒人聽時會立刻被拒絕。
fn is_listening(port: Option<u16>) -> bool {
	let Some(port) = port else {
		return false;
	};
	let address = std::net::SocketAddr::from(([127, 0, 0, 1], port));
	std::net::TcpStream::connect_timeout(&address, std::time::Duration::from_millis(200)).is_ok()
}

#[derive(Clone, Serialize)]
pub struct RemoteLink {
	pub kind: String,
	pub adapter: String,
	pub url: String,
	pub svg: String,
}

/// 手機要連的網址（轉發端口加 token）與它的 QR Code。
fn remote_links(config: &Config) -> Vec<RemoteLink> {
	if !(config.allow_remote && config.web_terminal) || config.web_token.is_empty() {
		return Vec::new();
	}
	let mut links: Vec<RemoteLink> = Vec::new();
	for address in pairing::addresses(config.listen_port, &config.web_token) {
		if let Ok(svg) = pairing::qr_svg(&address.url) {
			links.push(RemoteLink {
				kind: address.kind,
				adapter: address.adapter,
				url: address.url,
				svg,
			});
		}
	}
	links
}

/// 畫面需要的全部資料。每次狀態改變就整份送出去。
#[derive(Clone, Serialize)]
pub struct AppView {
	pub enabled: bool,
	pub current_user: String,
	pub users: Vec<UserEntry>,
	pub listen_port: u16,
	pub autostart: bool,
	pub language: String,
	pub config_path: String,
	pub first_run: bool,
	/// 選中使用者的目標端口現在有沒有程式在監聽
	pub target_listening: bool,
	pub web_terminal: bool,
	/// 瀏覽器要開的網址（轉發端口加 token），關閉時是 None
	pub web_url: Option<String>,
	pub allow_remote: bool,
	/// 手機可以連的位址（開啟 allow_remote 才有），含 QR Code
	pub remote_links: Vec<RemoteLink>,
	pub error: Option<String>,
}

pub fn build_view(ctx: &AppCtx) -> AppView {
	let snapshot = ctx.state.snapshot();
	let target_port: Option<u16> = snapshot
		.users
		.iter()
		.find(|user| user.name == snapshot.current_user)
		.map(|user| user.target_port);
	let config: Config = lock(&ctx.config).clone();
	let runtime_error: Option<String> = lock(&ctx.error).clone();
	let links: Vec<RemoteLink> = remote_links(&config);
	AppView {
		enabled: snapshot.enabled,
		current_user: snapshot.current_user,
		users: snapshot.users,
		listen_port: config.listen_port,
		autostart: autostart::is_enabled(),
		language: config.language,
		config_path: ctx.config_path.display().to_string(),
		first_run: ctx.first_run,
		target_listening: is_listening(target_port),
		allow_remote: config.allow_remote,
		remote_links: links,
		web_terminal: config.web_terminal,
		web_url: if config.web_terminal && !config.web_token.is_empty() {
			Some(format!(
				"http://127.0.0.1:{}/?token={}",
				config.listen_port, config.web_token
			))
		} else {
			None
		},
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

/// 啟動（或重啟）轉發器。設定檔壞掉時不啟動。
pub fn start_forwarder(app: &AppHandle) {
	let ctx = app.state::<AppCtx>();
	if let Some(old) = lock(&ctx.forwarder).take() {
		old.abort();
	}
	if ctx.config_error.is_some() {
		return;
	}
	let (port, lan): (u16, bool) = {
		let config = lock(&ctx.config);
		(config.listen_port, config.allow_remote)
	};
	let lang: Lang = *lock(&ctx.lang);
	let state: SharedState = Arc::clone(&ctx.state);
	let app_handle: AppHandle = app.clone();
	let handle = tauri::async_runtime::spawn(async move {
		match forwarder::bind(port, lan).await {
			Ok(listener) => {
				info!("forwarder listening on port {port} (LAN: {lan})");
				forwarder::serve(listener, state).await;
			}
			Err(error) => set_error(&app_handle, lang.err_forward_port(port, &error.to_string())),
		}
	});
	*lock(&ctx.forwarder) = Some(handle);
}

/// 讓「每個使用者一個網頁終端機」的服務跟使用者清單與開關一致：
/// 多出來的停掉，缺的啟動。啟動時、使用者增減時、開關變動時都會呼叫。
pub fn sync_web_terminals(app: &AppHandle) {
	let ctx = app.state::<AppCtx>();
	let mut servers = lock(&ctx.web_servers);
	let config: Config = lock(&ctx.config).clone();
	let wanted: Vec<UserEntry> = if config.web_terminal && ctx.config_error.is_none() {
		ctx.state.snapshot().users
	} else {
		Vec::new()
	};
	let wanted_ports: Vec<u16> = wanted.iter().map(|user| user.target_port).collect();
	let stale: Vec<u16> = servers
		.keys()
		.copied()
		.filter(|port| !wanted_ports.contains(port))
		.collect();
	for port in stale {
		if let Some(handle) = servers.remove(&port) {
			handle.abort();
		}
	}
	let lang: Lang = *lock(&ctx.lang);
	for user in wanted {
		let port: u16 = user.target_port;
		if servers.contains_key(&port) {
			continue;
		}
		let context = web_terminal::WebTerminal {
			user: user.name.clone(),
			token: config.web_token.clone(),
			allowed_ports: vec![port, config.listen_port],
			shell: config.shell.clone(),
			allow_remote: config.allow_remote,
		};
		let app_handle: AppHandle = app.clone();
		let handle = tauri::async_runtime::spawn(async move {
			match web_terminal::bind(port).await {
				Ok(listener) => {
					info!("web terminal for {} on port {port}", context.user);
					if let Err(error) = web_terminal::serve(listener, context).await {
						warn!("web terminal on {port} stopped: {error}");
					}
				}
				Err(error) => set_error(&app_handle, lang.err_user_port(port, &error.to_string())),
			}
		});
		servers.insert(port, handle);
	}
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
			let users_changed: bool = snapshot.users != previous.users;
			previous = snapshot;
			if users_changed {
				sync_web_terminals(&app_handle);
			}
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
		vec![config.listen_port]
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

/// 開關網頁終端機。第一次開啟會自動產生 token。
#[tauri::command]
pub fn set_web_terminal(
	app: AppHandle,
	ctx: State<'_, AppCtx>,
	enabled: bool,
) -> Result<AppView, String> {
	if enabled && lock(&ctx.config).web_token.trim().is_empty() {
		let token: String = config::generate_token().map_err(|_| "save_failed".to_string())?;
		ctx.persist(|path| config::save_string(path, "web_token", &token))?;
		lock(&ctx.config).web_token = token;
	}
	ctx.persist(|path| config::save_bool(path, "web_terminal", enabled))?;
	lock(&ctx.config).web_terminal = enabled;
	sync_web_terminals(&app);
	Ok(build_view(&ctx))
}

/// 重新產生 token：舊連結立刻失效，網頁終端機服務重開。連結外流時用。
#[tauri::command]
pub fn regenerate_token(app: AppHandle, ctx: State<'_, AppCtx>) -> Result<AppView, String> {
	let token: String = config::generate_token().map_err(|_| "save_failed".to_string())?;
	ctx.persist(|path| config::save_string(path, "web_token", &token))?;
	lock(&ctx.config).web_token = token;
	// token 寫在每個服務的設定裡，全部停掉重開才會換新
	for (_, handle) in lock(&ctx.web_servers).drain() {
		handle.abort();
	}
	sync_web_terminals(&app);
	Ok(build_view(&ctx))
}

/// 允許或停止手機等其他裝置連進來。會重啟轉發器與終端機服務。
#[tauri::command]
pub fn set_allow_remote(
	app: AppHandle,
	ctx: State<'_, AppCtx>,
	enabled: bool,
) -> Result<AppView, String> {
	ctx.persist(|path| config::save_bool(path, "allow_remote", enabled))?;
	lock(&ctx.config).allow_remote = enabled;
	*lock(&ctx.error) = None;
	// Host 檢查規則變了，終端機服務全部停掉重開
	for (_, handle) in lock(&ctx.web_servers).drain() {
		handle.abort();
	}
	start_forwarder(&app);
	sync_web_terminals(&app);
	Ok(build_view(&ctx))
}

/// 用系統瀏覽器開網頁終端機網址。
#[tauri::command]
pub fn open_web_terminal(ctx: State<'_, AppCtx>) {
	if let Some(url) = build_view(&ctx).web_url {
		platform::open_url(&url);
	}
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
	// 終端機跟著「選中的使用者」走
	let target: String = ctx.state.snapshot().current_user;
	let launch = terminal::launch_for(&shell, &target, &platform::current_user(), cfg!(windows));
	let (session, mut output) = Session::spawn(&launch, cols.clamp(1, 500), rows.clamp(1, 500))?;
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
