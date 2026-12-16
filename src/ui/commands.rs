// rust 1.96 + tauri 2
// 視窗畫面呼叫的所有指令，加上啟動各項服務的函數。
// 指令失敗時回傳「錯誤代碼」字串，畫面依代碼顯示對應語系的文字。

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager, State};
use tracing::{info, warn};

use crate::config::{self, Config, ConfigError};
use crate::hub::Hub;
use crate::i18n::Lang;
use crate::state::{SharedState, UserEntry};
use crate::terminal;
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
	/// True while the error is "forwarding port cannot be opened", so the window offers a port box.
	/// 錯誤是「轉發端口開不了」時為 true，視窗才會在橫幅給改埠輸入框
	pub port_busy: Mutex<bool>,
	/// Shared shells, one per user. 共用的 shell，每個使用者一個
	pub hub: Arc<Hub>,
	/// 轉發器的工作，換綁定位址時要重啟
	pub forwarder: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
	/// Running remote page, None while off (always off at launch). 執行中的遠端頁面，關閉時為 None（啟動時一律關閉）
	pub remote: Mutex<Option<RemoteRun>>,
}

/// A running remote page: its task and what the window shows.
/// 一個執行中的遠端頁面：背景工作與視窗要顯示的資料。
pub struct RemoteRun {
	task: tauri::async_runtime::JoinHandle<()>,
	url: String,
	qr_svg: String,
	/// True when we turned Tailscale on, so we turn it off again. 是我們開的 Tailscale，關閉時才一起關
	started_tailscale: bool,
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
			port_busy: Mutex::new(false),
			hub: Arc::new(Hub::new()),
			forwarder: Mutex::new(None),
			remote: Mutex::new(None),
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

/// Folder that holds the command logs, next to the config file. 放指令紀錄的資料夾，在設定檔旁邊
fn history_dir(ctx: &AppCtx) -> PathBuf {
	ctx.config_path
		.parent()
		.map(|dir| dir.join("history"))
		.unwrap_or_else(|| PathBuf::from("history"))
}

fn now_seconds() -> i64 {
	std::time::SystemTime::now()
		.duration_since(std::time::UNIX_EPOCH)
		.map(|elapsed| elapsed.as_secs() as i64)
		.unwrap_or(0)
}

/// Build the shell launch for `user`, with command history if the setting allows it.
/// 組出 `user` 的 shell 啟動方式；設定允許時附上指令紀錄。
fn launch_with_history(ctx: &AppCtx, shell: &str, user: &str) -> Result<terminal::Launch, String> {
	let days: u32 = lock(&ctx.config).history_days;
	let files = crate::history::prepare(&history_dir(ctx), user, days, now_seconds());
	// Scripts for `uuu` and `ddd` live next to the config file. 給 `uuu` 與 `ddd` 的腳本放在設定檔旁邊。
	let bin_dir: PathBuf = ctx
		.config_path
		.parent()
		.map(|dir| dir.join("bin"))
		.unwrap_or_else(|| PathBuf::from("bin"));
	Ok(
		terminal::launch_for(shell, user, &platform::current_user(), cfg!(windows))?
			.with_history(files.as_ref())
			.with_transfer(crate::transfer::Hook::new(&bin_dir)),
	)
}

/// 本機這個端口有沒有程式在聽。連得上就是有，localhost 沒人聽時會立刻被拒絕。
fn is_listening(port: Option<u16>) -> bool {
	let Some(port) = port else {
		return false;
	};
	let address = std::net::SocketAddr::from(([127, 0, 0, 1], port));
	std::net::TcpStream::connect_timeout(&address, std::time::Duration::from_millis(200)).is_ok()
}

/// 畫面需要的全部資料。每次狀態改變就整份送出去。
#[derive(Clone, Serialize)]
pub struct AppView {
	pub enabled: bool,
	pub current_user: String,
	pub users: Vec<UserEntry>,
	pub listen_port: u16,
	pub autostart: bool,
	/// 指令紀錄保留天數，0 代表不保留
	pub history_days: u32,
	pub language: String,
	pub config_path: String,
	pub first_run: bool,
	/// 選中使用者的目標端口現在有沒有程式在監聽
	pub target_listening: bool,
	pub error: Option<String>,
	/// The error is a busy forwarding port: the window shows a box to pick another. 錯誤是轉發端口被占用：視窗顯示改埠輸入框
	pub port_busy: bool,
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
	let enabled: bool = snapshot.enabled;
	AppView {
		enabled,
		current_user: snapshot.current_user,
		users: snapshot.users,
		listen_port: config.listen_port,
		autostart: autostart::is_enabled(),
		history_days: config.history_days,
		language: config.language,
		config_path: ctx.config_path.display().to_string(),
		first_run: ctx.first_run,
		target_listening: is_listening(target_port),
		error: ctx.config_error.clone().or(runtime_error),
		port_busy: *lock(&ctx.port_busy),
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
	// A restart starts clean: an old port error must not linger. 重啟就是重來，舊的端口錯誤不能留著
	*lock(&ctx.error) = None;
	*lock(&ctx.port_busy) = false;
	let port: u16 = lock(&ctx.config).listen_port;
	let lang: Lang = *lock(&ctx.lang);
	let state: SharedState = Arc::clone(&ctx.state);
	let app_handle: AppHandle = app.clone();
	let handle = tauri::async_runtime::spawn(async move {
		match forwarder::bind(port).await {
			Ok(listener) => {
				info!("forwarder listening on port {port}");
				forwarder::serve(listener, state).await;
			}
			Err(error) => {
				*lock(&app_handle.state::<AppCtx>().port_busy) = true;
				set_error(&app_handle, lang.err_forward_port(port, &error.to_string()));
			}
		}
	});
	*lock(&ctx.forwarder) = Some(handle);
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

#[tauri::command]
pub fn set_autostart(ctx: State<'_, AppCtx>, enabled: bool) -> Result<AppView, String> {
	autostart::set_enabled(enabled).map_err(|error| {
		warn!("{error}");
		"autostart_failed".to_string()
	})?;
	Ok(build_view(&ctx))
}

/// Change the forwarding port: check it, save it, rebind at once without a restart.
/// 改轉發端口：檢查、存檔、立刻重新綁定，不用重啟。
#[tauri::command]
pub fn set_listen_port(
	app: AppHandle,
	ctx: State<'_, AppCtx>,
	port: u32,
) -> Result<AppView, String> {
	let new_port: u16 = u16::try_from(port)
		.ok()
		.filter(|value| *value != 0)
		.ok_or_else(|| "bad_port".to_string())?;
	let same_as_target: bool = ctx
		.state
		.snapshot()
		.users
		.iter()
		.any(|user| user.target_port == new_port);
	if same_as_target {
		return Err("reserved_port".to_string());
	}
	let unchanged: bool = lock(&ctx.config).listen_port == new_port;
	// Probe first so a taken port never reaches the config file. The running forwarder holds
	// only the old port, so the probe is fair unless the port did not change.
	// 先試綁，被占用的端口不會寫進設定檔。執行中的轉發器只占舊端口，所以只有沒換端口時才跳過試綁。
	if !unchanged && std::net::TcpListener::bind(("127.0.0.1", new_port)).is_err() {
		return Err("port_in_use".to_string());
	}
	ctx.persist(|path| config::save_number(path, "listen_port", u32::from(new_port)))?;
	lock(&ctx.config).listen_port = new_port;
	start_forwarder(&app);
	tray::refresh(&app);
	Ok(build_view(&ctx))
}

/// How many days to remember typed commands. Shells opened afterwards use it; expired commands are dropped then.
/// 指令紀錄保留幾天。之後新開的 shell 才套用，過期的指令那時才清掉。
#[tauri::command]
pub fn set_history_days(ctx: State<'_, AppCtx>, days: u32) -> Result<AppView, String> {
	if days > crate::history::MAX_DAYS {
		return Err("bad_history_days".to_string());
	}
	ctx.persist(|path| config::save_number(path, "history_days", days))?;
	lock(&ctx.config).history_days = days;
	if days == 0 {
		// Forget everything on disk right away. 立刻把磁碟上的紀錄全忘掉
		for user in ctx.state.snapshot().users {
			crate::history::prepare(&history_dir(&ctx), &user.name, 0, now_seconds());
		}
	}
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

/// Open (or re-attach to) the shell of `user`. Output, including history, streams to on_data; an empty chunk means the shell ended.
/// 開啟（或接回）`user` 的 shell。輸出含歷史從 on_data 送給畫面；空的一塊代表 shell 結束。
#[tauri::command]
pub fn terminal_open(
	ctx: State<'_, AppCtx>,
	user: String,
	cols: u16,
	rows: u16,
	on_data: Channel<Vec<u8>>,
	on_transfer: Channel<String>,
) -> Result<u32, String> {
	let shell: String = terminal::pick_shell(&lock(&ctx.config).shell);
	let launch = launch_with_history(&ctx, &shell, &user)?;
	let shared = ctx.hub.open(&user, &launch, cols, rows)?;
	let (history, mut receiver) = shared.attach();
	if !history.is_empty() && on_data.send(history).is_err() {
		return Ok(shared.id);
	}
	let id: u32 = shared.id;
	// Offers made by `uuu` and `ddd`, only when they were typed in this window.
	// `uuu` 與 `ddd` 產生的邀請，只有在這個視窗輸入的才收。
	let mut offers = shared.offers();
	tauri::async_runtime::spawn(async move {
		while let Ok(offered) = offers.recv().await {
			if offered.source == crate::hub::Source::Desktop
				&& on_transfer.send(offered.json).is_err()
			{
				return;
			}
		}
	});
	tauri::async_runtime::spawn(async move {
		loop {
			match receiver.recv().await {
				Ok(bytes) => {
					let ended = bytes.is_empty();
					if on_data.send(bytes).is_err() || ended {
						return;
					}
				}
				Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
				Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
			}
		}
	});
	Ok(id)
}

/// Do a `uuu` or `ddd` in this window: `uuu` opens File Explorer to pick files and copies them into the
/// shell's folder, `ddd` shows the item in File Explorer. Needs the token from the offer, never a path.
/// 在這個視窗執行 `uuu` 或 `ddd`：`uuu` 開檔案總管選檔案並複製進 shell 所在的資料夾，`ddd` 在檔案總管顯示該項目。
/// 要用邀請裡的 token，不接受路徑。
#[tauri::command]
pub async fn transfer_run(
	ctx: State<'_, AppCtx>,
	token: String,
) -> Result<serde_json::Value, String> {
	use crate::transfer::{Request, copy_into};
	let request = ctx
		.hub
		.transfers
		.get(&token)
		.ok_or_else(|| "expired".to_string())?;
	match request {
		Request::Upload { dir } => {
			let picked = rfd::AsyncFileDialog::new().pick_files().await;
			let Some(files) = picked else {
				return Ok(serde_json::json!({ "saved": [] }));
			};
			let sources: Vec<PathBuf> =
				files.iter().map(|file| file.path().to_path_buf()).collect();
			tauri::async_runtime::spawn_blocking(move || {
				let mut saved: Vec<String> = Vec::new();
				for source in sources {
					saved.push(copy_into(&dir, &source).map_err(|error| error.code().to_string())?);
				}
				Ok(serde_json::json!({ "saved": saved }))
			})
			.await
			.map_err(|error| error.to_string())?
		}
		Request::Download { items } => {
			if let Some(first) = items.first() {
				platform::reveal(first);
			}
			Ok(serde_json::json!({ "shown": true }))
		}
	}
}

#[tauri::command]
pub fn terminal_write(ctx: State<'_, AppCtx>, id: u32, data: String) -> Result<(), String> {
	let shell = ctx.hub.by_id(id).ok_or_else(|| "no_terminal".to_string())?;
	shell.write_input(data.as_bytes(), crate::hub::Source::Desktop)
}

#[tauri::command]
pub fn terminal_resize(
	ctx: State<'_, AppCtx>,
	id: u32,
	cols: u16,
	rows: u16,
) -> Result<(), String> {
	let shell = ctx.hub.by_id(id).ok_or_else(|| "no_terminal".to_string())?;
	shell.resize(cols, rows)
}

/// Close the user's shell. The child process ends with it.
/// 關閉該使用者的 shell，子程序一併結束。
#[tauri::command]
pub fn terminal_close(ctx: State<'_, AppCtx>, user: String) {
	ctx.hub.close_user(&user);
}

// ---------- Remote access via Tailscale 經 Tailscale 的遠端連線 ----------

/// What the window shows for the remote row. 視窗「遠端」列要顯示的資料
#[derive(Serialize)]
pub struct RemoteView {
	/// Tailscale CLI found on this PC. 這台電腦找得到 Tailscale
	pub installed: bool,
	pub running: bool,
	pub url: String,
	pub qr_svg: String,
}

#[tauri::command]
pub fn remote_status(ctx: State<'_, AppCtx>) -> RemoteView {
	let remote = lock(&ctx.remote);
	RemoteView {
		installed: crate::tailscale::find_cli().is_some(),
		running: remote.is_some(),
		url: remote
			.as_ref()
			.map(|run| run.url.clone())
			.unwrap_or_default(),
		qr_svg: remote
			.as_ref()
			.map(|run| run.qr_svg.clone())
			.unwrap_or_default(),
	}
}

/// Turn the remote page on or off. Errors are stable codes the window translates.
/// 開關遠端頁面。錯誤是固定代碼，由視窗翻成對應語系。
/// Runs on a background thread: Tailscale commands can take many seconds and must never freeze the window.
/// 放在背景執行緒：Tailscale 指令可能要好幾秒，不能讓視窗卡住。
#[tauri::command]
pub async fn remote_set(app: AppHandle, enabled: bool) -> Result<RemoteView, String> {
	tauri::async_runtime::spawn_blocking(move || {
		let ctx = app.state::<AppCtx>();
		if enabled {
			remote_start(&ctx)?;
		} else {
			remote_stop(&ctx);
		}
		Ok(remote_status(ctx))
	})
	.await
	.map_err(|error| error.to_string())?
}

fn remote_start(ctx: &AppCtx) -> Result<(), String> {
	if lock(&ctx.remote).is_some() {
		return Ok(());
	}
	let cli = crate::tailscale::find_cli().ok_or_else(|| "tailscale_missing".to_string())?;
	// Start Tailscale if it is off, and remember it so we only turn off what we turned on.
	// Tailscale 沒開就幫忙開，並記住，之後只關自己開的。
	use crate::tailscale::{Plan, plan_for};
	let mut started_tailscale: bool = false;
	match plan_for(&crate::tailscale::backend_state(&cli)) {
		Plan::Ready => {}
		Plan::NeedsLogin => return Err("tailscale_needs_login".to_string()),
		Plan::TurnOn => {
			crate::tailscale::up(&cli)?;
			started_tailscale = true;
		}
		// Stuck starting usually means the tray app was closed: start it, then wait.
		// 一直在啟動，通常是系統匣程式被關掉了：幫忙啟動，再等。
		Plan::Wait => crate::tailscale::launch_tray_app(&cli),
	}
	if !crate::tailscale::wait_running(&cli, 15) {
		if started_tailscale {
			let _ = crate::tailscale::down(&cli);
		}
		return Err("tailscale_starting".to_string());
	}
	let identity = crate::tailscale::identity(&cli)?;
	let owner = crate::remote_auth::hash_owner(&identity.login)?;
	let shell: String = terminal::pick_shell(&lock(&ctx.config).shell);
	let user: String = platform::default_user();
	let launch = launch_with_history(ctx, &shell, &user)?;
	let remote_ctx = Arc::new(crate::ui::remote::RemoteCtx {
		hub: Arc::clone(&ctx.hub),
		owner,
		host: identity.dns_name.clone(),
		user,
		launch,
	});
	// Port 0: the system picks a free port, and it only listens on 127.0.0.1.
	// 埠號 0：由系統挑空的埠，且只聽 127.0.0.1。
	let listener = tauri::async_runtime::block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
		.map_err(|error| error.to_string())?;
	let port: u16 = listener
		.local_addr()
		.map_err(|error| error.to_string())?
		.port();
	crate::tailscale::serve_on(&cli, port)?;
	let app = crate::ui::remote::router(remote_ctx);
	let task = tauri::async_runtime::spawn(async move {
		if let Err(error) = axum::serve(listener, app).await {
			warn!("remote server stopped: {error}");
		}
	});
	let url = format!(
		"https://{}:{}/",
		identity.dns_name,
		crate::tailscale::HTTPS_PORT
	);
	let qr_svg = qr_svg(&url)?;
	*lock(&ctx.remote) = Some(RemoteRun {
		task,
		url,
		qr_svg,
		started_tailscale,
	});
	info!("remote access on");
	Ok(())
}

/// Stop the remote page and take it off the tailnet. Also called when the app quits.
/// 停止遠端頁面並從 tailnet 撤下。結束 App 時也會呼叫。
pub fn remote_stop(ctx: &AppCtx) {
	let run = lock(&ctx.remote).take();
	if let Some(run) = run {
		run.task.abort();
		if let Some(cli) = crate::tailscale::find_cli() {
			let _ = crate::tailscale::serve_off(&cli);
			if run.started_tailscale {
				let _ = crate::tailscale::down(&cli);
			}
		}
		info!("remote access off");
	}
}

fn qr_svg(url: &str) -> Result<String, String> {
	let code = qrcode::QrCode::new(url.as_bytes()).map_err(|error| error.to_string())?;
	Ok(code
		.render::<qrcode::render::svg::Color>()
		.min_dimensions(200, 200)
		.quiet_zone(true)
		.build())
}

/// Install Tailscale after the user pressed the button. Runs off the UI thread; it can take a minute.
/// 使用者按下按鈕後安裝 Tailscale。放在背景執行緒，可能要一分鐘。
#[tauri::command]
pub async fn remote_install(ctx: State<'_, AppCtx>) -> Result<RemoteView, String> {
	tauri::async_runtime::spawn_blocking(crate::tailscale::install_with_winget)
		.await
		.map_err(|error| error.to_string())??;
	Ok(remote_status(ctx))
}

/// Open the official Tailscale download page. 開 Tailscale 官方下載頁
#[tauri::command]
pub fn remote_open_download() {
	crate::tailscale::open_download_page();
}
