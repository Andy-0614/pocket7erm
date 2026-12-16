// rust 1.96 + serde 1.0 + toml 1.2
// 設定檔：讀、寫、檢查。檔案不存在時自動建立一份預設值。

use std::collections::HashSet;
use std::env;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::state::UserEntry;

/// Default forwarding port. 8080 is one of the most commonly taken ports, so use a rare one.
/// 預設轉發端口。8080 是最常被占用的埠之一，改用冷門埠，第一次啟動才不會撞。
pub const DEFAULT_LISTEN_PORT: u16 = 18080;

/// 設定檔內容。每個欄位都有預設值，檔案裡可以只寫想改的欄位。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
	/// 介面語言：auto（跟系統）、zh-tw、en
	pub language: String,
	/// 轉發器監聽的端口（只綁 127.0.0.1）
	pub listen_port: u16,
	/// 終端機用的 shell，留空就自動選
	pub shell: String,
	/// 上次選的使用者，程式會自動更新
	pub current_user: String,
	/// 指令紀錄保留幾天，0 代表不保留
	pub history_days: u32,
	/// 檔案傳輸資料夾，手機只能碰這一個資料夾。留空用預設的「下載/pocket7erm」
	pub transfer_dir: String,
	/// 使用者清單
	pub users: Vec<UserEntry>,
}

impl Default for Config {
	fn default() -> Config {
		// 預設只有一個使用者：目前登入這台電腦的帳號
		let first_user: String = crate::core::platform::default_user();
		Config {
			language: "auto".to_string(),
			listen_port: DEFAULT_LISTEN_PORT,
			shell: String::new(),
			history_days: crate::core::history::DEFAULT_DAYS,
			transfer_dir: String::new(),
			current_user: first_user.clone(),
			users: vec![UserEntry {
				name: first_user,
				target_port: 3000,
			}],
		}
	}
}

#[derive(Debug, PartialEq, Eq)]
pub enum ConfigError {
	Io(String),
	Parse(String),
	Invalid(String),
}

impl fmt::Display for ConfigError {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		match self {
			ConfigError::Io(message) => write!(f, "cannot read or write config: {message}"),
			ConfigError::Parse(message) => write!(f, "config format error: {message}"),
			ConfigError::Invalid(message) => write!(f, "invalid config value: {message}"),
		}
	}
}

impl std::error::Error for ConfigError {}

impl Config {
	/// 檢查設定值。有問題就回報原因，不讓程式帶著壞設定啟動。
	pub fn validate(&self) -> Result<(), ConfigError> {
		if self.listen_port == 0 {
			return Err(ConfigError::Invalid(
				"listen_port must not be 0".to_string(),
			));
		}
		if self.history_days > crate::core::history::MAX_DAYS {
			return Err(ConfigError::Invalid(
				"history_days must be 365 or less".to_string(),
			));
		}
		if self.users.is_empty() {
			return Err(ConfigError::Invalid(
				"users needs at least one entry".to_string(),
			));
		}
		let mut seen: HashSet<&str> = HashSet::new();
		for user in &self.users {
			if user.name.trim().is_empty() {
				return Err(ConfigError::Invalid(
					"user name must not be empty".to_string(),
				));
			}
			if user.target_port == 0 {
				return Err(ConfigError::Invalid(format!(
					"target_port of {} must not be 0",
					user.name
				)));
			}
			if user.target_port == self.listen_port {
				return Err(ConfigError::Invalid(format!(
					"target_port of {} equals listen_port, it would forward to itself",
					user.name
				)));
			}
			if !seen.insert(user.name.as_str()) {
				return Err(ConfigError::Invalid(format!(
					"duplicate user name: {}",
					user.name
				)));
			}
		}
		Ok(())
	}
}

