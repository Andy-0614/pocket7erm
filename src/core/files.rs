// rust 1.96 + serde 1.0
// File transfer core: browse, download, upload, make folder, rename and delete inside ONE folder.
// 檔案傳輸核心：只在「一個資料夾」裡瀏覽、下載、上傳、建資料夾、改名與刪除。
//
// Like sftp, but fenced in. Every path from the phone is relative to the transfer folder and is
// checked name by name, then checked again against the real location on disk (symlinks and
// junctions must not lead out). Nothing here knows about HTTP or windows.
// 像 sftp，但關在圍欄裡。手機給的路徑一律相對於傳輸資料夾，逐段檢查名稱，再用硬碟上的真實位置檢查一次
// （符號連結與 junction 不能通到外面）。這裡不知道 HTTP，也不知道視窗。

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::Serialize;

/// Largest upload accepted, 2 GiB. 單次上傳大小上限，2 GiB
pub const MAX_UPLOAD_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Suffix of a file still being uploaded. Hidden from the list, and no name may end with it.
/// 上傳中的檔案後綴。不出現在清單，也沒有任何名稱可以用它結尾。
pub const PART_SUFFIX: &str = ".p7part";
/// Longest name in bytes, the limit of common file systems. 名稱最長位元組數，一般檔案系統的上限
const MAX_NAME_BYTES: usize = 255;
/// Deepest folder level. 資料夾最深層數
const MAX_DEPTH: usize = 32;
/// Most entries in one listing. 單次清單最多幾筆
const MAX_ENTRIES: usize = 5000;
/// How many "name (1)" style tries before giving up. 重名時試到「名稱 (1)」幾號就放棄
const MAX_SUFFIX_TRIES: u32 = 999;
/// Device names Windows refuses as file names. Blocked on every system so a folder is portable.
/// Windows 不接受的裝置名稱。每個系統都擋，資料夾才能通用。
const RESERVED_NAMES: [&str; 22] = [
	"CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
	"COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Why an operation was refused. The code goes to the phone, the text to the log.
/// 操作被拒絕的原因。代碼給手機，文字給日誌。
#[derive(Debug, PartialEq, Eq)]
pub enum FileError {
	BadPath,
	NotFound,
	Exists,
	NotDir,
	IsDir,
	NotEmpty,
	TooBig,
	Io(String),
}

impl FileError {
	/// Stable short code, the phone page turns it into its own language.
	/// 固定的短代碼，手機頁面自己轉成對應語言。
	pub fn code(&self) -> &'static str {
		match self {
			FileError::BadPath => "bad_path",
			FileError::NotFound => "not_found",
			FileError::Exists => "exists",
			FileError::NotDir => "not_dir",
			FileError::IsDir => "is_dir",
			FileError::NotEmpty => "not_empty",
			FileError::TooBig => "too_big",
			FileError::Io(_) => "io",
		}
	}
}

impl From<io::Error> for FileError {
	fn from(error: io::Error) -> FileError {
		match error.kind() {
			io::ErrorKind::NotFound => FileError::NotFound,
			io::ErrorKind::AlreadyExists => FileError::Exists,
			io::ErrorKind::DirectoryNotEmpty => FileError::NotEmpty,
			_ => FileError::Io(error.to_string()),
		}
	}
}

/// One line of a folder listing. 資料夾清單的一列
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Entry {
	pub name: String,
	pub dir: bool,
	pub size: u64,
	/// Seconds since 1970, 0 when unknown. 自 1970 起的秒數，不明為 0
	pub modified: u64,
}

/// Default transfer folder: Downloads/pocket7erm under the home folder. Pure so it can be tested.
/// 預設傳輸資料夾：家目錄下的 Downloads/pocket7erm。寫成純函式方便測試。
pub fn default_dir(home: Option<String>) -> Option<PathBuf> {
	let home: String = home.filter(|value| !value.is_empty())?;
	Some(PathBuf::from(home).join("Downloads").join("pocket7erm"))
}

/// True when `name` is one safe file or folder name. 這個名稱是不是一個安全的檔名或資料夾名
pub fn safe_name(name: &str) -> bool {
	if name.is_empty() || name.len() > MAX_NAME_BYTES {
		return false;
	}
	if name.ends_with('.') || name.ends_with(' ') || name.starts_with(' ') {
		return false;
	}
	if name.ends_with(PART_SUFFIX) {
		return false;
	}
	for character in name.chars() {
		let forbidden: bool = character.is_control()
			|| matches!(
				character,
				'/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'
			);
		if forbidden {
			return false;
		}
	}
	// "CON.txt" is reserved too: only the part before the first dot counts.
	// 「CON.txt」也是保留字：只看第一個點之前的部分。
	let stem: String = name.split('.').next().unwrap_or("").to_ascii_uppercase();
	!RESERVED_NAMES.contains(&stem.as_str())
}

