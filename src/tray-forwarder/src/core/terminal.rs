// rust 1.96 + portable-pty 0.9 + tokio 1.54
// 網頁終端機的後端：用 PTY 開一個 shell 子程序，輸入與輸出都在這裡搬。
// Windows 的 PTY 是 ConPTY，Linux 與 macOS 是系統 PTY。

use std::env;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::thread;

use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use tokio::sync::mpsc;

/// 一個執行中的 shell。物件被丟掉時，子程序一併結束。
pub struct Session {
	master: Box<dyn MasterPty + Send>,
	writer: Box<dyn Write + Send>,
	child: Box<dyn Child + Send + Sync>,
}

impl Session {
	/// 開一個 shell。回傳 session 與輸出接收端，輸出是 shell 印出的原始位元組。
	pub fn spawn(
		launch: &Launch,
		cols: u16,
		rows: u16,
	) -> Result<(Session, mpsc::Receiver<Vec<u8>>), String> {
		let pty_system = native_pty_system();
		let size = PtySize {
			rows,
			cols,
			pixel_width: 0,
			pixel_height: 0,
		};
		let pair = pty_system
			.openpty(size)
			.map_err(|error| error.to_string())?;

		let mut command = CommandBuilder::new(&launch.program);
		command.args(&launch.args);
		command.env("TERM", "xterm-256color");
		if let Some(dir) = &launch.cwd {
			command.cwd(dir);
		}
		let child = pair
			.slave
			.spawn_command(command)
			.map_err(|error| error.to_string())?;
		// 子程序已經拿走 slave，這裡要放掉，否則 Linux 與 macOS 讀不到結束訊號
		drop(pair.slave);

		let mut reader = pair
			.master
			.try_clone_reader()
			.map_err(|error| error.to_string())?;
		let writer = pair
			.master
			.take_writer()
			.map_err(|error| error.to_string())?;

		// PTY 的讀取是阻塞的，放在獨立執行緒，再用 channel 交給非同步世界
		let (sender, receiver) = mpsc::channel::<Vec<u8>>(64);
		thread::spawn(move || {
			let mut buffer = [0u8; 4096];
			loop {
				let count = match reader.read(&mut buffer) {
					Ok(0) | Err(_) => break,
					Ok(count) => count,
				};
				if sender.blocking_send(buffer[..count].to_vec()).is_err() {
					break;
				}
			}
		});

		Ok((
			Session {
				master: pair.master,
				writer,
				child,
			},
			receiver,
		))
	}

	/// 把使用者按的鍵送給 shell。
	pub fn write_input(&mut self, data: &[u8]) -> io::Result<()> {
		self.writer.write_all(data)?;
		self.writer.flush()
	}

	/// 瀏覽器視窗大小變了，通知 shell。
	pub fn resize(&self, cols: u16, rows: u16) -> Result<(), String> {
		let size = PtySize {
			rows,
			cols,
			pixel_width: 0,
			pixel_height: 0,
		};
		self.master.resize(size).map_err(|error| error.to_string())
	}
}

impl Drop for Session {
	fn drop(&mut self) {
		let _ = self.child.kill();
	}
}

/// 終端機要怎麼啟動：程式、參數、起始資料夾。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
	pub program: String,
	pub args: Vec<String>,
	pub cwd: Option<PathBuf>,
}

impl Launch {
	/// 直接開 shell，起點是目前使用者的家目錄。
	pub fn plain(shell: &str) -> Launch {
		Launch {
			program: shell.to_string(),
			args: Vec::new(),
			cwd: home_dir(),
		}
	}
}

/// 依「選中的使用者」決定終端機怎麼開。
/// - 就是目前登入的帳號：直接開 shell。
/// - macOS 與 Linux 的其他帳號：用 `su - 帳號`，密碼在終端機裡輸入，開出來就是那個帳號的 shell。
/// - Windows 的其他帳號：Windows 不能在沒有密碼的情況下把 PTY 內的程式換成別的帳號，
///   所以 shell 開在那個帳號的資料夾並印出提示，實際身分仍是目前登入的帳號。
pub fn launch_for(shell: &str, target: &str, current: &str, windows: bool) -> Launch {
	if target.eq_ignore_ascii_case(current) || target.is_empty() {
		return Launch::plain(shell);
	}
	if !windows {
		return Launch {
			program: "su".to_string(),
			args: vec!["-".to_string(), target.to_string()],
			cwd: None,
		};
	}
	let profile: String = format!("C:\\Users\\{target}");
	let quoted: String = profile.replace('\'', "''");
	let script: String = format!(
		"Write-Host 'Windows cannot switch to {name} without a password: this shell still runs as the logged-in account. / Windows 不能免密碼切換成 {name}，這個 shell 仍是目前登入的帳號。' -ForegroundColor Yellow; if (Test-Path '{quoted}') {{ Set-Location '{quoted}' }}",
		name = target.replace('\'', ""),
	);
	Launch {
		program: shell.to_string(),
		args: vec![
			"-NoLogo".to_string(),
			"-NoExit".to_string(),
			"-Command".to_string(),
			script,
		],
		cwd: None,
	}
}