/// Per-user config folder for this app: %APPDATA% on Windows, ~/Library/Application Support on
/// macOS, $XDG_CONFIG_HOME or ~/.config on Linux. Pure function so it can be tested.
/// 這個 App 的使用者設定資料夾：Windows 是 %APPDATA%，macOS 是 ~/Library/Application Support，
/// Linux 是 $XDG_CONFIG_HOME 或 ~/.config。寫成純函式方便測試。
fn user_config_dir(
	windows: bool,
	mac: bool,
	appdata: Option<String>,
	xdg: Option<String>,
	home: Option<String>,
) -> Option<PathBuf> {
	let base: PathBuf = if windows {
		PathBuf::from(appdata.filter(|value| !value.is_empty())?)
	} else if mac {
		PathBuf::from(home.filter(|value| !value.is_empty())?).join("Library/Application Support")
	} else if let Some(dir) = xdg.filter(|value| !value.is_empty()) {
		PathBuf::from(dir)
	} else {
		PathBuf::from(home.filter(|value| !value.is_empty())?).join(".config")
	};
	Some(base.join("pocket7erm"))
}

/// Config file location. A config.toml next to the executable wins (portable use and older
/// installs). Otherwise it lives in the per-user config folder, because an installed app
/// (for example the MSI under Program Files) cannot write next to its own executable.
/// The current folder is not used, because it is not fixed when the app starts at login.
/// 設定檔位置。執行檔旁邊已有 config.toml 就用它（可攜使用與舊安裝）；否則放在使用者設定資料夾，
/// 因為裝好的程式（例如 MSI 裝在 Program Files）不能寫入自己執行檔旁邊。不用目前工作目錄，因為開機自啟時不固定。
pub fn default_path() -> PathBuf {
	let beside_exe: Option<PathBuf> = env::current_exe()
		.ok()
		.and_then(|exe| exe.parent().map(|dir| dir.join("config.toml")));
	if let Some(path) = &beside_exe
		&& path.exists()
	{
		return path.clone();
	}
	let user_dir: Option<PathBuf> = user_config_dir(
		cfg!(windows),
		cfg!(target_os = "macos"),
		env::var("APPDATA").ok(),
		env::var("XDG_CONFIG_HOME").ok(),
		env::var("HOME").ok(),
	);
	if let Some(dir) = user_dir
		&& fs::create_dir_all(&dir).is_ok()
	{
		return dir.join("config.toml");
	}
	beside_exe.unwrap_or_else(|| PathBuf::from("config.toml"))
}

/// 第一次啟動時寫出去的設定檔，內容就是 config.example.toml（附註解，給人看得懂）。
const DEFAULT_TEMPLATE: &str = include_str!("../../config.example.toml");

/// 範本裡的 "me" 換成這台電腦目前的使用者名稱（toml 字串要跳脫反斜線與引號）。
fn default_text() -> String {
	let user: String = crate::core::platform::default_user();
	DEFAULT_TEMPLATE.replace("\"me\"", &quote_toml(&user))
}

/// 讀設定檔。檔案不存在就寫入附註解的預設檔。回傳 (設定, 是否為第一次啟動)。
pub fn load(path: &Path) -> Result<(Config, bool), ConfigError> {
	if !path.exists() {
		let text: String = default_text();
		fs::write(path, &text).map_err(|error| ConfigError::Io(error.to_string()))?;
		restrict_to_owner(path);
		let config: Config =
			toml::from_str(&text).map_err(|error| ConfigError::Parse(error.to_string()))?;
		return Ok((config, true));
	}
	let text: String =
		fs::read_to_string(path).map_err(|error| ConfigError::Io(error.to_string()))?;
	let config: Config =
		toml::from_str(&text).map_err(|error| ConfigError::Parse(error.to_string()))?;
	config.validate()?;
	Ok((config, false))
}

/// 記住選的使用者，下次啟動接著用。只改這一行，不動註解與其他內容。
pub fn save_current_user(path: &Path, name: &str) -> Result<(), ConfigError> {
	write_top_level_string(path, "current_user", name)
}

