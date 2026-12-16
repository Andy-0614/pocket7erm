// rust 1.96 + portable-pty 0.9 + tokio 1.54
// 網頁終端機的後端：用 PTY 開一個 shell 子程序，輸入與輸出都在這裡搬。
// Windows 的 PTY 是 ConPTY，Linux 與 macOS 是系統 PTY。

use std::env;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::thread;

use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use tokio::sync::mpsc;

use crate::history::HistoryFiles;
use crate::transfer::{Hook, NONCE_VAR, powershell_commands};
use crate::unix_history::unix_history_env;

/// 一個執行中的 shell。物件被丟掉時，子程序一併結束。
pub struct Session {
	inner: Inner,
}

enum Inner {
	Pty {
		master: Box<dyn MasterPty + Send>,
		writer: Box<dyn Write + Send>,
		child: Box<dyn Child + Send + Sync>,
	},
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
		if let Some((key, value)) = cwd_report_env(&launch.program) {
			command.env(key, value);
		}
		// Applied last, so the history version of PROMPT_COMMAND wins. 最後才套，所以帶紀錄的 PROMPT_COMMAND 會勝出。
		for (key, value) in &launch.env {
			command.env(key, value);
		}
		if let Some(hook) = &launch.transfer {
			command.env(NONCE_VAR, &hook.nonce);
			let mut dirs: Vec<PathBuf> = vec![hook.bin_dir.clone()];
			if let Some(old) = std::env::var_os("PATH") {
				dirs.extend(std::env::split_paths(&old));
			}
			if let Ok(joined) = std::env::join_paths(dirs) {
				command.env("PATH", joined);
			}
		}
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
				inner: Inner::Pty {
					master: pair.master,
					writer,
					child,
				},
			},
			receiver,
		))
	}

	/// 把使用者按的鍵送給 shell。
	pub fn write_input(&mut self, data: &[u8]) -> io::Result<()> {
		match &mut self.inner {
			Inner::Pty { writer, .. } => {
				writer.write_all(data)?;
				writer.flush()
			}
		}
	}

	/// 瀏覽器視窗大小變了，通知 shell。
	pub fn resize(&self, cols: u16, rows: u16) -> Result<(), String> {
		let size = PtySize {
			rows,
			cols,
			pixel_width: 0,
			pixel_height: 0,
		};
		match &self.inner {
			Inner::Pty { master, .. } => master.resize(size).map_err(|error| error.to_string()),
		}
	}
}

impl Drop for Session {
	fn drop(&mut self) {
		match &mut self.inner {
			Inner::Pty { child, .. } => {
				let _ = child.kill();
			}
		}
	}
}

/// 終端機要怎麼啟動：程式、參數、起始資料夾。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
	pub program: String,
	pub args: Vec<String>,
	pub cwd: Option<PathBuf>,
	/// Extra environment variables for the shell (bash and zsh history). 給 shell 的額外環境變數（bash、zsh 的指令紀錄）。
	pub env: Vec<(String, String)>,
	/// Secret code and script folder that give the shell `uuu` and `ddd`. 讓 shell 有 `uuu` 與 `ddd` 的暗號與腳本資料夾。
	pub transfer: Option<Hook>,
}

impl Launch {
	/// 直接開 shell，起點是目前使用者的家目錄。
	pub fn plain(shell: &str) -> Launch {
		Launch {
			program: shell.to_string(),
			args: cwd_report_args(shell),
			cwd: home_dir(),
			env: Vec::new(),
			transfer: None,
		}
	}

