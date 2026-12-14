// rust 1.96
// 沒有 PTY 的終端機要自己處理「打字」：密碼輸入（不顯示）與一般行編輯（顯示、退格、Enter 送出）。
// 只有 Windows 的「切換使用者」終端機用到，其他平台只跑測試。
#![cfg_attr(not(windows), allow(dead_code))]
// 這裡只做純邏輯：吃進按鍵字串，吐出「要顯示的位元組」與「完成的一行」，方便測試。

/// 處理完一批按鍵後的結果。
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Edit {
	/// 要寫到畫面上的位元組
	pub echo: Vec<u8>,
	/// 按了 Enter 完成的行（不含換行）
	pub lines: Vec<String>,
	/// 按了 Ctrl+C
	pub interrupted: bool,
}

/// 一行輸入的編輯器。secret 為 true 時不顯示輸入的字（密碼）。
pub struct LineEditor {
	secret: bool,
	typed: String,
	in_escape: bool,
}

impl LineEditor {
	pub fn new(secret: bool) -> LineEditor {
		LineEditor {
			secret,
			typed: String::new(),
			in_escape: false,
		}
	}

	/// 清掉畫面上已經顯示的輸入（一般行才有顯示）。
	fn erase_visible(&self) -> Vec<u8> {
		if self.secret || self.typed.is_empty() {
			return Vec::new();
		}
		let mut out: Vec<u8> = Vec::new();
		for ch in self.typed.chars() {
			let width: usize = if ch.is_ascii() { 1 } else { 2 };
			out.extend(std::iter::repeat_n(0x08, width));
		}
		out.extend_from_slice(b"\x1b[K");
		out
	}

	pub fn feed(&mut self, input: &str) -> Edit {
		let mut edit = Edit::default();
		for ch in input.chars() {
			if self.in_escape {
				// 方向鍵等跳脫序列：吃到結尾字母為止，整段忽略
				if ch.is_ascii_alphabetic() || ch == '~' {
					self.in_escape = false;
				}
				continue;
			}
			match ch {
				'\x1b' => self.in_escape = true,
				'\r' | '\n' => {
					edit.echo.extend(self.erase_visible());
					edit.lines.push(std::mem::take(&mut self.typed));
				}
				'\x7f' | '\x08' => {
					if let Some(removed) = self.typed.pop()
						&& !self.secret
					{
						let width: usize = if removed.is_ascii() { 1 } else { 2 };
						edit.echo.extend(std::iter::repeat_n(0x08, width));
						edit.echo.extend(std::iter::repeat_n(b' ', width));
						edit.echo.extend(std::iter::repeat_n(0x08, width));
					}
				}
				'\x03' => {
					edit.echo.extend(self.erase_visible());
					self.typed.clear();
					edit.interrupted = true;
				}
				c if c.is_control() => {}
				c => {
					self.typed.push(c);
					if !self.secret {
						let mut buffer = [0u8; 4];
						edit.echo
							.extend_from_slice(c.encode_utf8(&mut buffer).as_bytes());
					}
				}
			}
		}
		edit
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn secret_input_is_not_echoed_and_line_is_returned() {
		let mut editor = LineEditor::new(true);
		let edit = editor.feed("abc\r");
		assert!(edit.echo.is_empty());
		assert_eq!(edit.lines, vec!["abc"]);
	}

	#[test]
	fn backspace_removes_last_char() {
		let mut editor = LineEditor::new(true);
		let edit = editor.feed("abx\x7fc\r");
		assert_eq!(edit.lines, vec!["abc"]);
	}

	#[test]
	fn normal_line_echoes_then_erases_on_enter() {
		let mut editor = LineEditor::new(false);
		let typing = editor.feed("ls");
		assert_eq!(typing.echo, b"ls");
		let done = editor.feed("\r");
		assert_eq!(done.lines, vec!["ls"]);
		assert_eq!(done.echo, b"\x08\x08\x1b[K");
	}

	#[test]
	fn arrow_keys_are_ignored() {
		let mut editor = LineEditor::new(false);
		let edit = editor.feed("a\x1b[Ab\r");
		assert_eq!(edit.lines, vec!["ab"]);
	}

	#[test]
	fn ctrl_c_clears_line() {
		let mut editor = LineEditor::new(true);
		let edit = editor.feed("abc\x03");
		assert!(edit.interrupted);
		let after = editor.feed("x\r");
		assert_eq!(after.lines, vec!["x"]);
	}
}
