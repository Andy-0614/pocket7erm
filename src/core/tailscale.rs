// rust 1.96 + serde_json 1 + tailscale CLI
// Talk to the local Tailscale CLI: find it, read who owns this PC, turn HTTPS serving on or off.
// 呼叫本機的 Tailscale CLI：找到它、讀出這台電腦的擁有者、開關 HTTPS 轉送。

use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

/// Public HTTPS port on the tailnet. 8443 so we never touch a serve the user set on 443.
/// tailnet 上對外的 HTTPS 埠。用 8443，不去動使用者自己設在 443 的 serve。
pub const HTTPS_PORT: u16 = 8443;

/// What we need to know about this PC's Tailscale.
/// 這台電腦的 Tailscale 資訊。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
	/// MagicDNS name without the trailing dot, e.g. `pc.tail1234.ts.net`
	/// MagicDNS 名稱，不含結尾的點
	pub dns_name: String,
	/// Login of the account that owns this PC. 擁有這台電腦的帳號
	pub login: String,
}

/// Find the tailscale executable, or None when it is not installed.
/// 找 tailscale 執行檔，沒安裝回傳 None。
pub fn find_cli() -> Option<PathBuf> {
	let mut candidates: Vec<PathBuf> = Vec::new();
	if cfg!(windows) {
		candidates.push(PathBuf::from(r"C:\Program Files\Tailscale\tailscale.exe"));
		candidates.push(PathBuf::from(
			r"C:\Program Files (x86)\Tailscale\tailscale.exe",
		));
	} else {
		candidates.push(PathBuf::from("/usr/bin/tailscale"));
		candidates.push(PathBuf::from("/usr/local/bin/tailscale"));
		candidates.push(PathBuf::from(
			"/Applications/Tailscale.app/Contents/MacOS/Tailscale",
		));
	}
	candidates.into_iter().find(|path| path.is_file())
}

/// How long any Tailscale command may run before we kill it. Some commands wait for a human.
/// Tailscale 指令最多跑多久，超過就砍掉。有些指令會停下來等人操作。
const COMMAND_TIMEOUT: Duration = Duration::from_secs(25);

fn read_all(pipe: Option<impl Read + Send + 'static>) -> thread::JoinHandle<String> {
	thread::spawn(move || {
		let mut text = String::new();
		if let Some(mut pipe) = pipe {
			let _ = pipe.read_to_string(&mut text);
		}
		text
	})
}

/// Run the CLI and return stdout + stderr. Killed after COMMAND_TIMEOUT: error `tailscale_timeout`.
/// 執行 CLI，回傳 stdout 加 stderr。超過逾時就砍掉，錯誤為 `tailscale_timeout`。
fn run(cli: &PathBuf, args: &[&str]) -> Result<String, String> {
	run_for(cli, args, COMMAND_TIMEOUT)
}

/// Same as `run` with your own time limit. 同 `run`，但自訂逾時。
fn run_for(cli: &PathBuf, args: &[&str], limit: Duration) -> Result<String, String> {
	let mut command = Command::new(cli);
	command
		.args(args)
		.stdin(Stdio::null())
		.stdout(Stdio::piped())
		.stderr(Stdio::piped());
	#[cfg(windows)]
	{
		use std::os::windows::process::CommandExt;
		// No black console window. 不要跳出黑色視窗
		command.creation_flags(0x0800_0000);
	}
	let mut child = command.spawn().map_err(|error| error.to_string())?;
	let out = read_all(child.stdout.take());
	let err = read_all(child.stderr.take());
	let deadline = Instant::now() + limit;
	let status = loop {
		match child.try_wait().map_err(|error| error.to_string())? {
			Some(status) => break Some(status),
			None if Instant::now() >= deadline => {
				let _ = child.kill();
				let _ = child.wait();
				break None;
			}
			None => thread::sleep(Duration::from_millis(100)),
		}
	};
	let stdout = out.join().unwrap_or_default();
	let mut text = stdout.clone();
	text.push_str(&err.join().unwrap_or_default());
	match status {
		// Success returns stdout only, so `status --json` stays valid JSON.
		// 成功只回傳 stdout，`status --json` 才不會混進其他文字。
		Some(status) if status.success() => Ok(stdout),
		Some(_) => Err(text.trim().to_string()),
		// A timed-out command may still have said why, e.g. the "enable Serve" page.
		// 逾時的指令可能已經說明原因，例如「請啟用 Serve」的網址。
		None => Err(format!("tailscale_timeout\n{text}")),
	}
}

