// rust 1.96 + tokio 1.54 + serde 1.0
// 共用狀態：系統匣與網頁都只改這裡，轉發器訂閱這裡的變化。

use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio::sync::watch;

/// 一個使用者，對應一個本機目標端口。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserEntry {
	pub name: String,
	pub target_port: u16,
}

/// 某一刻的完整狀態。網頁 API 直接把它轉成 JSON 回傳。
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Snapshot {
	pub enabled: bool,
	pub current_user: String,
	pub users: Vec<UserEntry>,
}

impl Snapshot {
	/// 現在應該轉發到哪個端口。關閉或找不到使用者時回傳 None。
	pub fn target_port(&self) -> Option<u16> {
		if !self.enabled {
			return None;
		}
		for user in &self.users {
			if user.name == self.current_user {
				return Some(user.target_port);
			}
		}
		None
	}
}

#[derive(Debug, PartialEq, Eq)]
pub enum StateError {
	NoUsers,
	UnknownUser(String),
	BadName,
	DuplicateUser(String),
	BadPort,
	ReservedPort(u16),
	LastUser,
}

impl StateError {
	/// 給前端用的錯誤代碼，前端依代碼顯示對應語系的文字。
	pub fn code(&self) -> &'static str {
		match self {
			StateError::NoUsers => "no_users",
			StateError::UnknownUser(_) => "unknown_user",
			StateError::BadName => "bad_name",
			StateError::DuplicateUser(_) => "duplicate_user",
			StateError::BadPort => "bad_port",
			StateError::ReservedPort(_) => "reserved_port",
			StateError::LastUser => "last_user",
		}
	}
}

impl fmt::Display for StateError {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		match self {
			StateError::NoUsers => write!(f, "user list is empty, at least one user is required"),
			StateError::UnknownUser(name) => write!(f, "unknown user: {name}"),
			StateError::BadName => write!(
				f,
				"user name must be 1 to 32 characters without control characters"
			),
			StateError::DuplicateUser(name) => write!(f, "user already exists: {name}"),
			StateError::BadPort => write!(f, "port must be between 1 and 65535"),
			StateError::ReservedPort(port) => write!(f, "port {port} is used by this app itself"),
			StateError::LastUser => write!(f, "cannot remove the last user"),
		}
	}
}

impl std::error::Error for StateError {}

/// 全程式唯一的狀態。內部用 watch channel，任何人改了都會通知所有訂閱者。
pub struct AppState {
	sender: watch::Sender<Snapshot>,
}

/// watch::Sender 不能複製，外面包 Arc，系統匣、網頁、轉發器各拿一份。
pub type SharedState = Arc<AppState>;

impl AppState {
	/// 建立狀態。預設是關閉的，避免一啟動就把流量轉出去。
	/// current_user 在清單裡找不到時，退回第一個使用者。
	pub fn new(users: Vec<UserEntry>, current_user: &str) -> Result<SharedState, StateError> {
		if users.is_empty() {
			return Err(StateError::NoUsers);
		}
		let mut selected: String = users[0].name.clone();
		for user in &users {
			if user.name == current_user {
				selected = user.name.clone();
			}
		}
		let snapshot = Snapshot {
			enabled: false,
			current_user: selected,
			users,
		};
		let (sender, _receiver) = watch::channel(snapshot);
		Ok(Arc::new(AppState { sender }))
	}

	/// 取得目前狀態的複本。
	pub fn snapshot(&self) -> Snapshot {
		self.sender.borrow().clone()
	}

	/// 訂閱狀態變化。轉發器與 SSE 都用這個。
	pub fn subscribe(&self) -> watch::Receiver<Snapshot> {
		self.sender.subscribe()
	}

	/// 設定開關。值有變才通知訂閱者，回傳是否真的改變。
	pub fn set_enabled(&self, enabled: bool) -> bool {
		self.sender.send_if_modified(|snapshot| {
			if snapshot.enabled == enabled {
				return false;
			}
			snapshot.enabled = enabled;
			true
		})
	}

