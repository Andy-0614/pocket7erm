// rust 1.96 + serde_json 1 + tailscale CLI
// Talk to the local Tailscale CLI: find it, read who owns this PC, turn HTTPS serving on or off.
// 呼叫本機的 Tailscale CLI：找到它、讀出這台電腦的擁有者、開關 HTTPS 轉送。

use std::path::PathBuf;
use std::process::Command;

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
		candidates.push(PathBuf::from(r"C:\Program Files (x86)\Tailscale\tailscale.exe"));
	} else {
		candidates.push(PathBuf::from("/usr/bin/tailscale"));
		candidates.push(PathBuf::from("/usr/local/bin/tailscale"));
		candidates.push(PathBuf::from("/Applications/Tailscale.app/Contents/MacOS/Tailscale"));
	}
	candidates.into_iter().find(|path| path.is_file())
}

fn run(cli: &PathBuf, args: &[&str]) -> Result<String, String> {
	let mut command = Command::new(cli);
	command.args(args);
	#[cfg(windows)]
	{
		use std::os::windows::process::CommandExt;
		// No black console window. 不要跳出黑色視窗
		command.creation_flags(0x0800_0000);
	}
	let output = command.output().map_err(|error| error.to_string())?;
	if !output.status.success() {
		return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
	}
	Ok(String::from_utf8_lossy(&output.stdout).to_string())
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
	let mut command: Command;
	if cfg!(windows) {
		command = Command::new("rundll32.exe");
		command.arg("url.dll,FileProtocolHandler").arg(DOWNLOAD_URL);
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
	run(cli, &["serve", "--bg", &https, &target]).map(|_| ())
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