/// The only page we ever open for installing. A fixed constant, never user input.
/// 安裝時唯一會開的頁面。固定常數，不接受使用者輸入。
pub const DOWNLOAD_URL: &str = "https://tailscale.com/download";

/// Install Tailscale with winget. Fixed arguments only. winget checks the package hash itself.
/// 用 winget 安裝 Tailscale。參數固定；套件雜湊由 winget 自己驗證。
/// Errors: `winget_missing`, `install_failed`.
pub fn install_with_winget() -> Result<(), String> {
	if !cfg!(windows) {
		return Err("winget_missing".to_string());
	}
	let mut command = Command::new("winget");
	command.args([
		"install",
		"--id",
		"Tailscale.Tailscale",
		"--exact",
		"--source",
		"winget",
		"--accept-package-agreements",
		"--accept-source-agreements",
	]);
	#[cfg(windows)]
	{
		use std::os::windows::process::CommandExt;
		command.creation_flags(0x0800_0000);
	}
	match command.status() {
		Ok(status) if status.success() => Ok(()),
		Ok(_) => Err("install_failed".to_string()),
		Err(_) => Err("winget_missing".to_string()),
	}
}

/// Open the official download page in the default browser. No shell involved.
/// 用預設瀏覽器開官方下載頁，不經過 shell。
pub fn open_download_page() {
	open_url(DOWNLOAD_URL);
}

/// Open one URL in the default browser. Callers pass only Tailscale links, never user input.
/// 用預設瀏覽器開一個網址。呼叫端只傳 Tailscale 的網址，不傳使用者輸入。
fn open_url(url: &str) {
	let mut command: Command;
	if cfg!(windows) {
		command = Command::new("rundll32.exe");
		command.arg("url.dll,FileProtocolHandler").arg(url);
		#[cfg(windows)]
		{
			use std::os::windows::process::CommandExt;
			command.creation_flags(0x0800_0000);
		}
	} else if cfg!(target_os = "macos") {
		command = Command::new("open");
		command.arg(DOWNLOAD_URL);
	} else {
		command = Command::new("xdg-open");
		command.arg(DOWNLOAD_URL);
	}
	let _ = command.spawn();
}

/// Parse `tailscale status --json`. Pure, so it can be tested without Tailscale.
/// 解析 `tailscale status --json`。純函數，不用裝 Tailscale 也能測。
pub fn parse_status(json: &str) -> Result<Identity, String> {
	let value: Value = serde_json::from_str(json).map_err(|error| error.to_string())?;
	if value["BackendState"].as_str() != Some("Running") {
		return Err("tailscale_not_running".to_string());
	}
	let dns_name = value["Self"]["DNSName"]
		.as_str()
		.unwrap_or("")
		.trim_end_matches('.')
		.to_string();
	let user_id = value["Self"]["UserID"].as_u64().unwrap_or(0).to_string();
	let login = value["User"][user_id.as_str()]["LoginName"]
		.as_str()
		.unwrap_or("")
		.to_string();
	if dns_name.is_empty() || login.is_empty() {
		return Err("tailscale_no_identity".to_string());
	}
	Ok(Identity { dns_name, login })
}