/// 選 shell：設定檔有指定就用指定的，否則依系統挑預設。
/// Windows：pwsh，找不到退回 powershell。Linux 與 macOS：登入 shell（$SHELL），沒有就 bash 或 sh。
pub fn pick_shell(configured: &str) -> String {
	if !configured.trim().is_empty() {
		return configured.trim().to_string();
	}
	if cfg!(windows) {
		if find_in_path("pwsh").is_some() {
			return "pwsh".to_string();
		}
		return "powershell.exe".to_string();
	}
	if let Ok(login_shell) = env::var("SHELL")
		&& !login_shell.is_empty()
	{
		return login_shell;
	}
	if find_in_path("bash").is_some() {
		return "bash".to_string();
	}
	"sh".to_string()
}

/// 在 PATH 裡找執行檔。
fn find_in_path(name: &str) -> Option<PathBuf> {
	let paths = env::var_os("PATH")?;
	let file_name: String = if cfg!(windows) {
		format!("{name}.exe")
	} else {
		name.to_string()
	};
	for dir in env::split_paths(&paths) {
		let candidate: PathBuf = dir.join(&file_name);
		if is_file(&candidate) {
			return Some(candidate);
		}
	}
	None
}

fn is_file(path: &Path) -> bool {
	path.is_file()
}

fn home_dir() -> Option<PathBuf> {
	let key: &str = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
	env::var_os(key).map(PathBuf::from)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn same_user_opens_plain_shell() {
		let launch = launch_for("bash", "Andy", "andy", false);
		assert_eq!(launch.program, "bash");
		assert!(launch.args.is_empty());
	}

	#[test]
	fn other_user_on_unix_uses_su() {
		let launch = launch_for("bash", "root", "andy", false);
		assert_eq!(launch.program, "su");
		assert_eq!(launch.args, vec!["-", "root"]);
	}

	#[test]
	fn other_user_on_windows_goes_to_profile_with_notice() {
		let launch = launch_for("pwsh", "bob", "andy", true);
		assert_eq!(launch.program, "pwsh");
		assert!(launch.args.last().unwrap().contains("C:\\Users\\bob"));
	}

	use std::time::Duration;
	use tokio::time::timeout;

	#[test]
	fn configured_shell_wins() {
		assert_eq!(pick_shell("  zsh  "), "zsh");
	}

	#[test]
	fn default_shell_is_not_empty() {
		assert!(!pick_shell("").is_empty());
	}

	#[tokio::test]
	async fn shell_runs_a_command_and_returns_output() {
		let shell: String = pick_shell("");
		let (mut session, mut output) = Session::spawn(&Launch::plain(&shell), 80, 24).unwrap();
		// 123*456 的結果 56088 不會出現在使用者輸入的回顯裡，只會出現在真正的輸出
		let command: &[u8] = if cfg!(windows) {
			b"Write-Output (123*456)\r\n"
		} else {
			b"echo $((123*456))\n"
		};
		session.write_input(command).unwrap();

		let mut collected: Vec<u8> = Vec::new();
		let found = timeout(Duration::from_secs(20), async {
			while let Some(chunk) = output.recv().await {
				// ConPTY 啟動時會詢問游標位置（ESC [ 6 n），終端機不回答它就不輸出。
				// 真的瀏覽器裡 xterm.js 會自動回答，這個測試要自己扮演終端機。
				if chunk.windows(4).any(|part| part == b"\x1b[6n") {
					session.write_input(b"\x1b[1;1R").unwrap();
				}
				collected.extend_from_slice(&chunk);
				if String::from_utf8_lossy(&collected).contains("56088") {
					return true;
				}
			}
			false
		})
		.await;
		assert_eq!(found, Ok(true));
	}
}