	/// 切換開關，回傳切換後的值。
	pub fn toggle(&self) -> bool {
		let mut now_enabled: bool = false;
		self.sender.send_modify(|snapshot| {
			snapshot.enabled = !snapshot.enabled;
			now_enabled = snapshot.enabled;
		});
		now_enabled
	}

	/// 新增使用者。reserved 是程式自己用的端口（轉發端口、控制台端口），不能拿來當目標。
	pub fn add_user(&self, entry: UserEntry, reserved: &[u16]) -> Result<(), StateError> {
		let name: String = entry.name.trim().to_string();
		if name.is_empty() || name.chars().count() > 32 || name.chars().any(char::is_control) {
			return Err(StateError::BadName);
		}
		if entry.target_port == 0 {
			return Err(StateError::BadPort);
		}
		if reserved.contains(&entry.target_port) {
			return Err(StateError::ReservedPort(entry.target_port));
		}
		let mut result: Result<(), StateError> = Ok(());
		self.sender.send_if_modified(|snapshot| {
			for user in &snapshot.users {
				if user.name == name {
					result = Err(StateError::DuplicateUser(name.clone()));
					return false;
				}
			}
			snapshot.users.push(UserEntry {
				name: name.clone(),
				target_port: entry.target_port,
			});
			true
		});
		result
	}

	/// 刪除使用者。至少要留一個；刪掉的是目前使用者時，改選第一個。
	pub fn remove_user(&self, name: &str) -> Result<(), StateError> {
		let mut result: Result<(), StateError> = Ok(());
		self.sender.send_if_modified(|snapshot| {
			let mut found_at: Option<usize> = None;
			for (index, user) in snapshot.users.iter().enumerate() {
				if user.name == name {
					found_at = Some(index);
				}
			}
			let Some(index) = found_at else {
				result = Err(StateError::UnknownUser(name.to_string()));
				return false;
			};
			if snapshot.users.len() == 1 {
				result = Err(StateError::LastUser);
				return false;
			}
			snapshot.users.remove(index);
			if snapshot.current_user == name {
				snapshot.current_user = snapshot.users[0].name.clone();
			}
			true
		});
		result
	}