/// Backend state such as `Running`, `Stopped`, `NeedsLogin`. Empty when it cannot be read.
/// 後端狀態，例如 `Running`、`Stopped`、`NeedsLogin`。讀不到時回傳空字串。
pub fn backend_state(cli: &PathBuf) -> String {
	let Ok(json) = run(cli, &["status", "--json"]) else {
		return String::new();
	};
	parse_state(&json)
}

/// Pure part of `backend_state`, testable without Tailscale.
/// `backend_state` 的純函數部分，不用裝 Tailscale 也能測。
pub fn parse_state(json: &str) -> String {
	serde_json::from_str::<Value>(json)
		.ok()
		.and_then(|value| value["BackendState"].as_str().map(str::to_string))
		.unwrap_or_default()
}

/// Start the Tailscale tray app. On Windows the background service stays in `NoState` until this app runs,
/// and it is gone after the user closes it. A second copy exits by itself, so calling it twice is safe.
/// 啟動 Tailscale 的系統匣程式。Windows 上它沒在跑時，背景服務會一直停在 `NoState`；使用者關掉它就會這樣。
/// 重複啟動時第二份會自己結束，所以多叫一次也安全。
pub fn launch_tray_app(cli: &std::path::Path) {
	let mut command: Command;
	if cfg!(windows) {
		let Some(folder) = cli.parent() else {
			return;
		};
		command = Command::new(folder.join("tailscale-ipn.exe"));
		#[cfg(windows)]
		{
			use std::os::windows::process::CommandExt;
			command.creation_flags(0x0800_0000);
		}
	} else if cfg!(target_os = "macos") {
		command = Command::new("open");
		command.args(["-a", "Tailscale"]);
	} else {
		// Linux: tailscaled runs on its own. Linux 的 tailscaled 自己會跑
		return;
	}
	let _ = command
		.stdin(Stdio::null())
		.stdout(Stdio::null())
		.stderr(Stdio::null())
		.spawn();
}

/// Wait until Tailscale reports `Running`, up to `seconds`. True when it got there.
/// 等 Tailscale 回報 `Running`，最多等 `seconds` 秒。成功回傳 true。
pub fn wait_running(cli: &PathBuf, seconds: u64) -> bool {
	let deadline = Instant::now() + Duration::from_secs(seconds);
	loop {
		if backend_state(cli) == "Running" {
			return true;
		}
		if Instant::now() >= deadline {
			return false;
		}
		thread::sleep(Duration::from_millis(500));
	}
}

/// What `remote_start` should do for a backend state.
/// 依後端狀態，`remote_start` 該做什麼。
#[derive(Debug, PartialEq, Eq)]
pub enum Plan {
	/// Already running. 已在執行
	Ready,
	/// Stopped: turn it on ourselves. 已停止：我們幫忙開
	TurnOn,
	/// Signed out: the user must sign in. 已登出：要使用者登入
	NeedsLogin,
	/// Still starting (NoState, Starting, unknown): wait a little. 還在啟動：等一下
	Wait,
}

pub fn plan_for(state: &str) -> Plan {
	match state {
		"Running" => Plan::Ready,
		"Stopped" => Plan::TurnOn,
		"NeedsLogin" | "NeedsMachineAuth" => Plan::NeedsLogin,
		_ => Plan::Wait,
	}
}

/// Turn Tailscale on. Waits up to 20 s. If the account is signed out this fails with `tailscale_needs_login`.
/// 開啟 Tailscale，最多等 20 秒。帳號已登出時回傳 `tailscale_needs_login`。
pub fn up(cli: &PathBuf) -> Result<(), String> {
	run(cli, &["up", "--timeout=20s"]).map_err(|_| "tailscale_needs_login".to_string())?;
	Ok(())
}

/// Turn Tailscale off. The account stays signed in.
/// 關閉 Tailscale，帳號保持登入。
pub fn down(cli: &PathBuf) -> Result<(), String> {
	run(cli, &["down"]).map(|_| ())
}

