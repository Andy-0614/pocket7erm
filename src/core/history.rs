// rust 1.96 + serde_json 1
// Command history: keep the commands each user typed for a few days (default 3), then forget them.
// 指令紀錄：把每個使用者下過的指令保留幾天（預設 3 天），過期就忘掉。
//
// The shell itself stays real: when it ends, it is gone. Only the typed commands are remembered,
// in a plain log next to the config file. Lines that look like secrets are never saved.
// shell 本身照真實狀態：結束就是結束。只有下過的指令會被記住，存在設定檔旁邊的純文字紀錄裡。
// 看起來像密碼的指令一律不存。

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Default number of days to keep commands. 指令預設保留的天數
pub const DEFAULT_DAYS: u32 = 3;
/// Longest allowed setting. 設定值上限
pub const MAX_DAYS: u32 = 365;
const SECONDS_PER_DAY: i64 = 86_400;

/// One remembered command. 一筆被記住的指令
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
	/// Unix time in seconds. Unix 時間（秒）
	pub ts: i64,
	pub line: String,
}

/// The two files of one user. 一個使用者的兩個檔案
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryFiles {
	/// Log the shell appends to, one JSON object per line. shell 一行一筆 JSON 追加的紀錄
	pub log: PathBuf,
	/// Plain list the shell loads for the up-arrow key. shell 載入給上方向鍵用的純文字清單
	pub recall: PathBuf,
}

/// Words that mean the line probably holds a secret. Same list as the PowerShell side.
/// 表示這行可能含密碼的字眼。與 PowerShell 那邊同一份清單。
const SECRET_WORDS: [&str; 4] = ["password", "asplaintext", "token", "apikey"];

/// True when the command should never be saved. 這行指令不可存下來時回傳 true
pub fn is_sensitive(line: &str) -> bool {
	let lower = line.to_lowercase();
	lower.contains("secret") || SECRET_WORDS.iter().any(|word| lower.contains(word))
}

/// Read the log text. Bad lines and a leading BOM are skipped, never an error.
/// 讀紀錄文字。壞掉的行與開頭的 BOM 直接略過，不算錯誤。
pub fn parse_log(text: &str) -> Vec<Entry> {
	let mut entries: Vec<Entry> = Vec::new();
	for raw in text.trim_start_matches('\u{feff}').lines() {
		let line = raw.trim_start_matches('\u{feff}').trim();
		if line.is_empty() {
			continue;
		}
		if let Ok(entry) = serde_json::from_str::<Entry>(line) {
			entries.push(entry);
		}
	}
	entries
}

/// Keep only what is newer than `days` days, and drop secret-looking lines. 0 days keeps nothing.
/// 只留 `days` 天內的紀錄，並丟掉像密碼的行。0 天代表什麼都不留。
pub fn prune(entries: Vec<Entry>, now: i64, days: u32) -> Vec<Entry> {
	if days == 0 {
		return Vec::new();
	}
	let oldest = now - i64::from(days.min(MAX_DAYS)) * SECONDS_PER_DAY;
	let mut kept: Vec<Entry> = Vec::new();
	for entry in entries {
		if entry.ts >= oldest && !entry.line.trim().is_empty() && !is_sensitive(&entry.line) {
			kept.push(entry);
		}
	}
	kept
}

fn to_log_text(entries: &[Entry]) -> String {
	let mut text = String::new();
	for entry in entries {
		if let Ok(json) = serde_json::to_string(entry) {
			text.push_str(&json);
			text.push('\n');
		}
	}
	text
}

/// The up-arrow list: one command per line, oldest first. Multi-line commands are left out.
/// 上方向鍵的清單：一行一個指令，舊的在前。多行指令不放進去。
pub fn recall_text(entries: &[Entry]) -> String {
	let mut text = String::new();
	for entry in entries {
		if !entry.line.contains('\n') && !entry.line.contains('\r') {
			text.push_str(&entry.line);
			text.push('\n');
		}
	}
	text
}

/// A file-name-safe version of the user name. 可安全當檔名的使用者名稱
fn safe_name(user: &str) -> String {
	let mut name = String::new();
	for ch in user.chars() {
		if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
			name.push(ch);
		} else {
			name.push('_');
		}
	}
	if name.is_empty() {
		"user".to_string()
	} else {
		name
	}
}