	/// Give the shell the `uuu` and `ddd` commands. Call it after `with_history`, which rebuilds the
	/// PowerShell startup script. PowerShell gets them as functions, bash and zsh find the scripts in PATH.
	/// 讓 shell 有 `uuu` 與 `ddd` 指令。要在 `with_history` 之後呼叫，因為它會重建 PowerShell 的啟動腳本。
	/// PowerShell 用函式取得，bash 與 zsh 從 PATH 找到腳本。
	pub fn with_transfer(mut self, hook: Option<Hook>) -> Launch {
		if let Some(hook) = &hook
			&& self.args.iter().any(|arg| arg == "-Command")
			&& let Some(script) = self.args.last_mut()
		{
			script.push(' ');
			script.push_str(&powershell_commands(&hook.nonce));
		}
		self.transfer = hook;
		self
	}

	/// Remember typed commands in these files (PowerShell, bash, zsh). None means remember nothing.
	/// 把下過的指令記進這些檔案（PowerShell、bash、zsh）。None 代表什麼都不記。
	pub fn with_history(mut self, files: Option<&HistoryFiles>) -> Launch {
		let args = cwd_report_args_with(&self.program, files);
		if !args.is_empty() {
			self.args = args;
		}
		if self.program != "su" {
			self.env = unix_history_env(&self.program, files);
		}
		self
	}
}

/// Make PowerShell print its current folder (OSC 9;9) before every prompt, so the window can show it.
/// It runs after the user's profile and only wraps `prompt`, so the profile is left alone.
/// 讓 PowerShell 每次顯示提示字元前回報目前資料夾（OSC 9;9），視窗才能顯示。
/// 它在使用者的 profile 之後執行，只包住 `prompt`，不動 profile。
fn cwd_report_args(shell: &str) -> Vec<String> {
	cwd_report_args_with(shell, None)
}

fn cwd_report_args_with(shell: &str, history: Option<&HistoryFiles>) -> Vec<String> {
	let name: String = Path::new(shell)
		.file_stem()
		.map(|stem| stem.to_string_lossy().to_ascii_lowercase())
		.unwrap_or_default();
	if name != "pwsh" && name != "powershell" {
		return Vec::new();
	}
	let script: String = format!(
		"{} {} {} $global:__p7=$function:prompt; function global:prompt {{ $e=[char]27; {} ($e+']9;9;'+$PWD.ProviderPath+$e+'\\') + (& $global:__p7) }}",
		pipe_encoding_script(),
		pastel_colors_script(),
		history_setup_script(history),
		history_log_script(history)
	);
	vec![
		"-NoLogo".to_string(),
		// The user's own profile is not loaded: the look comes from this app, so every machine
		// looks the same, and a broken profile cannot spill errors into the terminal.
		// 不載入使用者自己的 profile：外觀由本程式決定，每台電腦一致，壞掉的 profile 也不會把錯誤噴進終端機。
		"-NoProfile".to_string(),
		"-NoExit".to_string(),
		"-Command".to_string(),
		script,
	]
}

/// Replace `more` with PowerShell's own pager. The native more.com reads the system code page (950 on
/// Traditional Chinese Windows), so `Get-Help | more` turned Chinese into garbage. `Out-Host -Paging`
/// keeps text as Unicode all the way. Pipes to other native programs follow the console code page.
/// 用 PowerShell 自己的分頁取代 `more`。原生 more.com 讀系統內碼頁（繁中 Windows 是 950），
/// 所以 `Get-Help | more` 的中文會變亂碼。`Out-Host -Paging` 全程用 Unicode。
/// 管線給其他原生程式時，編碼跟著主控台內碼頁。
fn pipe_encoding_script() -> &'static str {
	"try { $OutputEncoding=[Console]::OutputEncoding } catch {}; function global:more { param([string[]]$Path) if ($Path) { Get-Content -LiteralPath $Path -Encoding UTF8 | Out-Host -Paging } else { $input | Out-Host -Paging } };"
}

/// Quote a path for PowerShell: single quotes, with inner quotes doubled.
/// 把路徑包成 PowerShell 的單引號字串，裡面的單引號重複一次。
fn ps_quote(path: &Path) -> String {
	format!("'{}'", path.display().to_string().replace('\'', "''"))
}