/// Read this PC's Tailscale identity.
/// 讀取這台電腦的 Tailscale 身分。
pub fn identity(cli: &PathBuf) -> Result<Identity, String> {
	let json = run(cli, &["status", "--json"])?;
	parse_status(&json)
}

/// Serve `127.0.0.1:port` over HTTPS on the tailnet. Tailscale makes the certificate.
/// 把 `127.0.0.1:port` 用 HTTPS 轉送到 tailnet，憑證由 Tailscale 產生。
pub fn serve_on(cli: &PathBuf, port: u16) -> Result<(), String> {
	let https = format!("--https={HTTPS_PORT}");
	let target = format!("http://127.0.0.1:{port}");
	match run_for(
		cli,
		&["serve", "--bg", &https, &target],
		Duration::from_secs(8),
	) {
		Ok(_) => Ok(()),
		Err(text) => {
			// The tailnet has not enabled Serve/HTTPS yet: Tailscale prints a page to enable it, then waits.
			// tailnet 還沒啟用 Serve/HTTPS：Tailscale 會印出啟用網址然後等待。
			if let Some(url) = enable_url(&text) {
				open_url(&url);
				return Err("tailscale_serve_disabled".to_string());
			}
			if text.starts_with("tailscale_timeout") {
				return Err("tailscale_timeout".to_string());
			}
			Err("tailscale_serve_failed".to_string())
		}
	}
}

/// Find the enable-Serve page in the CLI output. Only an https://login.tailscale.com/ link is accepted.
/// 在 CLI 輸出裡找啟用 Serve 的網址，只接受 https://login.tailscale.com/ 開頭。
pub fn enable_url(text: &str) -> Option<String> {
	text.split_whitespace()
		.find(|word| word.starts_with("https://login.tailscale.com/"))
		.map(str::to_string)
}

/// Stop the HTTPS serve.
/// 停止 HTTPS 轉送。
pub fn serve_off(cli: &PathBuf) -> Result<(), String> {
	let https = format!("--https={HTTPS_PORT}");
	run(cli, &["serve", &https, "off"]).map(|_| ())
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn status_gives_name_and_owner() {
		let json = r#"{"BackendState":"Running","Self":{"DNSName":"pc.tail1234.ts.net.","UserID":42},
			"User":{"42":{"LoginName":"alice@example.com"}}}"#;
		let identity = parse_status(json).expect("parse");
		assert_eq!(identity.dns_name, "pc.tail1234.ts.net");
		assert_eq!(identity.login, "alice@example.com");
	}

	#[test]
	fn enable_url_only_accepts_tailscale_login_links() {
		let text = "Serve is not enabled.\nTo enable, visit:\n\n\thttps://login.tailscale.com/f/serve?node=abc\n";
		assert_eq!(
			enable_url(text),
			Some("https://login.tailscale.com/f/serve?node=abc".to_string())
		);
		assert_eq!(enable_url("visit https://evil.example/x"), None);
	}

	#[test]
	fn each_state_has_a_plan() {
		assert_eq!(plan_for("Running"), Plan::Ready);
		assert_eq!(plan_for("Stopped"), Plan::TurnOn);
		assert_eq!(plan_for("NeedsLogin"), Plan::NeedsLogin);
		assert_eq!(plan_for("NoState"), Plan::Wait);
		assert_eq!(plan_for(""), Plan::Wait);
	}

	#[test]
	fn state_is_read_or_empty() {
		assert_eq!(parse_state(r#"{"BackendState":"Stopped"}"#), "Stopped");
		assert_eq!(parse_state("nope"), "");
	}

	#[test]
	fn stopped_tailscale_is_an_error() {
		let json = r#"{"BackendState":"Stopped"}"#;
		assert_eq!(parse_status(json), Err("tailscale_not_running".to_string()));
		assert!(parse_status("not json").is_err());
	}
}