/// Paths for one user. 一個使用者的檔案路徑
pub fn files_for(dir: &Path, user: &str) -> HistoryFiles {
	let name = safe_name(user);
	HistoryFiles {
		log: dir.join(format!("{name}.jsonl")),
		recall: dir.join(format!("{name}.txt")),
	}
}

/// Before a shell starts: drop expired commands from the log and rebuild the up-arrow list.
/// With 0 days both files are deleted and None comes back, so nothing is remembered.
/// shell 啟動前：把過期的指令從紀錄裡拿掉，並重建上方向鍵清單。
/// 0 天時兩個檔案都刪掉並回傳 None，什麼都不記。
pub fn prepare(dir: &Path, user: &str, days: u32, now: i64) -> Option<HistoryFiles> {
	let files = files_for(dir, user);
	if days == 0 {
		let _ = fs::remove_file(&files.log);
		let _ = fs::remove_file(&files.recall);
		return None;
	}
	fs::create_dir_all(dir).ok()?;
	let text = fs::read_to_string(&files.log).unwrap_or_default();
	let kept = prune(parse_log(&text), now, days);
	fs::write(&files.log, to_log_text(&kept)).ok()?;
	fs::write(&files.recall, recall_text(&kept)).ok()?;
	Some(files)
}

#[cfg(test)]
mod tests {
	use super::*;

	fn entry(ts: i64, line: &str) -> Entry {
		Entry {
			ts,
			line: line.to_string(),
		}
	}

	#[test]
	fn old_commands_expire_after_the_chosen_days() {
		let now = 10 * SECONDS_PER_DAY;
		let entries = vec![
			entry(now - 4 * SECONDS_PER_DAY, "old"),
			entry(now - 2 * SECONDS_PER_DAY, "recent"),
			entry(now, "now"),
		];
		let kept = prune(entries.clone(), now, 3);
		assert_eq!(
			kept,
			vec![
				entry(now - 2 * SECONDS_PER_DAY, "recent"),
				entry(now, "now")
			]
		);
		assert_eq!(prune(entries.clone(), now, 7).len(), 3);
		assert!(prune(entries, now, 0).is_empty());
	}

	#[test]
	fn secret_looking_lines_are_never_kept() {
		assert!(is_sensitive("$env:API_TOKEN = 'x'"));
		assert!(is_sensitive("ConvertTo-SecureString 'a' -AsPlainText"));
		assert!(is_sensitive("echo MySecret"));
		assert!(!is_sensitive("git status"));
		let kept = prune(
			vec![entry(5, "git status"), entry(5, "set PASSWORD=1")],
			5,
			3,
		);
		assert_eq!(kept, vec![entry(5, "git status")]);
	}

	#[test]
	fn log_survives_bom_and_bad_lines() {
		let text =
			"\u{feff}{\"ts\":1,\"line\":\"ls\"}\nnot json\n\n{\"ts\":2,\"line\":\"cd ..\"}\n";
		assert_eq!(parse_log(text), vec![entry(1, "ls"), entry(2, "cd ..")]);
	}

	#[test]
	fn recall_list_skips_multi_line_commands() {
		let entries = vec![
			entry(1, "ls"),
			entry(2, "if ($x) {\n  1\n}"),
			entry(3, "pwd"),
		];
		assert_eq!(recall_text(&entries), "ls\npwd\n");
	}

	#[test]
	fn prepare_rewrites_files_and_zero_days_deletes_them() {
		let dir = std::env::temp_dir().join(format!("p7_history_test_{}", std::process::id()));
		let _ = fs::remove_dir_all(&dir);
		let files = files_for(&dir, "An dy/x");
		assert!(files.log.ends_with("An_dy_x.jsonl"));
		fs::create_dir_all(&dir).expect("dir");
		let now = 100 * SECONDS_PER_DAY;
		let log = to_log_text(&[entry(now - 5 * SECONDS_PER_DAY, "old"), entry(now, "fresh")]);
		fs::write(&files.log, log).expect("write");
		let ready = prepare(&dir, "An dy/x", 3, now).expect("prepared");
		assert_eq!(fs::read_to_string(&ready.recall).expect("read"), "fresh\n");
		assert_eq!(
			parse_log(&fs::read_to_string(&ready.log).expect("read")).len(),
			1
		);
		assert!(prepare(&dir, "An dy/x", 0, now).is_none());
		assert!(!files.log.exists() && !files.recall.exists());
		let _ = fs::remove_dir_all(&dir);
	}
}
