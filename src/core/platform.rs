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

/// Show a file or folder in the system file manager, selected: File Explorer, Finder, or the folder
/// in the default file manager on Linux. Not through a shell, so no console window flashes.
/// 在系統的檔案管理員顯示檔案或資料夾並選取它：檔案總管、Finder，Linux 則開啟所在資料夾。
/// 不經過 shell，所以不會閃出黑視窗。
pub fn reveal(path: &Path) {
	let mut command: Command;
	if cfg!(windows) {
		command = Command::new("explorer.exe");
		command.arg(format!("/select,{}", path.display()));
	} else if cfg!(target_os = "macos") {
		command = Command::new("open");
		command.arg("-R").arg(path);
	} else {
		command = Command::new("xdg-open");
		command.arg(path.parent().unwrap_or(path));
	}
	if let Err(error) = command.spawn() {
		tracing::warn!("cannot show {}: {error}", path.display());
	}
}

/// Home folder of `user` from the text of /etc/passwd (field 6). Pure so it can be tested.
/// 從 /etc/passwd 的文字找 `user` 的家目錄（第 6 欄）。寫成純函式方便測試。
pub fn home_from_passwd(passwd: &str, user: &str) -> Option<String> {
	for line in passwd.lines() {
		let fields: Vec<&str> = line.split(':').collect();
		if fields.len() >= 6 && fields[0] == user && !fields[5].is_empty() {
			return Some(fields[5].to_string());
		}
	}
	None
}

/// Set HOME at startup when it is missing (service, cron, bare environment), so the shell opens in
/// the user's own home and not in /root. Linux and macOS only. Call before any thread starts.
/// 啟動時 HOME 沒設（服務、排程、乾淨環境）就補上，shell 才會開在使用者自己的家目錄而不是 /root。
/// 只在 Linux 與 macOS 做。必須在任何執行緒啟動前呼叫。
pub fn ensure_home() {
	if cfg!(windows) {
		return;
	}
	let has_home: bool = std::env::var("HOME").is_ok_and(|value| !value.is_empty());
	if has_home {
		return;
	}
	let user: String = std::env::var("USER")
		.or_else(|_| std::env::var("LOGNAME"))
		.unwrap_or_default();
	if user.is_empty() {
		return;
	}
	let from_passwd: Option<String> = std::fs::read_to_string("/etc/passwd")
		.ok()
		.and_then(|text| home_from_passwd(&text, &user));
	let fallback: String = if user == "root" {
		"/root".to_string()
	} else if cfg!(target_os = "macos") {
		format!("/Users/{user}")
	} else {
		format!("/home/{user}")
	};
	let home: String = from_passwd.unwrap_or(fallback);
	// SAFETY: called at the very start of run(), before any other thread exists.
	// 安全：在 run() 最開頭呼叫，這時還沒有其他執行緒。
	unsafe {
		std::env::set_var("HOME", &home);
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
	fn home_comes_from_passwd_field_six() {
		let passwd =
			"root:x:0:0:root:/root:/bin/bash\nandy:x:1000:1000:Andy:/home/andy:/bin/bash\n";
		assert_eq!(
			home_from_passwd(passwd, "andy"),
			Some("/home/andy".to_string())
		);
		assert_eq!(home_from_passwd(passwd, "nobody"), None);
	}

	#[test]
	fn user_list_has_no_empty_current() {
		let list = build_user_list("", &["root"], &[]);
		assert_eq!(list, vec!["root"]);
	}
}
