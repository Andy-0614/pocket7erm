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
}

impl fmt::Display for StateError {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		match self {
			StateError::NoUsers => write!(f, "user list is empty, at least one user is required"),
			StateError::UnknownUser(name) => write!(f, "unknown user: {name}"),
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

	#[tokio::test]
	async fn subscriber_is_notified_on_change() {
		let state = AppState::new(sample_users(), "alice").unwrap();
		let mut receiver = state.subscribe();
		state.toggle();
		receiver.changed().await.unwrap();
		assert!(receiver.borrow().enabled);
	}
}
