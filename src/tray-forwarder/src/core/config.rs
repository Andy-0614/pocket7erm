// rust 1.96 + serde 1.0 + toml 1.2
// 設定檔：讀、寫、檢查。檔案不存在時自動建立一份預設值。

use std::collections::HashSet;
use std::env;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::state::UserEntry;

/// 設定檔內容。每個欄位都有預設值，檔案裡可以只寫想改的欄位。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
	/// 介面語言：auto（跟系統）、zh-tw、en
	pub language: String,
	/// 轉發器監聽的端口（只綁 127.0.0.1）
	pub listen_port: u16,
	/// 手機 App 連線用的端口（開啟 allow_lan 後才會監聽）
	pub control_port: u16,
	/// 是否允許手機連線（綁 0.0.0.0，區網與 Tailscale 都連得到）。一律要帶 lan_token
	pub allow_lan: bool,
	/// 轉發器是否開放給區網（綁 0.0.0.0）。轉發端口沒有任何驗證，只在信任的網路開
	pub listen_lan: bool,
	/// 區網連線用的 token。allow_lan 開著而這裡是空的，啟動時自動產生並存回檔案
	pub lan_token: String,
	/// 終端機用的 shell，留空就自動選
	pub shell: String,
	/// 是否讓手機使用終端機。預設關閉，開了等於把這台電腦的指令權限給持有 token 的手機
	pub terminal_enabled: bool,
	/// 允許操作的 Tailscale 帳號（Tailscale-User-Login 標頭），例如 you@example.com
	pub allowed_logins: Vec<String>,
	/// 上次選的使用者，程式會自動更新
	pub current_user: String,
	/// 使用者清單
	pub users: Vec<UserEntry>,
}