/// Split a path from the phone into safe names. `/`, empty parts and `.` are skipped,
/// everything else (`..`, `\`, `C:`, reserved names) refuses the whole path.
/// 把手機給的路徑切成安全的名稱。`/`、空段與 `.` 略過，其餘（`..`、`\`、`C:`、保留字）整條拒絕。
pub fn split_path(path: &str) -> Result<Vec<&str>, FileError> {
	let mut parts: Vec<&str> = Vec::new();
	for part in path.split('/') {
		if part.is_empty() || part == "." {
			continue;
		}
		if !safe_name(part) {
			return Err(FileError::BadPath);
		}
		parts.push(part);
	}
	if parts.len() > MAX_DEPTH {
		return Err(FileError::BadPath);
	}
	Ok(parts)
}

/// "name.ext" and 3 give "name (3).ext". 「name.ext」加 3 變成「name (3).ext」
fn numbered(name: &str, number: u32) -> String {
	match name.rfind('.') {
		Some(dot) if dot > 0 => format!("{} ({number}){}", &name[..dot], &name[dot..]),
		_ => format!("{name} ({number})"),
	}
}

/// The fenced folder. 圍欄裡的資料夾。
pub struct Sandbox {
	root: PathBuf,
}

impl Sandbox {
	/// Create the folder when missing and fence it in. 資料夾不存在就建立，再圍起來。
	pub fn open(folder: &Path) -> Result<Sandbox, FileError> {
		fs::create_dir_all(folder)?;
		let root: PathBuf = fs::canonicalize(folder)?;
		Ok(Sandbox { root })
	}

	/// True when `path` (or its nearest existing parent) really lies inside the folder.
	/// `path` 本身或最近的現有上層，在硬碟上的真實位置是否真的在資料夾裡。
	fn inside(&self, path: &Path) -> bool {
		let mut probe: PathBuf = path.to_path_buf();
		loop {
			if let Ok(real) = fs::canonicalize(&probe) {
				return real.starts_with(&self.root);
			}
			if !probe.pop() {
				return false;
			}
		}
	}

	/// Turn a phone path into a real path inside the folder, or refuse it.
	/// 把手機給的路徑變成資料夾裡的真實路徑，不行就拒絕。
	pub fn resolve(&self, path: &str) -> Result<PathBuf, FileError> {
		let mut full: PathBuf = self.root.clone();
		for part in split_path(path)? {
			full.push(part);
		}
		if !self.inside(&full) {
			return Err(FileError::BadPath);
		}
		Ok(full)
	}

	/// Like `resolve`, but the folder itself is not allowed (nothing to rename or delete).
	/// 與 `resolve` 相同，但不接受資料夾本身（沒有東西可改名或刪除）。
	fn resolve_inner(&self, path: &str) -> Result<PathBuf, FileError> {
		if split_path(path)?.is_empty() {
			return Err(FileError::BadPath);
		}
		self.resolve(path)
	}

	/// List one folder: folders first, then files, each sorted by name. Links are left out.
	/// 列出一個資料夾：先資料夾後檔案，各自按名稱排序。連結不列。
	pub fn list(&self, path: &str) -> Result<Vec<Entry>, FileError> {
		let folder: PathBuf = self.resolve(path)?;
		if !folder.is_dir() {
			return Err(FileError::NotDir);
		}
		let mut entries: Vec<Entry> = Vec::new();
		for item in fs::read_dir(&folder)? {
			let item = item?;
			let Some(name) = item.file_name().to_str().map(str::to_string) else {
				continue;
			};
			if !safe_name(&name) {
				continue;
			}
			let kind = item.file_type()?;
			if kind.is_symlink() || !self.inside(&item.path()) {
				continue;
			}
			let info = item.metadata()?;
			let modified: u64 = info
				.modified()
				.ok()
				.and_then(|time| time.duration_since(UNIX_EPOCH).ok())
				.map_or(0, |span| span.as_secs());
			entries.push(Entry {
				name,
				dir: kind.is_dir(),
				size: info.len(),
				modified,
			});
			if entries.len() >= MAX_ENTRIES {
				break;
			}
		}
		entries.sort_by(|left, right| {
			right
				.dir
				.cmp(&left.dir)
				.then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
		});
		Ok(entries)
	}

	/// Path and size of a file to download. 要下載的檔案路徑與大小。
	pub fn download(&self, path: &str) -> Result<(PathBuf, u64), FileError> {
		let file: PathBuf = self.resolve_inner(path)?;
		let info = fs::metadata(&file)?;
		if info.is_dir() {
			return Err(FileError::IsDir);
		}
		Ok((file, info.len()))
	}

	/// Make one new folder. The parent must already exist. 建一個新資料夾，上層必須已存在。
	pub fn make_dir(&self, path: &str) -> Result<(), FileError> {
		let folder: PathBuf = self.resolve_inner(path)?;
		fs::create_dir(&folder)?;
		Ok(())
	}

