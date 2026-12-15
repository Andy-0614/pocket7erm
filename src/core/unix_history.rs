// rust 1.96
// Command history for bash and zsh, the same idea as the PowerShell version in terminal.rs.
// bash 與 zsh 的指令紀錄，做法與 terminal.rs 裡的 PowerShell 版相同。
//
// Every command is appended to a JSON-lines log (`{"ts":...,"line":"..."}`) that history.rs prunes by age.
// Lines that look like secrets are never saved. The shell's own up-arrow list lives in the "recall" file.
// 每個指令追加到 JSON 行紀錄（`{"ts":...,"line":"..."}`），由 history.rs 依天數清理。
// 看起來像密碼的行不存。shell 自己的上方向鍵清單放在 recall 檔。

use std::env;
use std::path::{Path, PathBuf};

use crate::history::HistoryFiles;

/// Name of the shell program without folder and extension, lower case.
/// 不含資料夾與副檔名的 shell 名稱（小寫）。
pub fn shell_name(shell: &str) -> String {
	Path::new(shell)
		.file_stem()
		.map(|stem| stem.to_string_lossy().to_ascii_lowercase())
		.unwrap_or_default()
}

/// Single-quote a path for a POSIX shell. 把路徑包成 POSIX shell 的單引號字串。
fn sh_quote(path: &Path) -> String {
	format!("'{}'", path.display().to_string().replace('\'', "'\\''"))
}

/// bash code that runs before every prompt: report the folder (OSC 7), then append the last command to the log.
/// The first prompt only records the current history number, so commands loaded from the recall file are
/// not logged again with a new time.
/// bash 每次顯示提示字元前跑的程式：回報資料夾（OSC 7），再把上一個指令追加到紀錄。
/// 第一次只記下目前的歷史編號，避免從 recall 檔載入的舊指令又被記一次新時間。
const BASH_PROMPT: &str = r#"printf '\033]7;file://%s%s\033\\' "$HOSTNAME" "$PWD"; __p7h=$(HISTTIMEFORMAT= history 1); __p7h=${__p7h#"${__p7h%%[![:space:]]*}"}; __p7i=${__p7h%%[[:space:]]*}; __p7l=${__p7h#"$__p7i"}; __p7l=${__p7l#"${__p7l%%[![:space:]]*}"}; if [ -z "${__p7s+x}" ]; then __p7s=1; __p7_last=$__p7i; elif [ "$__p7i" != "$__p7_last" ] && [ -n "$__p7l" ]; then __p7_last=$__p7i; case "$(printf %s "$__p7l" | tr A-Z a-z)" in *password*|*asplaintext*|*token*|*apikey*|*secret*) ;; *) __p7e=${__p7l//\\/\\\\}; __p7e=${__p7e//\"/\\\"}; __p7e=${__p7e//$'\t'/\\t}; __p7e=${__p7e//$'\n'/\\n}; printf '{"ts":%s,"line":"%s"}\n' "$(date +%s)" "$__p7e" >> @LOG@ ;; esac; fi; history -a"#;

/// zsh startup file: load the user's own .zshrc first, then add the history hooks.
/// zsh 啟動檔：先載入使用者自己的 .zshrc，再加上紀錄用的 hook。
const ZSHRC: &str = r#"# pocket7erm: load the user's own .zshrc first, then add command history.
[ -f "${P7_ZDOTDIR:-$HOME}/.zshrc" ] && source "${P7_ZDOTDIR:-$HOME}/.zshrc"
HISTFILE=@RECALL@; HISTSIZE=5000; SAVEHIST=5000; setopt INC_APPEND_HISTORY
zmodload zsh/datetime 2>/dev/null
__p7_pre() { local l=$1 e; case ${l:l} in *password*|*asplaintext*|*token*|*apikey*|*secret*) return;; esac
  e=${l//\\/\\\\}; e=${e//\"/\\\"}; e=${e//$'\t'/\\t}; e=${e//$'\n'/\\n}
  print -r -- "{\"ts\":$EPOCHSECONDS,\"line\":\"$e\"}" >> @LOG@; }
__p7_cwd() { printf '\033]7;file://%s%s\033\\' "$HOST" "$PWD"; }
autoload -Uz add-zsh-hook; add-zsh-hook preexec __p7_pre; add-zsh-hook precmd __p7_cwd
export ZDOTDIR="${P7_ZDOTDIR:-$HOME}"
"#;

/// zsh reads .zshenv from ZDOTDIR too, so ours loads the user's own first.
/// zsh 也會從 ZDOTDIR 讀 .zshenv，所以我們的先載入使用者自己的。
const ZSHENV: &str = r#"[ -f "${P7_ZDOTDIR:-$HOME}/.zshenv" ] && source "${P7_ZDOTDIR:-$HOME}/.zshenv"
"#;

/// The PROMPT_COMMAND text for bash, with the log path filled in.
/// bash 的 PROMPT_COMMAND 內容，已填入紀錄檔路徑。
pub fn bash_prompt_command(log: &Path) -> String {
	BASH_PROMPT.replace("@LOG@", &sh_quote(log))
}

/// The two zsh startup files, with paths filled in. 兩個 zsh 啟動檔，已填入路徑。
pub fn zsh_files(files: &HistoryFiles) -> (String, String) {
	let rc = ZSHRC
		.replace("@RECALL@", &sh_quote(&files.recall))
		.replace("@LOG@", &sh_quote(&files.log));
	(ZSHENV.to_string(), rc)
}