/// 只留下這台電腦真實存在的帳號。清單變空就放回預設帳號。
/// 回傳 (新清單, 新的目前使用者, 有沒有改動)。
pub fn keep_real_users(
	users: &[UserEntry],
	current: &str,
	real: &[String],
	fallback: &UserEntry,
) -> (Vec<UserEntry>, String, bool) {
	let mut kept: Vec<UserEntry> = Vec::new();
	for user in users {
		if real.iter().any(|name| name == &user.name) {
			kept.push(user.clone());
		}
	}
	if kept.is_empty() {
		kept.push(fallback.clone());
	}
	let current_ok: bool = kept.iter().any(|user| user.name == current);
	let new_current: String = if current_ok {
		current.to_string()
	} else {
		kept[0].name.clone()
	};
	let changed: bool = kept.len() != users.len() || new_current != current;
	(kept, new_current, changed)
}

/// 改一個最上層的數字欄位（例如 history_days），不動註解與其他內容。
pub fn save_number(path: &Path, key: &str, value: u32) -> Result<(), ConfigError> {
	let text: String =
		fs::read_to_string(path).map_err(|error| ConfigError::Io(error.to_string()))?;
	let updated: String = set_top_level_value(&text, key, &value.to_string());
	fs::write(path, updated).map_err(|error| ConfigError::Io(error.to_string()))?;
	restrict_to_owner(path);
	Ok(())
}

/// 改一個最上層的字串欄位（例如 language），不動註解與其他內容。
pub fn save_string(path: &Path, key: &str, value: &str) -> Result<(), ConfigError> {
	write_top_level_string(path, key, value)
}

/// 把使用者清單寫回設定檔。第一個 [[users]] 之前的內容（含註解）原封不動，後面整段重寫。
pub fn save_users(path: &Path, users: &[UserEntry]) -> Result<(), ConfigError> {
	let text: String =
		fs::read_to_string(path).map_err(|error| ConfigError::Io(error.to_string()))?;
	let updated: String = set_users_in_text(&text, users);
	fs::write(path, updated).map_err(|error| ConfigError::Io(error.to_string()))
}

fn set_users_in_text(text: &str, users: &[UserEntry]) -> String {
	let mut head: Vec<&str> = Vec::new();
	for line in text.lines() {
		if line.trim() == "[[users]]" {
			break;
		}
		head.push(line);
	}
	while head.last().is_some_and(|line| line.trim().is_empty()) {
		head.pop();
	}
	let mut output: String = head.join("\n");
	for user in users {
		output.push_str(&format!(
			"\n\n[[users]]\nname = {}\ntarget_port = {}",
			quote_toml(&user.name),
			user.target_port
		));
	}
	output.push('\n');
	output
}

/// 轉成 TOML 的字串字面值（加引號、跳脫反斜線與引號）。
fn quote_toml(value: &str) -> String {
	let escaped: String = value.replace('\\', "\\\\").replace('"', "\\\"");
	format!("\"{escaped}\"")
}

fn write_top_level_string(path: &Path, key: &str, value: &str) -> Result<(), ConfigError> {
	let text: String =
		fs::read_to_string(path).map_err(|error| ConfigError::Io(error.to_string()))?;
	let updated: String = set_top_level_string(&text, key, value);
	fs::write(path, updated).map_err(|error| ConfigError::Io(error.to_string()))?;
	restrict_to_owner(path);
	Ok(())
}

/// 設定檔裡有 token，Linux 與 macOS 只留給擁有者讀寫（0600）。Windows 靠使用者資料夾本身的權限。
fn restrict_to_owner(path: &Path) {
	#[cfg(unix)]
	{
		use std::os::unix::fs::PermissionsExt;
		let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
	}
	#[cfg(not(unix))]
	{
		let _ = path;
	}
}

/// 在設定檔文字裡改一個最上層的字串欄位。
fn set_top_level_string(text: &str, key: &str, value: &str) -> String {
	set_top_level_value(text, key, &quote_toml(value))
}