	/// Rename inside the same folder. A name that is taken is refused, never overwritten.
	/// 在同一個資料夾內改名。名稱被占用就拒絕，不覆蓋。
	pub fn rename(&self, path: &str, new_name: &str) -> Result<(), FileError> {
		let from: PathBuf = self.resolve_inner(path)?;
		if !safe_name(new_name) {
			return Err(FileError::BadPath);
		}
		let Some(parent) = from.parent() else {
			return Err(FileError::BadPath);
		};
		let to: PathBuf = parent.join(new_name);
		if fs::symlink_metadata(&to).is_ok() {
			return Err(FileError::Exists);
		}
		fs::rename(&from, &to)?;
		Ok(())
	}

	/// Delete a file or an EMPTY folder, like sftp rm and rmdir. 刪檔案或「空」資料夾，像 sftp 的 rm 與 rmdir。
	pub fn remove(&self, path: &str) -> Result<(), FileError> {
		let target: PathBuf = self.resolve_inner(path)?;
		let info = fs::symlink_metadata(&target)?;
		if info.is_dir() {
			fs::remove_dir(&target)?;
		} else {
			fs::remove_file(&target)?;
		}
		Ok(())
	}

	/// Where an upload goes: (final path, temporary path). A taken name becomes "name (1)".
	/// The temporary file carries PART_SUFFIX, so a broken upload never looks like a real file.
	/// 上傳要寫到哪：（最終路徑，暫存路徑）。名稱被占用就改成「name (1)」。
	/// 暫存檔帶 PART_SUFFIX，中斷的上傳不會被當成真的檔案。
	pub fn upload_target(&self, folder: &str, name: &str) -> Result<(PathBuf, PathBuf), FileError> {
		let parent: PathBuf = self.resolve(folder)?;
		if !parent.is_dir() {
			return Err(FileError::NotDir);
		}
		if !safe_name(name) {
			return Err(FileError::BadPath);
		}
		let mut chosen: String = name.to_string();
		let mut number: u32 = 0;
		while fs::symlink_metadata(parent.join(&chosen)).is_ok() {
			number += 1;
			if number > MAX_SUFFIX_TRIES {
				return Err(FileError::Exists);
			}
			chosen = numbered(name, number);
		}
		if !safe_name(&chosen) {
			return Err(FileError::BadPath);
		}
		let part: PathBuf = parent.join(format!("{chosen}{PART_SUFFIX}"));
		Ok((parent.join(&chosen), part))
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// A fresh empty folder under the system temp folder. 系統暫存資料夾底下全新的空資料夾。
	fn fresh(tag: &str) -> PathBuf {
		let dir: PathBuf =
			std::env::temp_dir().join(format!("pocket7erm-files-{}-{tag}", std::process::id()));
		let _ = fs::remove_dir_all(&dir);
		dir
	}

	#[test]
	fn names_that_escape_or_confuse_are_refused() {
		for bad in [
			"",
			".",
			"..",
			"a/b",
			"a\\b",
			"C:",
			"a:b",
			"x*",
			"q?",
			"a|b",
			"con",
			"NUL.txt",
			"Com1",
			"end.",
			"end ",
			" lead",
			"up.p7part",
			"tab\tname",
		] {
			assert!(!safe_name(bad), "{bad:?} should be refused");
		}
		for good in [
			"a.txt",
			"報告 最終版.pdf",
			"photo (1).jpg",
			".gitignore",
			"CONSOLE",
		] {
			assert!(safe_name(good), "{good:?} should be allowed");
		}
	}

	#[test]
	fn paths_with_dotdot_or_drive_letters_are_refused() {
		for bad in [
			"../x",
			"a/../../x",
			"/a/../b",
			"..\\x",
			"C:/Windows",
			"a/C:/b",
		] {
			assert_eq!(split_path(bad), Err(FileError::BadPath), "{bad:?}");
		}
		assert_eq!(split_path("/a//./b/"), Ok(vec!["a", "b"]));
		assert_eq!(split_path(""), Ok(Vec::new()));
		let deep: String = "a/".repeat(MAX_DEPTH + 1);
		assert_eq!(split_path(&deep), Err(FileError::BadPath));
	}

	#[test]
	fn numbered_keeps_the_extension() {
		assert_eq!(numbered("a.txt", 2), "a (2).txt");
		assert_eq!(numbered("a.tar.gz", 1), "a.tar (1).gz");
		assert_eq!(numbered("noext", 1), "noext (1)");
		assert_eq!(numbered(".env", 1), ".env (1)");
	}

	#[test]
	fn default_dir_is_downloads_under_home() {
		assert_eq!(
			default_dir(Some("/home/a".to_string())),
			Some(
				PathBuf::from("/home/a")
					.join("Downloads")
					.join("pocket7erm")
			)
		);
		assert_eq!(default_dir(Some(String::new())), None);
		assert_eq!(default_dir(None), None);
	}

	#[test]
	fn make_list_rename_remove_work_inside_the_folder() {
		let root: PathBuf = fresh("flow");
		let sandbox: Sandbox = Sandbox::open(&root).expect("open");
		sandbox.make_dir("docs").expect("mkdir");
		assert_eq!(sandbox.make_dir("docs"), Err(FileError::Exists));
		assert_eq!(sandbox.make_dir(""), Err(FileError::BadPath));
		fs::write(sandbox.resolve("docs/b.txt").expect("path"), b"hi").expect("write");
		fs::write(sandbox.resolve("a.txt").expect("path"), b"hello").expect("write");
		fs::write(sandbox.root.join("zz.p7part"), b"x").expect("write part");

		let top = sandbox.list("").expect("list");
		let names: Vec<&str> = top.iter().map(|entry| entry.name.as_str()).collect();
		assert_eq!(
			names,
			vec!["docs", "a.txt"],
			"folders first, part files hidden"
		);
		assert_eq!(top[1].size, 5);

		sandbox.rename("a.txt", "c.txt").expect("rename");
		assert_eq!(sandbox.rename("c.txt", "docs"), Err(FileError::Exists));
		assert_eq!(sandbox.rename("c.txt", "../x"), Err(FileError::BadPath));
		assert_eq!(sandbox.rename("", "x"), Err(FileError::BadPath));

		assert_eq!(sandbox.remove("docs"), Err(FileError::NotEmpty));
		sandbox.remove("docs/b.txt").expect("rm file");
		sandbox.remove("docs").expect("rmdir");
		assert_eq!(sandbox.remove("docs"), Err(FileError::NotFound));
		assert_eq!(sandbox.remove(""), Err(FileError::BadPath));
		let _ = fs::remove_dir_all(&root);
	}

	#[test]
	fn download_refuses_folders_and_missing_files() {
		let root: PathBuf = fresh("download");
		let sandbox: Sandbox = Sandbox::open(&root).expect("open");
		sandbox.make_dir("d").expect("mkdir");
		fs::write(sandbox.resolve("f.bin").expect("path"), [0u8; 7]).expect("write");
		let (path, size) = sandbox.download("f.bin").expect("download");
		assert_eq!(size, 7);
		assert!(path.starts_with(&sandbox.root));
		assert_eq!(sandbox.download("d"), Err(FileError::IsDir));
		assert_eq!(sandbox.download("nope"), Err(FileError::NotFound));
		assert_eq!(sandbox.download("../f.bin"), Err(FileError::BadPath));
		let _ = fs::remove_dir_all(&root);
	}

	#[test]
	fn upload_target_never_overwrites() {
		let root: PathBuf = fresh("upload");
		let sandbox: Sandbox = Sandbox::open(&root).expect("open");
		let (first, part) = sandbox.upload_target("", "a.txt").expect("target");
		assert_eq!(first.file_name().and_then(|n| n.to_str()), Some("a.txt"));
		assert!(part.to_string_lossy().ends_with(PART_SUFFIX));
		fs::write(&first, b"x").expect("write");
		let (second, _) = sandbox.upload_target("", "a.txt").expect("target");
		assert_eq!(
			second.file_name().and_then(|n| n.to_str()),
			Some("a (1).txt")
		);
		assert_eq!(
			sandbox.upload_target("", "../a.txt").map(|_| ()),
			Err(FileError::BadPath)
		);
		assert_eq!(
			sandbox.upload_target("a.txt", "b.txt").map(|_| ()),
			Err(FileError::NotDir)
		);
		assert_eq!(
			sandbox.upload_target("missing", "b.txt").map(|_| ()),
			Err(FileError::NotDir)
		);
		let _ = fs::remove_dir_all(&root);
	}

	#[cfg(unix)]
	#[test]
	fn a_symlink_pointing_out_is_refused_and_hidden() {
		let root: PathBuf = fresh("link");
		let outside: PathBuf = fresh("link-outside");
		fs::create_dir_all(&outside).expect("outside");
		fs::write(outside.join("secret.txt"), b"s").expect("write");
		let sandbox: Sandbox = Sandbox::open(&root).expect("open");
		std::os::unix::fs::symlink(&outside, sandbox.root.join("out")).expect("link");
		assert_eq!(sandbox.resolve("out/secret.txt"), Err(FileError::BadPath));
		assert_eq!(sandbox.download("out/secret.txt"), Err(FileError::BadPath));
		assert!(sandbox.list("").expect("list").is_empty());
		let _ = fs::remove_dir_all(&root);
		let _ = fs::remove_dir_all(&outside);
	}
}