/// Tell PSReadLine where the up-arrow list lives, or to save nothing when history is off.
/// 告訴 PSReadLine 上方向鍵清單在哪；紀錄關閉時改成什麼都不存。
fn history_setup_script(history: Option<&HistoryFiles>) -> String {
	match history {
		Some(files) => format!(
			"try {{ Set-PSReadLineOption -HistorySavePath {} }} catch {{}}; $global:__p7log={}; $global:__p7last=0;",
			ps_quote(&files.recall),
			ps_quote(&files.log)
		),
		None => "try { Set-PSReadLineOption -HistorySaveStyle SaveNothing } catch {};".to_string(),
	}
}

/// Before each prompt, append the command that just ran to the log (UTF-8 without BOM), unless it looks secret.
/// 每次顯示提示字元前，把剛跑完的指令追加到紀錄（UTF-8 無 BOM），看起來像密碼的不存。
fn history_log_script(history: Option<&HistoryFiles>) -> &'static str {
	if history.is_none() {
		return "";
	}
	"$h=Get-History -Count 1; if ($h -and $h.Id -ne $global:__p7last) { $global:__p7last=$h.Id; $l=$h.CommandLine; if ($l -notmatch 'password|asplaintext|token|apikey|secret') { try { [IO.File]::AppendAllText($global:__p7log, (ConvertTo-Json -Compress @{ts=[DateTimeOffset]::UtcNow.ToUnixTimeSeconds();line=$l})+\"`n\", (New-Object Text.UTF8Encoding $false)) } catch {} } };"
}

/// PowerShell does its own syntax highlighting (PSReadLine) while you type. We only choose the colors,
/// a soft pastel set, so the shell stays native. Wrapped in try so an old PSReadLine never stops the shell.
/// PowerShell 打字時自己做語法上色（PSReadLine）。我們只挑顏色（柔和粉彩），shell 仍是原生的。
/// 包在 try 裡，舊版 PSReadLine 不支援時也不會讓 shell 起不來。
fn pastel_colors_script() -> String {
	// (PSReadLine token, red, green, blue). Pink commands, lavender parameters, mint strings.
	// （PSReadLine 的項目, 紅, 綠, 藍）。指令粉紅、參數薰衣草紫、字串薄荷綠。
	let palette: [(&str, u8, u8, u8); 12] = [
		("Command", 255, 179, 198),
		("Parameter", 195, 177, 225),
		("String", 181, 234, 215),
		("Number", 255, 216, 168),
		("Variable", 160, 196, 255),
		("Operator", 244, 233, 238),
		("Keyword", 224, 176, 255),
		("Comment", 157, 143, 165),
		("Type", 255, 229, 180),
		("Member", 160, 196, 255),
		("InlinePrediction", 176, 164, 190),
		("Error", 255, 154, 162),
	];
	let mut entries: Vec<String> = Vec::new();
	for (token, red, green, blue) in palette {
		entries.push(format!("{token}=($e+'[38;2;{red};{green};{blue}m')"));
	}
	// The list-view prediction labels (such as "<History(1)>") use their own tokens that older
	// PSReadLine versions do not have, so they get a separate try. 清單預測的標籤（如 "<History(1)>"）用另外的項目，
	// 舊版 PSReadLine 沒有，所以分開 try，失敗也不影響上面的顏色。
	format!(
		"$e=[char]27; try {{ Set-PSReadLineOption -Colors @{{ {} }} }} catch {{}}; \
		 try {{ Set-PSReadLineOption -Colors @{{ ListPrediction=($e+'[38;2;195;177;225m'); ListPredictionTooltip=($e+'[38;2;176;164;190m') }} }} catch {{}};",
		entries.join("; ")
	)
}

