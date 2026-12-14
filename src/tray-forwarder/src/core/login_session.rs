// rust 1.96 + windows-sys 0.101
// Windows：切換成別的使用者的終端機。畫面上先問密碼（不顯示），用 CreateProcessWithLogonW 登入，
// 成功後以管線連到那個帳號的 PowerShell。沒有 PTY，所以自己處理打字與換行。
// 限制：不能跑 vim 這類全螢幕程式，也不支援方向鍵歷史；非英文輸入依該帳號的主控台字碼頁。

use std::fs::File;
use std::io::{Read, Write};
use std::thread;

use tokio::sync::mpsc;

use crate::core::line_edit::LineEditor;
use crate::core::winlogon::{self, Logon};

const MAX_TRIES: u8 = 3;
/// 帳號或密碼錯誤
const ERROR_LOGON_FAILURE: u32 = 1326;

enum Phase {
	AskPassword,
	Running { stdin: File, _logon: Logon },
	Closed,
}

pub struct LoginSession {
	tx: Option<mpsc::Sender<Vec<u8>>>,
	user: String,
	command_line: String,
	cwd: Option<String>,
	phase: Phase,
	tries: u8,
	editor: LineEditor,
}

impl LoginSession {
	/// 開始一個登入流程，並先送出「請輸入密碼」。
	pub fn start(
		user: &str,
		command_line: &str,
		cwd: Option<String>,
	) -> (LoginSession, mpsc::Receiver<Vec<u8>>) {
		let (tx, rx) = mpsc::channel::<Vec<u8>>(64);
		let session = LoginSession {
			tx: Some(tx),
			user: user.to_string(),
			command_line: command_line.to_string(),
			cwd,
			phase: Phase::AskPassword,
			tries: 0,
			editor: LineEditor::new(true),
		};
		session.show(&format!(
			"Switching to {user}. Enter the password (it is not shown) / 切換成 {user}，請輸入密碼（不會顯示）\r\n"
		));
		session.prompt();
		(session, rx)
	}

	fn show(&self, text: &str) {
		if let Some(tx) = &self.tx {
			let _ = tx.try_send(text.as_bytes().to_vec());
		}
	}

	fn prompt(&self) {
		self.show(&format!("{} password / 密碼: ", self.user));
	}

	fn close(&mut self) {
		self.phase = Phase::Closed;
		self.tx = None;
	}

	pub fn write_input(&mut self, data: &[u8]) {
		let text: String = String::from_utf8_lossy(data).to_string();
		let edit = self.editor.feed(&text);
		if !edit.echo.is_empty()
			&& let Some(tx) = &self.tx
		{
			let _ = tx.try_send(edit.echo.clone());
		}
		match self.phase {
			Phase::AskPassword => {
				if edit.interrupted {
					self.show("\r\n(cancelled / 已取消)\r\n");
					self.close();
					return;
				}
				for line in edit.lines {
					self.show("\r\n");
					self.try_login(&line);
					if matches!(self.phase, Phase::Closed) {
						return;
					}
				}
			}
			Phase::Running { .. } => {
				for line in edit.lines {
					let failed: bool = match &mut self.phase {
						Phase::Running { stdin, .. } => {
							stdin.write_all(format!("{line}\r\n").as_bytes()).is_err()
						}
						_ => false,
					};
					if failed {
						self.show("\r\n(process ended / 程式已結束)\r\n");
						return;
					}
				}
			}
			Phase::Closed => {}
		}
	}