impl Default for Config {
	fn default() -> Config {
		// 預設只有一個使用者：目前登入這台電腦的帳號
		let first_user: String = crate::core::platform::default_user();
		Config {
			language: "auto".to_string(),
			listen_port: 8080,
			control_port: 7777,
			allow_lan: false,
			listen_lan: false,
			lan_token: String::new(),
			shell: String::new(),
			terminal_enabled: false,
			allowed_logins: Vec::new(),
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
		if self.listen_port == 0 || self.control_port == 0 {
			return Err(ConfigError::Invalid("ports must not be 0".to_string()));
		}
		if self.listen_port == self.control_port {
			return Err(ConfigError::Invalid(
				"listen_port and control_port must differ".to_string(),
			));
		}
		if self.allow_lan && self.lan_token.trim().len() < 16 {
			return Err(ConfigError::Invalid(
				"lan_token must be at least 16 characters when allow_lan is on".to_string(),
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

/// 設定檔位置：環境變數 TRAY_FORWARDER_CONFIG，沒設就用執行檔旁邊的 config.toml。
/// 不用目前工作目錄，因為開機自啟時工作目錄不固定。
pub fn default_path() -> PathBuf {
	if let Ok(custom) = env::var("TRAY_FORWARDER_CONFIG") {
		return PathBuf::from(custom);
	}
	if let Ok(exe) = env::current_exe()
		&& let Some(dir) = exe.parent()
	{
		return dir.join("config.toml");
	}
	PathBuf::from("config.toml")
}

/// 產生隨機 token：24 個隨機位元組轉成 48 個十六進位字元。
pub fn generate_token() -> Result<String, ConfigError> {
	let mut bytes = [0u8; 24];
	getrandom::fill(&mut bytes).map_err(|error| ConfigError::Io(error.to_string()))?;
	let mut token = String::with_capacity(48);
	for byte in bytes {
		token.push_str(&format!("{byte:02x}"));
	}
	Ok(token)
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
		let config: Config =
			toml::from_str(&text).map_err(|error| ConfigError::Parse(error.to_string()))?;
		return Ok((config, true));
	}
	let text: String =
		fs::read_to_string(path).map_err(|error| ConfigError::Io(error.to_string()))?;
	let mut config: Config =
		toml::from_str(&text).map_err(|error| ConfigError::Parse(error.to_string()))?;
	// 開了區網卻沒有 token：自動產生並寫回檔案，使用者不用自己想
	if config.allow_lan && config.lan_token.trim().is_empty() {
		config.lan_token = generate_token()?;
		write_top_level_string(path, "lan_token", &config.lan_token)?;
	}
	config.validate()?;
	Ok((config, false))
}

/// 記住選的使用者，下次啟動接著用。只改這一行，不動註解與其他內容。
pub fn save_current_user(path: &Path, name: &str) -> Result<(), ConfigError> {
	write_top_level_string(path, "current_user", name)
}

/// 改一個最上層的布林欄位（例如 allow_lan、terminal_enabled），不動註解與其他內容。
pub fn save_bool(path: &Path, key: &str, value: bool) -> Result<(), ConfigError> {
	let text: String =
		fs::read_to_string(path).map_err(|error| ConfigError::Io(error.to_string()))?;
	let updated: String = set_top_level_value(&text, key, &value.to_string());
	fs::write(path, updated).map_err(|error| ConfigError::Io(error.to_string()))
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
	fs::write(path, updated).map_err(|error| ConfigError::Io(error.to_string()))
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
	use super::*;

	fn temp_file(name: &str) -> PathBuf {
		let dir = env::temp_dir().join(format!(
			"tray_forwarder_test_{}_{}",
			name,
			std::process::id()
		));
		fs::create_dir_all(&dir).unwrap();
		dir.join("config.toml")
	}

	#[test]
	fn default_config_is_valid() {
		assert_eq!(Config::default().validate(), Ok(()));
	}

	#[test]
	fn partial_file_uses_defaults_for_missing_fields() {
		let config: Config = toml::from_str("control_port = 9000").unwrap();
		assert_eq!(config.control_port, 9000);
		assert_eq!(config.listen_port, 8080);
		assert!(!config.terminal_enabled);
	}

	#[test]
	fn same_listen_and_control_port_is_invalid() {
		let mut config = Config::default();
		config.control_port = config.listen_port;
		assert!(matches!(config.validate(), Err(ConfigError::Invalid(_))));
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
		assert!(
			fs::read_to_string(&path)
				.unwrap()
				.contains("# Tray Forwarder")
		);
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
		assert!(text.contains("# Tray Forwarder"));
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
		assert!(text.contains("# Tray Forwarder"));
		assert!(!text.contains("name = \"alice\""));
		let (config, _) = load(&path).unwrap();
		assert_eq!(config.users, users);
	}

	#[test]
	fn save_bool_and_string_round_trip() {
		let path = temp_file("save_flags");
		let _ = fs::remove_file(&path);
		load(&path).unwrap();
		save_bool(&path, "terminal_enabled", true).unwrap();
		save_bool(&path, "allow_lan", true).unwrap();
		save_string(&path, "language", "zh-tw").unwrap();
		save_string(&path, "lan_token", "abcdefabcdefabcdef").unwrap();
		let (config, _) = load(&path).unwrap();
		assert!(config.terminal_enabled);
		assert!(config.allow_lan);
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
		let updated = set_top_level_string(text, "lan_token", "abc");
		let token_at = updated.find("lan_token").unwrap();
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
	fn generated_token_is_long_hex_and_unique() {
		let first = generate_token().unwrap();
		let second = generate_token().unwrap();
		assert_eq!(first.len(), 48);
		assert!(first.chars().all(|c| c.is_ascii_hexdigit()));
		assert_ne!(first, second);
	}

	#[test]
	fn allow_lan_without_token_is_invalid() {
		let config = Config {
			allow_lan: true,
			..Config::default()
		};
		assert!(matches!(config.validate(), Err(ConfigError::Invalid(_))));
	}

	#[test]
	fn load_fills_missing_lan_token_and_saves_it() {
		let path = temp_file("lan_token");
		fs::write(&path, "allow_lan = true").unwrap();
		let (config, _) = load(&path).unwrap();
		assert_eq!(config.lan_token.len(), 48);
		assert_eq!(load(&path).unwrap().0.lan_token, config.lan_token);
	}

	#[test]
	fn broken_toml_is_parse_error() {
		let path = temp_file("broken");
		fs::write(&path, "listen_port = [").unwrap();
		assert!(matches!(load(&path), Err(ConfigError::Parse(_))));
	}
}
