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