/// Write the zsh startup files next to the history files and return that folder.
/// 把 zsh 啟動檔寫在紀錄檔旁邊，回傳那個資料夾。
fn write_zsh_dir(files: &HistoryFiles) -> Option<PathBuf> {
	let dir: PathBuf = files.recall.parent()?.join("zsh");
	std::fs::create_dir_all(&dir).ok()?;
	let (env_file, rc_file) = zsh_files(files);
	std::fs::write(dir.join(".zshenv"), env_file).ok()?;
	std::fs::write(dir.join(".zshrc"), rc_file).ok()?;
	Some(dir)
}

/// Environment variables that make bash and zsh remember commands. Empty for other shells.
/// With history off, bash saves nothing (HISTFILE=/dev/null).
/// 讓 bash 與 zsh 記住指令的環境變數，其他 shell 回傳空的。紀錄關閉時 bash 什麼都不存（HISTFILE=/dev/null）。
pub fn unix_history_env(shell: &str, files: Option<&HistoryFiles>) -> Vec<(String, String)> {
	let name: String = shell_name(shell);
	let mut vars: Vec<(String, String)> = Vec::new();
	if name == "bash" {
		match files {
			Some(files) => {
				vars.push(("HISTFILE".to_string(), files.recall.display().to_string()));
				vars.push((
					"PROMPT_COMMAND".to_string(),
					bash_prompt_command(&files.log),
				));
			}
			None => vars.push(("HISTFILE".to_string(), "/dev/null".to_string())),
		}
	} else if name == "zsh"
		&& let Some(files) = files
		&& let Some(dir) = write_zsh_dir(files)
	{
		let original: String = env::var("ZDOTDIR")
			.or_else(|_| env::var("HOME"))
			.unwrap_or_default();
		vars.push(("P7_ZDOTDIR".to_string(), original));
		vars.push(("ZDOTDIR".to_string(), dir.display().to_string()));
	}
	vars
}

#[cfg(test)]
mod tests {
	use super::*;

	fn files(dir: &Path) -> HistoryFiles {
		HistoryFiles {
			log: dir.join("u.jsonl"),
			recall: dir.join("u.txt"),
		}
	}

	#[test]
	fn only_bash_and_zsh_get_history_variables() {
		let dir = std::env::temp_dir().join(format!("p7_unix_hist_a_{}", std::process::id()));
		std::fs::create_dir_all(&dir).unwrap();
		let files = files(&dir);
		assert!(unix_history_env("pwsh", Some(&files)).is_empty());
		assert!(unix_history_env("/bin/fish", Some(&files)).is_empty());
		let bash = unix_history_env("/usr/bin/bash", Some(&files));
		assert!(bash.iter().any(|(key, _)| key == "PROMPT_COMMAND"));
		assert!(bash.iter().any(|(key, _)| key == "HISTFILE"));
		let off = unix_history_env("bash", None);
		assert_eq!(off, vec![("HISTFILE".to_string(), "/dev/null".to_string())]);
		let zsh = unix_history_env("/bin/zsh", Some(&files));
		assert!(zsh.iter().any(|(key, _)| key == "ZDOTDIR"));
		assert!(dir.join("zsh").join(".zshrc").exists());
		let _ = std::fs::remove_dir_all(&dir);
	}

	#[test]
	fn quotes_survive_in_paths() {
		assert_eq!(sh_quote(Path::new("/a b/it's")), "'/a b/it'\\''s'");
	}

	/// Run real bash with the generated PROMPT_COMMAND: typed commands are logged, secret-looking ones and
	/// commands loaded from the recall file are not.
	/// 用真的 bash 跑產生的 PROMPT_COMMAND：打過的指令會記，像密碼的與從 recall 載入的舊指令不記。
	#[test]
	fn real_bash_logs_commands_but_not_secrets() {
		let Some(bash) = crate::terminal::find_in_path("bash") else {
			return;
		};
		let dir = std::env::temp_dir().join(format!("p7_unix_hist_b_{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&dir);
		std::fs::create_dir_all(&dir).unwrap();
		let files = files(&dir);
		std::fs::write(&files.recall, "echo old_command\n").unwrap();
		let script =
			"echo first_cmd\necho 'my password is 1'\necho \"quote\\\"d\\tab\"\necho 繁體\n";
		let mut command = std::process::Command::new(bash);
		command
			.args(["--norc", "--noprofile", "-i"])
			.env("HISTFILE", &files.recall)
			.env("PROMPT_COMMAND", bash_prompt_command(&files.log))
			.env("TERM", "dumb")
			.stdin(std::process::Stdio::piped())
			.stdout(std::process::Stdio::null())
			.stderr(std::process::Stdio::null());
		let mut child = command.spawn().expect("bash");
		{
			use std::io::Write;
			let stdin = child.stdin.as_mut().unwrap();
			stdin.write_all(script.as_bytes()).unwrap();
		}
		let _ = child.wait();
		let log = std::fs::read_to_string(&files.log).unwrap_or_default();
		assert!(log.contains("first_cmd"), "log was: {log}");
		assert!(!log.contains("password"), "log was: {log}");
		assert!(!log.contains("old_command"), "log was: {log}");
		assert!(log.contains("繁體"), "log was: {log}");
		for line in log.lines() {
			assert!(
				line.starts_with("{\"ts\":") && line.ends_with("\"}"),
				"bad line: {line}"
			);
		}
		let _ = std::fs::remove_dir_all(&dir);
	}
}