	/// 選擇使用者。只能選清單內的名字，找不到就報錯。
	/// 回傳是否真的改變（選到已經是目前的使用者回傳 false）。
	pub fn select_user(&self, name: &str) -> Result<bool, StateError> {
		let mut found: bool = false;
		let changed: bool = self.sender.send_if_modified(|snapshot| {
			for user in &snapshot.users {
				if user.name == name {
					found = true;
				}
			}
			if !found || snapshot.current_user == name {
				return false;
			}
			snapshot.current_user = name.to_string();
			true
		});
		if !found {
			return Err(StateError::UnknownUser(name.to_string()));
		}
		Ok(changed)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn sample_users() -> Vec<UserEntry> {
		vec![
			UserEntry {
				name: "alice".to_string(),
				target_port: 3001,
			},
			UserEntry {
				name: "bob".to_string(),
				target_port: 3002,
			},
		]
	}

	#[test]
	fn starts_disabled_with_no_target() {
		let state = AppState::new(sample_users(), "alice").unwrap();
		let snapshot = state.snapshot();
		assert!(!snapshot.enabled);
		assert_eq!(snapshot.target_port(), None);
	}

	#[test]
	fn empty_users_is_error() {
		let result = AppState::new(Vec::new(), "alice");
		assert_eq!(result.err(), Some(StateError::NoUsers));
	}

	#[test]
	fn unknown_saved_user_falls_back_to_first() {
		let state = AppState::new(sample_users(), "nobody").unwrap();
		assert_eq!(state.snapshot().current_user, "alice");
	}

	#[test]
	fn enabled_gives_target_port_of_current_user() {
		let state = AppState::new(sample_users(), "bob").unwrap();
		state.set_enabled(true);
		assert_eq!(state.snapshot().target_port(), Some(3002));
	}

	#[test]
	fn set_enabled_same_value_does_not_notify() {
		let state = AppState::new(sample_users(), "alice").unwrap();
		assert!(!state.set_enabled(false));
		assert!(state.set_enabled(true));
	}

	#[test]
	fn toggle_returns_new_value() {
		let state = AppState::new(sample_users(), "alice").unwrap();
		assert!(state.toggle());
		assert!(!state.toggle());
	}

	#[test]
	fn select_unknown_user_is_error_and_keeps_current() {
		let state = AppState::new(sample_users(), "alice").unwrap();
		let result = state.select_user("mallory");
		assert_eq!(result, Err(StateError::UnknownUser("mallory".to_string())));
		assert_eq!(state.snapshot().current_user, "alice");
	}

	#[test]
	fn select_user_switches_and_reports_change() {
		let state = AppState::new(sample_users(), "alice").unwrap();
		assert_eq!(state.select_user("bob"), Ok(true));
		assert_eq!(state.select_user("bob"), Ok(false));
	}

	#[test]
	fn add_user_appends_and_trims_name() {
		let state = AppState::new(sample_users(), "alice").unwrap();
		let entry = UserEntry {
			name: "  carol ".to_string(),
			target_port: 3003,
		};
		assert_eq!(state.add_user(entry, &[18080, 7777]), Ok(()));
		let snapshot = state.snapshot();
		assert_eq!(snapshot.users.len(), 3);
		assert_eq!(snapshot.users[2].name, "carol");
	}

	#[test]
	fn add_user_rejects_bad_input() {
		let state = AppState::new(sample_users(), "alice").unwrap();
		let reserved = [18080u16, 7777];
		let blank = UserEntry {
			name: "   ".to_string(),
			target_port: 3003,
		};
		assert_eq!(state.add_user(blank, &reserved), Err(StateError::BadName));
		let long = UserEntry {
			name: "x".repeat(33),
			target_port: 3003,
		};
		assert_eq!(state.add_user(long, &reserved), Err(StateError::BadName));
		let control = UserEntry {
			name: "a\nb".to_string(),
			target_port: 3003,
		};
		assert_eq!(state.add_user(control, &reserved), Err(StateError::BadName));
		let zero = UserEntry {
			name: "c".to_string(),
			target_port: 0,
		};
		assert_eq!(state.add_user(zero, &reserved), Err(StateError::BadPort));
		let own = UserEntry {
			name: "c".to_string(),
			target_port: 18080,
		};
		assert_eq!(
			state.add_user(own, &reserved),
			Err(StateError::ReservedPort(18080))
		);
		let same = UserEntry {
			name: "alice".to_string(),
			target_port: 3009,
		};
		assert_eq!(
			state.add_user(same, &reserved),
			Err(StateError::DuplicateUser("alice".to_string()))
		);
		assert_eq!(state.snapshot().users.len(), 2);
	}

	#[test]
	fn remove_user_switches_current_and_keeps_last() {
		let state = AppState::new(sample_users(), "alice").unwrap();
		assert_eq!(state.remove_user("alice"), Ok(()));
		assert_eq!(state.snapshot().current_user, "bob");
		assert_eq!(state.remove_user("bob"), Err(StateError::LastUser));
		assert_eq!(
			state.remove_user("nobody"),
			Err(StateError::UnknownUser("nobody".to_string()))
		);
	}

	#[test]
	fn error_codes_are_stable() {
		assert_eq!(StateError::BadPort.code(), "bad_port");
		assert_eq!(
			StateError::UnknownUser("x".to_string()).code(),
			"unknown_user"
		);
	}

	#[tokio::test]
	async fn subscriber_is_notified_on_change() {
		let state = AppState::new(sample_users(), "alice").unwrap();
		let mut receiver = state.subscribe();
		state.toggle();
		receiver.changed().await.unwrap();
		assert!(receiver.borrow().enabled);
	}
}