/// 在設定檔文字裡改一個最上層的欄位（value_text 是已經排好的 TOML 值）。
/// 只看第一個 [表格] 之前的行，找不到就插在表格之前。
/// 這樣使用者寫的註解與 [[users]] 都原封不動。
fn set_top_level_value(text: &str, key: &str, value_text: &str) -> String {
	let new_line: String = format!("{key} = {value_text}");
	let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
	let mut insert_at: usize = lines.len();
	for index in 0..lines.len() {
		let trimmed: &str = lines[index].trim_start();
		if trimmed.starts_with('[') {
			insert_at = index;
			break;
		}
		let is_target: bool = match trimmed.strip_prefix(key) {
			Some(rest) => rest.trim_start().starts_with('='),
			None => false,
		};
		if is_target {
			lines[index] = new_line;
			return lines.join("\n") + "\n";
		}
	}
	lines.insert(insert_at, new_line);
	lines.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
	#[test]
	fn config_folder_follows_each_platform() {
		let some = |text: &str| Some(text.to_string());
		assert_eq!(
			user_config_dir(
				true,
				false,
				some("C:\\Users\\a\\AppData\\Roaming"),
				None,
				None
			),
			Some(PathBuf::from("C:\\Users\\a\\AppData\\Roaming").join("pocket7erm"))
		);
		assert_eq!(
			user_config_dir(false, true, None, None, some("/Users/a")),
			Some(PathBuf::from(
				"/Users/a/Library/Application Support/pocket7erm"
			))
		);
		assert_eq!(
			user_config_dir(false, false, None, some("/x"), some("/home/a")),
			Some(PathBuf::from("/x/pocket7erm"))
		);
		assert_eq!(
			user_config_dir(false, false, None, None, some("/home/a")),
			Some(PathBuf::from("/home/a/.config/pocket7erm"))
		);
		assert_eq!(user_config_dir(true, false, None, None, None), None);
	}

	use super::*;

	fn temp_file(name: &str) -> PathBuf {
		let dir = env::temp_dir().join(format!("pocket7erm_test_{}_{}", name, std::process::id()));
		fs::create_dir_all(&dir).unwrap();
		dir.join("config.toml")
	}

	#[test]
	fn default_config_is_valid() {
		assert_eq!(Config::default().validate(), Ok(()));
	}

	#[test]
	fn partial_file_uses_defaults_for_missing_fields() {
		let config: Config = toml::from_str("listen_port = 9000").unwrap();
		assert_eq!(config.listen_port, 9000);
	}

	#[test]
	fn duplicate_user_name_is_invalid() {
		let mut config = Config::default();
		config.users.push(UserEntry {
			name: config.users[0].name.clone(),
			target_port: 3003,
		});
		assert!(matches!(config.validate(), Err(ConfigError::Invalid(_))));
	}

	#[test]
	fn target_port_equal_to_listen_port_is_invalid() {
		let mut config = Config::default();
		config.users[0].target_port = config.listen_port;
		assert!(matches!(config.validate(), Err(ConfigError::Invalid(_))));
	}

	#[test]
	fn template_matches_default_config() {
		let parsed: Config = toml::from_str(&default_text()).unwrap();
		assert_eq!(parsed, Config::default());
	}

	#[test]
	fn load_creates_commented_default_file_and_reports_first_run() {
		let path = temp_file("missing");
		let _ = fs::remove_file(&path);
		let (config, first_run) = load(&path).unwrap();
		assert!(first_run);
		assert_eq!(config, Config::default());
		assert!(fs::read_to_string(&path).unwrap().contains("# pocket7erm"));
		let (_, second_run) = load(&path).unwrap();
		assert!(!second_run);
	}

	#[test]
	fn save_current_user_keeps_comments_and_users() {
		let path = temp_file("save_user");
		let _ = fs::remove_file(&path);
		load(&path).unwrap();
		save_current_user(&path, "someone").unwrap();
		let text = fs::read_to_string(&path).unwrap();
		assert!(text.contains("# pocket7erm"));
		assert!(text.contains("[[users]]"));
		let (config, _) = load(&path).unwrap();
		assert_eq!(config.current_user, "someone");
		assert_eq!(config.users.len(), 1);
	}

	#[test]
	fn save_users_rewrites_only_the_users_part() {
		let path = temp_file("save_users");
		let _ = fs::remove_file(&path);
		load(&path).unwrap();
		let users = vec![
			UserEntry {
				name: "zed".to_string(),
				target_port: 4001,
			},
			UserEntry {
				name: "q\"uote".to_string(),
				target_port: 4002,
			},
			UserEntry {
				name: "carol".to_string(),
				target_port: 4003,
			},
		];
		save_users(&path, &users).unwrap();
		let text = fs::read_to_string(&path).unwrap();
		assert!(text.contains("# pocket7erm"));
		assert!(!text.contains("name = \"alice\""));
		let (config, _) = load(&path).unwrap();
		assert_eq!(config.users, users);
	}

	#[test]
	fn save_string_round_trip() {
		let path = temp_file("save_flags");
		let _ = fs::remove_file(&path);
		load(&path).unwrap();
		save_string(&path, "language", "zh-tw").unwrap();
		let (config, _) = load(&path).unwrap();
		assert_eq!(config.language, "zh-tw");
		assert_eq!(config.users.len(), 1);
	}

	#[test]
	fn set_top_level_string_replaces_existing_line() {
		let text = "# note\ncurrent_user = \"a\"\nlisten_port = 1\n[[users]]\nname = \"x\"\n";
		let updated = set_top_level_string(text, "current_user", "b");
		assert!(updated.contains("current_user = \"b\""));
		assert!(updated.contains("# note"));
		assert!(updated.contains("name = \"x\""));
	}

	#[test]
	fn set_top_level_string_inserts_before_first_table_when_missing() {
		let text = "listen_port = 1\n\n[[users]]\nname = \"x\"\n";
		let updated = set_top_level_string(text, "language", "abc");
		let token_at = updated.find("language").unwrap();
		let table_at = updated.find("[[users]]").unwrap();
		assert!(token_at < table_at);
	}

	#[test]
	fn set_top_level_string_ignores_same_key_inside_tables_and_escapes() {
		let text = "[[users]]\ncurrent_user = \"inside\"\n";
		let updated = set_top_level_string(text, "current_user", "a\"b");
		assert!(updated.contains("current_user = \"inside\""));
		assert!(updated.contains("current_user = \"a\\\"b\""));
	}

	#[test]
	fn broken_toml_is_parse_error() {
		let path = temp_file("broken");
		fs::write(&path, "listen_port = [").unwrap();
		assert!(matches!(load(&path), Err(ConfigError::Parse(_))));
	}

	#[test]
	fn keep_real_users_drops_fake_accounts() {
		let users = vec![
			UserEntry {
				name: "alice".to_string(),
				target_port: 3001,
			},
			UserEntry {
				name: "andy".to_string(),
				target_port: 3005,
			},
		];
		let real = vec!["andy".to_string()];
		let fallback = UserEntry {
			name: "andy".to_string(),
			target_port: 3000,
		};
		let (kept, current, changed) = keep_real_users(&users, "alice", &real, &fallback);
		assert_eq!(kept.len(), 1);
		assert_eq!(kept[0].target_port, 3005);
		assert_eq!(current, "andy");
		assert!(changed);
	}

	#[test]
	fn keep_real_users_falls_back_when_none_real() {
		let users = vec![UserEntry {
			name: "bob".to_string(),
			target_port: 3002,
		}];
		let fallback = UserEntry {
			name: "andy".to_string(),
			target_port: 3000,
		};
		let (kept, current, _) = keep_real_users(&users, "bob", &["andy".to_string()], &fallback);
		assert_eq!(kept, vec![fallback]);
		assert_eq!(current, "andy");
	}

	#[test]
	fn keep_real_users_unchanged_when_all_real() {
		let users = vec![UserEntry {
			name: "andy".to_string(),
			target_port: 3000,
		}];
		let fallback = users[0].clone();
		let (_, _, changed) = keep_real_users(&users, "andy", &["andy".to_string()], &fallback);
		assert!(!changed);
	}
}