	fn try_login(&mut self, password: &str) {
		match winlogon::spawn_as(
			&self.user,
			password,
			&self.command_line,
			self.cwd.as_deref(),
		) {
			Ok(logon) => {
				let Some(tx) = self.tx.clone() else {
					return;
				};
				let stdout: File = match logon.stdout.try_clone() {
					Ok(file) => file,
					Err(_) => {
						self.show("cannot read output / 讀不到輸出\r\n");
						self.close();
						return;
					}
				};
				thread::spawn(move || pump_output(stdout, tx));
				let stdin: File = match logon.stdin.try_clone() {
					Ok(file) => file,
					Err(_) => {
						self.close();
						return;
					}
				};
				self.phase = Phase::Running {
					stdin,
					_logon: logon,
				};
				self.editor = LineEditor::new(false);
			}
			Err(code) => {
				self.tries += 1;
				let reason: String = if code == ERROR_LOGON_FAILURE {
					"wrong user name or password / 帳號或密碼錯誤".to_string()
				} else {
					format!("login failed, Windows error {code} / 登入失敗，Windows 錯誤碼 {code}")
				};
				self.show(&format!("{reason}\r\n"));
				if self.tries >= MAX_TRIES {
					self.show("too many attempts / 錯誤次數太多\r\n");
					self.close();
				} else {
					self.editor = LineEditor::new(true);
					self.prompt();
				}
			}
		}
	}

	/// 沒有 PTY，視窗大小對子程序沒有意義。
	pub fn resize(&self) {}
}

/// 把子程序輸出搬給畫面。管線輸出只有 \n，xterm 要 \r\n 才會回到行首。
fn pump_output(mut stdout: File, tx: mpsc::Sender<Vec<u8>>) {
	let mut buffer = [0u8; 4096];
	let mut previous: u8 = 0;
	loop {
		let count = match stdout.read(&mut buffer) {
			Ok(0) | Err(_) => break,
			Ok(count) => count,
		};
		let mut out: Vec<u8> = Vec::with_capacity(count + 8);
		for &byte in &buffer[..count] {
			if byte == b'\n' && previous != b'\r' {
				out.push(b'\r');
			}
			out.push(byte);
			previous = byte;
		}
		if tx.blocking_send(out).is_err() {
			break;
		}
	}
	let _ = tx.blocking_send(
		b"\r\n(process ended / \xe7\xa8\x8b\xe5\xbc\x8f\xe5\xb7\xb2\xe7\xb5\x90\xe6\x9d\x9f)\r\n"
			.to_vec(),
	);
}

#[cfg(test)]
mod tests {
	use super::*;
	use std::time::Duration;
	use tokio::time::timeout;

	/// 讀到任一個關鍵字為止。CI 機器沒有 secondary logon 服務時，會回「login failed」而不是「帳號或密碼錯誤」。
	async fn read_until_any(rx: &mut mpsc::Receiver<Vec<u8>>, needles: &[&str]) -> String {
		let mut seen = String::new();
		let found = timeout(Duration::from_secs(15), async {
			while let Some(chunk) = rx.recv().await {
				seen.push_str(&String::from_utf8_lossy(&chunk));
				if needles.iter().any(|needle| seen.contains(needle)) {
					return true;
				}
			}
			false
		})
		.await;
		assert!(
			found.unwrap_or(false),
			"did not see {needles:?}, got {seen:?}"
		);
		seen
	}

	#[tokio::test]
	async fn wrong_password_for_unknown_user_is_rejected_and_reprompts() {
		let (mut session, mut rx) = LoginSession::start(
			"no_such_user_zz9",
			"\"C:\\Windows\\System32\\cmd.exe\"",
			None,
		);
		read_until_any(&mut rx, &["password"]).await;
		session.write_input(b"not-a-real-password\r");
		let seen = read_until_any(&mut rx, &["wrong user name or password", "login failed"]).await;
		// 密碼不能被回顯
		assert!(!seen.contains("not-a-real-password"));
		// 重新問密碼
		read_until_any(&mut rx, &["password / "]).await;
	}

	#[tokio::test]
	async fn three_failures_close_the_session() {
		let (mut session, mut rx) = LoginSession::start(
			"no_such_user_zz9",
			"\"C:\\Windows\\System32\\cmd.exe\"",
			None,
		);
		for _ in 0..3 {
			session.write_input(b"x\r");
		}
		read_until_any(&mut rx, &["too many attempts"]).await;
	}
}
