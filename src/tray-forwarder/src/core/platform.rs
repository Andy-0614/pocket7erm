// rust 1.96
// 和作業系統互動的小工具：用系統預設程式開檔案。不經過 shell，Windows 也不會閃黑視窗。

use std::path::Path;
use std::process::Command;

/// 用系統慣用的文字編輯器開檔案（Windows 用記事本、macOS 用預設文字編輯、Linux 用預設程式）。
pub fn open_file(path: &Path) {
	let mut command: Command;
	if cfg!(windows) {
		command = Command::new("notepad.exe");
		command.arg(path);
		#[cfg(windows)]
		{
			use std::os::windows::process::CommandExt;
			const CREATE_NO_WINDOW: u32 = 0x0800_0000;
			// 記事本是視窗程式，不需要 console；旗標只是保險，不影響記事本自己的視窗
			command.creation_flags(CREATE_NO_WINDOW);
		}
	} else if cfg!(target_os = "macos") {
		command = Command::new("open");
		command.arg("-t").arg(path);
	} else {
		command = Command::new("xdg-open");
		command.arg(path);
	}
	if let Err(error) = command.spawn() {
		tracing::warn!("cannot open {}: {error}", path.display());
	}
}

/// 用系統預設瀏覽器開網址。只給程式自己產生的 http://127.0.0.1 網址用，不經過 shell。
pub fn open_url(url: &str) {
	if !url.starts_with("http://127.0.0.1:") {
		return;
	}
	let mut command: Command;
	if cfg!(windows) {
		// explorer.exe 遇到帶 ? 的網址會改開「文件」資料夾，改用系統的網址處理程式
		command = Command::new("rundll32.exe");
		command.arg("url.dll,FileProtocolHandler").arg(url);
	} else if cfg!(target_os = "macos") {
		command = Command::new("open");
		command.arg(url);
	} else {
		command = Command::new("xdg-open");
		command.arg(url);
	}
	if let Err(error) = command.spawn() {
		tracing::warn!("cannot open url: {error}");
	}
}

/// 目前登入這台電腦的帳號名稱。
pub fn current_user() -> String {
	std::env::var("USERNAME")
		.or_else(|_| std::env::var("USER"))
		.unwrap_or_default()
}

/// 這台電腦上真實存在的使用者帳號：目前登入者排第一，再來是系統管理帳號（Windows 的
/// Administrator、macOS 的 admin 與 root、Linux 的 root），最後是其他帳號。
pub fn system_users() -> Vec<String> {
	let current: String = std::env::var("USERNAME")
		.or_else(|_| std::env::var("USER"))
		.unwrap_or_default();
	let (home_root, admins): (&str, &[&str]) = if cfg!(windows) {
		("C:\\Users", &["Administrator"])
	} else if cfg!(target_os = "macos") {
		("/Users", &["admin", "root"])
	} else {
		("/home", &["root"])
	};
	let mut folders: Vec<String> = Vec::new();
	if let Ok(entries) = std::fs::read_dir(home_root) {
		for entry in entries.flatten() {
			let is_dir: bool = entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false);
			if is_dir {
				folders.push(entry.file_name().to_string_lossy().to_string());
			}
		}
	}
	build_user_list(&current, admins, &folders)
}

/// 預設使用者：清單第一個（目前登入的帳號），查不到就用 "user"。
pub fn default_user() -> String {
	system_users()
		.into_iter()
		.next()
		.unwrap_or_else(|| "user".to_string())
}

/// 把目前使用者、管理帳號與家目錄資料夾名稱整理成清單，去掉系統內建的假帳號與重複。
pub fn build_user_list(current: &str, admins: &[&str], folders: &[String]) -> Vec<String> {
	const SKIP: [&str; 8] = [
		"public",
		"default",
		"default user",
		"all users",
		"shared",
		"guest",
		"defaultuser0",
		"wsiaccount",
	];
	let mut result: Vec<String> = Vec::new();
	let mut push = |name: &str| {
		let lower: String = name.to_lowercase();
		let hidden: bool =
			name.is_empty() || name.starts_with('.') || SKIP.contains(&lower.as_str());
		let exists: bool = result.iter().any(|item| item.to_lowercase() == lower);
		if !hidden && !exists {
			result.push(name.to_string());
		}
	};
	push(current);
	for admin in admins {
		push(admin);
	}
	let mut sorted: Vec<&String> = folders.iter().collect();
	sorted.sort_by_key(|name| name.to_lowercase());
	for folder in sorted {
		push(folder);
	}
	result
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn user_list_puts_current_first_and_filters_fake_accounts() {
		let folders: Vec<String> = [
			"Public",
			"bob",
			"Default",
			"ANDY",
			"All Users",
			".localized",
		]
		.iter()
		.map(|item| item.to_string())
		.collect();
		let list = build_user_list("andy", &["Administrator"], &folders);
		assert_eq!(list, vec!["andy", "Administrator", "bob"]);
	}

	#[test]
	fn user_list_has_no_empty_current() {
		let list = build_user_list("", &["root"], &[]);
		assert_eq!(list, vec!["root"]);
	}
}