/// Same idea for bash: report the folder with OSC 7 through PROMPT_COMMAND.
/// bash 同樣的做法：用 PROMPT_COMMAND 以 OSC 7 回報資料夾。
fn cwd_report_env(shell: &str) -> Option<(&'static str, &'static str)> {
	let name: String = Path::new(shell)
		.file_stem()
		.map(|stem| stem.to_string_lossy().to_ascii_lowercase())
		.unwrap_or_default();
	if name == "bash" {
		return Some((
			"PROMPT_COMMAND",
			"printf '\\033]7;file://%s%s\\033\\\\' \"$HOSTNAME\" \"$PWD\"",
		));
	}
	None
}

/// Which terminal to open for the selected user: this account gets a plain shell, other accounts on
/// macOS and Linux go through `su -` in a real terminal (so vim and nano work), and other Windows
/// accounts are not supported because Windows has no way to attach another account's shell to a real terminal.
/// 依「選中的使用者」決定終端機怎麼開：目前帳號直接開；macOS 與 Linux 的其他帳號在真終端機裡用 `su -`（vim、nano 都能用）；
/// Windows 的其他帳號不支援，因為 Windows 沒辦法把別的帳號的 shell 接上真終端機。回傳 `windows_other_user`。
pub fn launch_for(
	shell: &str,
	target: &str,
	current: &str,
	windows: bool,
) -> Result<Launch, String> {
	if target.eq_ignore_ascii_case(current) || target.is_empty() {
		return Ok(Launch::plain(shell));
	}
	if windows {
		return Err("windows_other_user".to_string());
	}
	Ok(Launch {
		program: "su".to_string(),
		args: vec!["-".to_string(), target.to_string()],
		cwd: None,
		env: Vec::new(),
		transfer: None,
	})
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
pub(crate) fn find_in_path(name: &str) -> Option<PathBuf> {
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
	use std::time::Duration;
	use tokio::time::timeout;

	#[test]
	fn same_user_opens_plain_shell() {
		let launch = launch_for("bash", "Andy", "andy", false).unwrap();
		assert_eq!(launch.program, "bash");
		assert!(launch.args.is_empty());
	}

	#[test]
	fn other_user_on_unix_uses_su() {
		let launch = launch_for("bash", "root", "andy", false).unwrap();
		assert_eq!(launch.program, "su");
		assert_eq!(launch.args, vec!["-", "root"]);
	}

	#[test]
	fn other_user_on_windows_is_refused() {
		assert_eq!(
			launch_for("pwsh", "bob", "andy", true),
			Err("windows_other_user".to_string())
		);
	}

	#[test]
	fn pastel_script_sets_every_token_and_never_throws() {
		let script = pastel_colors_script();
		for token in [
			"Command",
			"Parameter",
			"String",
			"InlinePrediction",
			"Error",
		] {
			assert!(script.contains(&format!("{token}=")), "{token}");
		}
		assert!(script.contains("ListPredictionTooltip="));
		assert!(script.starts_with("$e=[char]27; try {"));
		assert!(script.ends_with("catch {};"));
	}

	#[test]
	fn powershell_never_loads_the_user_profile() {
		let args = cwd_report_args("pwsh");
		assert!(args.iter().any(|arg| arg == "-NoProfile"));
	}

	/// Read shell output until `done` accepts what was collected, or 25 seconds pass. Cursor-position
	/// questions are answered like a real terminal would, so the shell does not wait for us.
	/// 讀 shell 輸出，直到 `done` 認可已收到的內容或過 25 秒。游標位置的詢問照真終端機那樣回答，shell 才不會等我們。
	async fn read_until(
		session: &mut Session,
		output: &mut mpsc::Receiver<Vec<u8>>,
		done: impl Fn(&[u8]) -> bool,
	) -> (bool, Vec<u8>) {
		let mut collected: Vec<u8> = Vec::new();
		let found = timeout(Duration::from_secs(25), async {
			while let Some(chunk) = output.recv().await {
				if chunk.windows(4).any(|part| part == b"\x1b[6n") {
					session.write_input(b"\x1b[1;1R").unwrap();
				}
				collected.extend_from_slice(&chunk);
				if done(&collected) {
					return true;
				}
			}
			false
		})
		.await;
		(found == Ok(true), collected)
	}

	#[test]
	fn default_shell_is_not_empty() {
		assert!(!pick_shell("").is_empty());
	}

	/// Real PowerShell: a typed command lands in the log, a secret-looking one does not.
	/// 真的 PowerShell：下過的指令會進紀錄，像密碼的不會。
	#[cfg(windows)]
	#[tokio::test]
	async fn powershell_logs_typed_commands_but_not_secrets() {
		let dir = std::env::temp_dir().join(format!("p7_ps_history_{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&dir);
		let files = crate::history::prepare(&dir, "tester", 3, 1_000_000_000_000).expect("files");
		let launch = Launch::plain(&pick_shell("")).with_history(Some(&files));
		let (mut session, mut output) = Session::spawn(&launch, 80, 24).unwrap();
		session.write_input(b"Write-Output (7*191)\r\n").unwrap();
		session
			.write_input(b"Write-Output 'my password is 1'\r\n")
			.unwrap();
		session.write_input(b"Write-Output (8*167)\r\n").unwrap();
		// 1336 = 8*167 shows only after the previous prompt wrote its log line.
		let _ = read_until(&mut session, &mut output, |text| {
			String::from_utf8_lossy(text).contains("1336")
		})
		.await;
		// One more prompt so the last command is logged too. 再等一個提示字元，最後一個指令才會被記下
		session.write_input(b"\r\n").unwrap();
		tokio::time::sleep(Duration::from_secs(2)).await;
		let log = std::fs::read_to_string(&files.log).unwrap_or_default();
		drop(session);
		let _ = std::fs::remove_dir_all(&dir);
		assert!(log.contains("Write-Output (7*191)"), "log was: {log}");
		assert!(log.contains("Write-Output (8*167)"), "log was: {log}");
		assert!(!log.to_lowercase().contains("password"), "log was: {log}");
	}

	/// Piping Chinese to a native pager (more.com, as Get-Help does) must not turn into garbage.
	/// 把中文用管線交給原生分頁程式（more.com，Get-Help 就是這樣），不能變成亂碼。
	#[cfg(windows)]
	#[tokio::test]
	async fn powershell_pipes_chinese_to_native_programs_without_garbage() {
		// with_history(None) applies the startup script. with_history(None) 會套用啟動腳本。
		let launch = Launch::plain(&pick_shell("")).with_history(None);
		let (mut session, mut output) = Session::spawn(&launch, 100, 24).unwrap();
		// Through `more`, the same path `Get-Help` uses. 走 more.com，與 `Get-Help` 同一條路。
		session
			.write_input("('繁體' + '中文測試') | more\r\n".as_bytes())
			.unwrap();
		// The typed line splits the text in two, so a match can only come from the real output.
		let (found, collected) = read_until(&mut session, &mut output, |text| {
			String::from_utf8_lossy(text).contains("繁體中文測試")
		})
		.await;
		assert!(found, "output was: {}", String::from_utf8_lossy(&collected));
	}

	/// A full-screen program (vim) must get the alternate screen, which only a real terminal gives.
	/// 全螢幕程式（vim）要拿到替代畫面，只有真終端機才給得出來。
	#[tokio::test]
	async fn full_screen_program_gets_the_alternate_screen() {
		if find_in_path("vim").is_none() {
			return;
		}
		let launch = Launch::plain(&pick_shell(""));
		let (mut session, mut output) = Session::spawn(&launch, 100, 30).unwrap();
		session.write_input(b"vim -u NONE\r\n").unwrap();
		let (found, collected) = read_until(&mut session, &mut output, |text| {
			text.windows(8).any(|part| part == b"\x1b[?1049h")
		})
		.await;
		let _ = session.write_input(b"\x1b:q!\r");
		assert!(found, "output was: {}", String::from_utf8_lossy(&collected));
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
