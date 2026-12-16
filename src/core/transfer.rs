// rust 1.96 + base64 0.23 + zip 9 + serde_json 1 + getrandom 0.4 + subtle 2.6
// File transfer by two shell commands. Type `uuu` to pick files on the screen you are using and
// save them in the shell's current folder. Type `ddd <path>...` to take files or folders to that screen.
// 用兩個 shell 指令傳檔。輸入 `uuu`，在你正在用的那個畫面選檔案，存到 shell 目前所在的資料夾；
// 輸入 `ddd <路徑>...`，把檔案或資料夾拿到那個畫面。
//
// How it works: `uuu` and `ddd` print a private escape sequence (OSC 7767) that carries a secret
// code made for this shell only. The hub removes the sequence from the output, checks the code, and
// turns the request into a short-lived token. Screens only ever see the token, never a path, so a
// web page or a stray program cannot name a file by itself. Nothing here knows about HTTP or windows.
// 運作方式：`uuu` 與 `ddd` 印出一段私有的跳脫序列（OSC 7767），裡面帶只屬於這個 shell 的暗號。
// 中樞把序列從輸出拿掉、檢查暗號，再把請求變成短時效的 token。畫面只拿到 token、看不到路徑，
// 所以網頁或不相干的程式無法自己指定檔案。這裡不知道 HTTP，也不知道視窗。

use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Serialize;
use subtle::ConstantTimeEq;

/// Largest upload accepted, 2 GiB. 單次上傳大小上限，2 GiB
pub const MAX_UPLOAD_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Suffix of a file still being uploaded, so a broken upload never looks like a real file.
/// 上傳中的檔案後綴，中斷的上傳才不會被當成真的檔案。
pub const PART_SUFFIX: &str = ".p7part";
/// Environment variable that carries the secret code into the shell. 把暗號帶進 shell 的環境變數
pub const NONCE_VAR: &str = "POCKET7ERM_NONCE";
/// A token stays valid this long. token 的有效時間
const TOKEN_LIFETIME: Duration = Duration::from_secs(600);
/// Most tokens kept at once. 同時保留的 token 上限
const MAX_TOKENS: usize = 64;
/// Longest name in bytes, the limit of common file systems. 名稱最長位元組數，一般檔案系統的上限
const MAX_NAME_BYTES: usize = 255;
/// How many "name (1)" style tries before giving up. 重名時試到「名稱 (1)」幾號就放棄
const MAX_SUFFIX_TRIES: u32 = 999;
/// Longest OSC body we accept, the paths of one command. 接受的 OSC 內容長度上限，一個指令的路徑
const MAX_OSC_BYTES: usize = 64 * 1024;
/// Files bigger than this need the ZIP64 format. 超過這個大小的檔案要用 ZIP64
const ZIP64_LIMIT: u64 = 0xFFFF_FFFF;
/// Device names Windows refuses as file names. Blocked everywhere so a folder stays portable.
/// Windows 不接受的裝置名稱。每個系統都擋，資料夾才能通用。
const RESERVED_NAMES: [&str; 22] = [
	"CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
	"COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Why a transfer step was refused. The code goes to the screens, the text to the log.
/// 傳檔的某一步被拒絕的原因。代碼給畫面，文字給日誌。
#[derive(Debug, PartialEq, Eq)]
pub enum TransferError {
	BadName,
	NotFound,
	Exists,
	NotDir,
	TooBig,
	Io(String),
}

impl TransferError {
	/// Stable short code, each screen turns it into its own language.
	/// 固定的短代碼，每個畫面自己轉成對應語言。
	pub fn code(&self) -> &'static str {
		match self {
			TransferError::BadName => "bad_filename",
			TransferError::NotFound => "not_found",
			TransferError::Exists => "exists",
			TransferError::NotDir => "not_dir",
			TransferError::TooBig => "too_big",
			TransferError::Io(_) => "io",
		}
	}
}

impl From<io::Error> for TransferError {
	fn from(error: io::Error) -> TransferError {
		match error.kind() {
			io::ErrorKind::NotFound => TransferError::NotFound,
			io::ErrorKind::AlreadyExists => TransferError::Exists,
			_ => TransferError::Io(error.to_string()),
		}
	}
}

/// What one shell needs to offer `uuu` and `ddd`: its secret code and the folder holding the
/// scripts (macOS and Linux put that folder first in PATH, Windows uses PowerShell functions).
/// 一個 shell 提供 `uuu` 與 `ddd` 需要的東西：它的暗號，以及放腳本的資料夾
/// （macOS 與 Linux 把那個資料夾放進 PATH 最前面，Windows 用 PowerShell 函式）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hook {
	pub nonce: String,
	pub bin_dir: PathBuf,
}

impl Hook {
	/// Make a fresh secret code and write the scripts into `bin_dir`. None when the code cannot be made.
	/// 產生新的暗號並把腳本寫進 `bin_dir`。暗號產生不出來就回傳 None。
	pub fn new(bin_dir: &Path) -> Option<Hook> {
		let nonce: String = random_hex(16)?;
		if cfg!(unix) {
			install_scripts(bin_dir).ok()?;
		}
		Some(Hook {
			nonce,
			bin_dir: bin_dir.to_path_buf(),
		})
	}
}

/// `len` random bytes as lower-case hex. 隨機位元組轉成小寫十六進位。
fn random_hex(len: usize) -> Option<String> {
	let mut buffer: Vec<u8> = vec![0; len];
	getrandom::fill(&mut buffer).ok()?;
	let mut text = String::with_capacity(len * 2);
	for byte in buffer {
		text.push_str(&format!("{byte:02x}"));
	}
	Some(text)
}

/// POSIX sh script for `uuu`. It only prints the request, the screen does the rest.
/// `uuu` 的 POSIX sh 腳本。它只印出請求，其餘由畫面處理。
const UUU_SCRIPT: &str = r#"#!/bin/sh
# pocket7erm uuu: pick files on this screen and save them in the current folder.
# pocket7erm uuu：在目前的畫面選檔案，存到目前所在的資料夾。
if [ -z "$POCKET7ERM_NONCE" ]; then
  echo "uuu: run it inside a pocket7erm terminal / 請在 pocket7erm 的終端機裡執行" >&2
  exit 1
fi
here=$(printf %s "$PWD" | base64 | tr -d '\n')
printf '\033]7767;%s;u;%s\033\\' "$POCKET7ERM_NONCE" "$here" > /dev/tty
"#;

/// POSIX sh script for `ddd`. 給 `ddd` 的 POSIX sh 腳本。
const DDD_SCRIPT: &str = r#"#!/bin/sh
# pocket7erm ddd: take files or folders to this screen. Folders and several items become a zip.
# pocket7erm ddd：把檔案或資料夾拿到目前的畫面。資料夾與多個項目會打成 zip。
if [ -z "$POCKET7ERM_NONCE" ]; then
  echo "ddd: run it inside a pocket7erm terminal / 請在 pocket7erm 的終端機裡執行" >&2
  exit 1
fi
if [ "$#" -eq 0 ]; then
  echo "usage / 用法: ddd <file or folder / 檔案或資料夾>..." >&2
  exit 2
fi
items=$(printf %s "$PWD" | base64 | tr -d '\n')
for item in "$@"; do
  items="$items;$(printf %s "$item" | base64 | tr -d '\n')"
done
printf '\033]7767;%s;d;%s\033\\' "$POCKET7ERM_NONCE" "$items" > /dev/tty
"#;

/// Write `uuu` and `ddd` into `dir` and make them runnable. 把 `uuu` 與 `ddd` 寫進 `dir` 並設為可執行。
fn install_scripts(dir: &Path) -> io::Result<()> {
	fs::create_dir_all(dir)?;
	for (name, body) in [("uuu", UUU_SCRIPT), ("ddd", DDD_SCRIPT)] {
		let path: PathBuf = dir.join(name);
		fs::write(&path, body)?;
		#[cfg(unix)]
		{
			use std::os::unix::fs::PermissionsExt;
			fs::set_permissions(&path, fs::Permissions::from_mode(0o755))?;
		}
	}
	Ok(())
}

/// PowerShell code that defines `uuu` and `ddd` for a shell with this secret code.
/// 替擁有這個暗號的 PowerShell 定義 `uuu` 與 `ddd` 的程式。
pub fn powershell_commands(nonce: &str) -> String {
	let encode: &str = "[Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes([string]";
	format!(
		"function global:uuu {{ $e=[char]27; $p={encode}$PWD.ProviderPath)); [Console]::Out.Write($e+']7767;{nonce};u;'+$p+$e+'\\') }}; \
		 function global:ddd {{ $e=[char]27; if (-not $args.Count) {{ Write-Host 'usage: ddd <file or folder>...'; return }}; $p=@({encode}$PWD.ProviderPath))); foreach ($a in $args) {{ $p+={encode}$a)) }}; [Console]::Out.Write($e+']7767;{nonce};d;'+($p -join ';')+$e+'\\') }};"
	)
}

/// True when `name` is one safe file name. 這個名稱是不是一個安全的檔名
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

/// "name.ext" and 3 give "name (3).ext". 「name.ext」加 3 變成「name (3).ext」
fn numbered(name: &str, number: u32) -> String {
	match name.rfind('.') {
		Some(dot) if dot > 0 => format!("{} ({number}){}", &name[..dot], &name[dot..]),
		_ => format!("{name} ({number})"),
	}
}

/// Where an upload goes: (final path, temporary path). A taken name becomes "name (1)", nothing is
/// overwritten. The file name comes from another device, so it must be one plain safe name.
/// 上傳要寫到哪：（最終路徑，暫存路徑）。名稱被占用就改成「name (1)」，不覆蓋任何東西。
/// 檔名來自別的裝置，所以必須是單純安全的一個名稱。
pub fn upload_target(dir: &Path, name: &str) -> Result<(PathBuf, PathBuf), TransferError> {
	if !dir.is_dir() {
		return Err(TransferError::NotDir);
	}
	if !safe_name(name) {
		return Err(TransferError::BadName);
	}
	let mut chosen: String = name.to_string();
	let mut number: u32 = 0;
	while fs::symlink_metadata(dir.join(&chosen)).is_ok() {
		number += 1;
		if number > MAX_SUFFIX_TRIES {
			return Err(TransferError::Exists);
		}
		chosen = numbered(name, number);
	}
	if !safe_name(&chosen) {
		return Err(TransferError::BadName);
	}
	Ok((
		dir.join(&chosen),
		dir.join(format!("{chosen}{PART_SUFFIX}")),
	))
}

/// Copy one file from this PC into `dir` the same safe way an upload does (temporary file, then rename).
/// Returns the name it was saved as. 用與上傳相同的安全方式把這台電腦的一個檔案複製進 `dir`（先暫存檔再改名），回傳存成的名稱。
pub fn copy_into(dir: &Path, source: &Path) -> Result<String, TransferError> {
	let name: &str = source
		.file_name()
		.and_then(|value| value.to_str())
		.ok_or(TransferError::BadName)?;
	let (target, part) = upload_target(dir, name)?;
	let _ = fs::remove_file(&part);
	if let Err(error) = fs::copy(source, &part) {
		let _ = fs::remove_file(&part);
		return Err(TransferError::from(error));
	}
	if let Err(error) = fs::rename(&part, &target) {
		let _ = fs::remove_file(&part);
		return Err(TransferError::from(error));
	}
	Ok(target
		.file_name()
		.and_then(|value| value.to_str())
		.unwrap_or(name)
		.to_string())
}

/// Drop the `\\?\` prefix Windows adds to canonical paths, so File Explorer and users see a normal path.
/// 拿掉 Windows 正規化路徑前面的 `\\?\`，檔案總管與使用者看到的才是一般路徑。
pub fn plain(path: PathBuf) -> PathBuf {
	let text: String = path.display().to_string();
	if let Some(rest) = text.strip_prefix(r"\\?\")
		&& rest.chars().nth(1) == Some(':')
	{
		return PathBuf::from(rest);
	}
	path
}

/// What a request from a shell asks for. 來自 shell 的請求要什麼
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
	/// Save files into this folder. 把檔案存進這個資料夾
	Upload { dir: PathBuf },
	/// Hand out these existing files and folders. 交出這些現有的檔案與資料夾
	Download { items: Vec<PathBuf> },
}

/// What the parser found: a request, or a code for what went wrong (shown on the screen).
/// 解析的結果：一個請求，或是錯在哪的代碼（顯示在畫面上）。
#[derive(Debug, PartialEq, Eq)]
pub enum Parsed {
	Ask(Request),
	Refused(&'static str),
}

/// Read the body of one OSC 7767 sequence: `nonce;u;<pwd>` or `nonce;d;<pwd>;<item>...`, every path
/// in base64. A wrong secret code gives None (not from this shell, ignore it silently).
/// 讀一段 OSC 7767 的內容：`暗號;u;<目前資料夾>` 或 `暗號;d;<目前資料夾>;<項目>...`，路徑一律 base64。
/// 暗號不對回傳 None（不是這個 shell 發的，靜默忽略）。
pub fn parse_request(body: &[u8], nonce: &str) -> Option<Parsed> {
	let text: &str = std::str::from_utf8(body).ok()?;
	let mut parts = text.split(';');
	let given: &str = parts.next()?;
	if given.len() != nonce.len() || !bool::from(given.as_bytes().ct_eq(nonce.as_bytes())) {
		return None;
	}
	let verb: &str = parts.next()?;
	let mut paths: Vec<String> = Vec::new();
	for part in parts {
		let bytes = STANDARD.decode(part).ok()?;
		paths.push(String::from_utf8(bytes).ok()?);
	}
	let (here, args) = paths.split_first()?;
	let here: PathBuf = PathBuf::from(here);
	if verb == "u" {
		return Some(match fs::canonicalize(&here) {
			Ok(dir) if dir.is_dir() => Parsed::Ask(Request::Upload { dir: plain(dir) }),
			_ => Parsed::Refused("not_dir"),
		});
	}
	if verb != "d" {
		return None;
	}
	let mut items: Vec<PathBuf> = Vec::new();
	for arg in args {
		let path: PathBuf = here.join(arg);
		match fs::canonicalize(&path) {
			Ok(real) => items.push(plain(real)),
			Err(_) => return Some(Parsed::Refused("not_found")),
		}
	}
	if items.is_empty() {
		return Some(Parsed::Refused("not_found"));
	}
	Some(Parsed::Ask(Request::Download { items }))
}

/// A token a screen can use, with what to show the user. 畫面可以用的 token，加上要給使用者看的說明
#[derive(Debug, Serialize)]
pub struct Offer {
	/// u upload, d download, e error. u 上傳、d 下載、e 錯誤
	pub k: &'static str,
	pub t: String,
	/// Folder name, file name, or error code. 資料夾名稱、檔名或錯誤代碼
	pub n: String,
	/// Download comes as a zip. 下載會是 zip
	pub z: bool,
}

/// Name of the last part of a path. 路徑最後一段的名稱
fn last_name(path: &Path) -> String {
	path.file_name()
		.and_then(|value| value.to_str())
		.map_or_else(|| path.display().to_string(), str::to_string)
}

/// Does this request go out as one plain file (not a zip)? 這個請求是單一檔案（不是 zip）嗎
pub fn is_single_file(items: &[PathBuf]) -> bool {
	items.len() == 1 && items[0].is_file()
}

/// Name the download is saved under. 下載存成的檔名
pub fn download_name(items: &[PathBuf]) -> String {
	if is_single_file(items) {
		return last_name(&items[0]);
	}
	if items.len() == 1 {
		return format!("{}.zip", last_name(&items[0]));
	}
	"pocket7erm.zip".to_string()
}

struct Entry {
	request: Request,
	made: Instant,
}

/// Tokens waiting to be used. They expire, and only this process knows them.
/// 等著被用的 token。會過期，只有這個程式知道。
#[derive(Default)]
pub struct Registry {
	map: Mutex<HashMap<String, Entry>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
	mutex
		.lock()
		.unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Registry {
	pub fn new() -> Registry {
		Registry::default()
	}

	/// Keep a request and return its token plus what to show. None when no token can be made.
	/// 保存一個請求，回傳它的 token 與要顯示的說明。產生不出 token 時回傳 None。
	pub fn offer(&self, request: Request) -> Option<Offer> {
		let token: String = random_hex(16)?;
		let offer: Offer = match &request {
			Request::Upload { dir } => Offer {
				k: "u",
				t: token.clone(),
				n: last_name(dir),
				z: false,
			},
			Request::Download { items } => Offer {
				k: "d",
				t: token.clone(),
				n: download_name(items),
				z: !is_single_file(items),
			},
		};
		let mut map = lock(&self.map);
		map.retain(|_, entry| entry.made.elapsed() < TOKEN_LIFETIME);
		if map.len() >= MAX_TOKENS
			&& let Some(oldest) = map
				.iter()
				.min_by_key(|(_, entry)| entry.made)
				.map(|(key, _)| key.clone())
		{
			map.remove(&oldest);
		}
		map.insert(
			token,
			Entry {
				request,
				made: Instant::now(),
			},
		);
		Some(offer)
	}

	/// The request behind a token, while it is still valid. token 對應的請求（還有效時）。
	pub fn get(&self, token: &str) -> Option<Request> {
		let mut map = lock(&self.map);
		map.retain(|_, entry| entry.made.elapsed() < TOKEN_LIFETIME);
		map.get(token).map(|entry| entry.request.clone())
	}
}

/// What one request turns into, as the JSON line the screens receive.
/// 一個請求變成畫面收到的 JSON 文字。
pub fn offer_json(registry: &Registry, parsed: Parsed) -> Option<String> {
	let offer: Offer = match parsed {
		Parsed::Ask(request) => registry.offer(request)?,
		Parsed::Refused(code) => Offer {
			k: "e",
			t: String::new(),
			n: code.to_string(),
			z: false,
		},
	};
	serde_json::to_string(&offer).ok()
}

/// Finds our private sequence in shell output, wherever the chunks happen to be cut. It removes the
/// sequence from the text and hands out its body; everything else passes through untouched.
/// 在 shell 輸出裡找我們的私有序列，不管資料塊從哪裡切開。它把序列從文字裡拿掉並交出內容，其餘原樣通過。
#[derive(Default)]
pub struct OscFilter {
	state: FilterState,
	/// Bytes held back while they might still be the start of our sequence. 還可能是序列開頭而暫時扣住的位元組
	held: Vec<u8>,
	body: Vec<u8>,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum FilterState {
	#[default]
	Normal,
	/// Matched this many bytes of the prefix. 已符合前綴的幾個位元組
	Prefix(usize),
	Body,
	BodyEscape,
}

/// `ESC ] 7767 ;` 前綴
const PREFIX: &[u8] = b"\x1b]7767;";

impl OscFilter {
	pub fn new() -> OscFilter {
		OscFilter::default()
	}

	/// Take the next chunk. Returns the text to show and the bodies of any complete sequences.
	/// 收下一塊資料。回傳要顯示的文字，以及所有完整序列的內容。
	pub fn feed(&mut self, input: &[u8]) -> (Vec<u8>, Vec<Vec<u8>>) {
		let mut shown: Vec<u8> = Vec::with_capacity(input.len());
		let mut bodies: Vec<Vec<u8>> = Vec::new();
		for &byte in input {
			self.step(byte, &mut shown, &mut bodies);
		}
		(shown, bodies)
	}

	/// The shell ended: give back whatever was held, it was not our sequence after all.
	/// shell 結束了：把扣住的東西還出去，它終究不是我們的序列。
	pub fn finish(&mut self) -> Vec<u8> {
		self.state = FilterState::Normal;
		self.body.clear();
		std::mem::take(&mut self.held)
	}

	fn step(&mut self, byte: u8, shown: &mut Vec<u8>, bodies: &mut Vec<Vec<u8>>) {
		match self.state {
			FilterState::Normal => {
				if byte == PREFIX[0] {
					self.held.push(byte);
					self.state = FilterState::Prefix(1);
				} else {
					shown.push(byte);
				}
			}
			FilterState::Prefix(matched) => {
				if byte == PREFIX[matched] {
					self.held.push(byte);
					if matched + 1 == PREFIX.len() {
						self.held.clear();
						self.state = FilterState::Body;
					} else {
						self.state = FilterState::Prefix(matched + 1);
					}
					return;
				}
				// Not ours: show what was held, then look at this byte again from the start.
				// 不是我們的：先把扣住的顯示出去，再從頭看這個位元組。
				shown.append(&mut self.held);
				self.state = FilterState::Normal;
				self.step(byte, shown, bodies);
			}
			FilterState::Body => {
				if byte == 0x07 {
					self.finish_body(bodies);
				} else if byte == 0x1b {
					self.state = FilterState::BodyEscape;
				} else if self.body.len() >= MAX_OSC_BYTES {
					self.body.clear();
					self.state = FilterState::Normal;
				} else {
					self.body.push(byte);
				}
			}
			FilterState::BodyEscape => {
				if byte == b'\\' {
					self.finish_body(bodies);
				} else {
					// A broken sequence: drop it. 壞掉的序列：丟掉。
					self.body.clear();
					self.state = FilterState::Normal;
				}
			}
		}
	}

	fn finish_body(&mut self, bodies: &mut Vec<Vec<u8>>) {
		bodies.push(std::mem::take(&mut self.body));
		self.state = FilterState::Normal;
	}
}

/// Write the files and folders as a zip into `out`, which needs no seeking, so it can be a network
/// stream. Names inside start from each item's own name. Links are left out, unreadable files are skipped.
/// 把檔案與資料夾打成 zip 寫進 `out`。`out` 不需要能回頭寫，所以可以是網路串流。
/// 壓縮檔裡的名稱從每個項目自己的名稱開始。連結不收，讀不了的檔案略過。
pub fn write_zip<W: Write>(items: &[PathBuf], out: W) -> io::Result<()> {
	let mut zip = zip::ZipWriter::new_stream(out);
	for item in items {
		let name: String = last_name(item);
		add_entry(&mut zip, item, &name)?;
	}
	zip.finish()?;
	Ok(())
}

fn add_entry<W: Write>(
	zip: &mut zip::ZipWriter<zip::write::StreamWriter<W>>,
	path: &Path,
	name: &str,
) -> io::Result<()> {
	let info = match fs::symlink_metadata(path) {
		Ok(info) => info,
		Err(_) => return Ok(()),
	};
	if info.file_type().is_symlink() {
		return Ok(());
	}
	let options = zip::write::SimpleFileOptions::default()
		.compression_method(zip::CompressionMethod::Deflated)
		.large_file(info.len() > ZIP64_LIMIT);
	if info.is_dir() {
		zip.add_directory(format!("{name}/"), options)
			.map_err(io::Error::other)?;
		let Ok(children) = fs::read_dir(path) else {
			return Ok(());
		};
		let mut names: Vec<String> = Vec::new();
		for child in children.flatten() {
			if let Some(text) = child.file_name().to_str() {
				names.push(text.to_string());
			}
		}
		names.sort();
		for child in names {
			add_entry(zip, &path.join(&child), &format!("{name}/{child}"))?;
		}
		return Ok(());
	}
	let Ok(mut file) = fs::File::open(path) else {
		return Ok(());
	};
	zip.start_file(name, options).map_err(io::Error::other)?;
	io::copy(&mut file, zip)?;
	Ok(())
}

#[cfg(test)]
mod tests {
	use super::*;

	/// A fresh empty folder under the system temp folder. 系統暫存資料夾底下全新的空資料夾。
	fn fresh(tag: &str) -> PathBuf {
		let dir: PathBuf =
			std::env::temp_dir().join(format!("pocket7erm-transfer-{}-{tag}", std::process::id()));
		let _ = fs::remove_dir_all(&dir);
		fs::create_dir_all(&dir).expect("make dir");
		dir
	}

	fn b64(text: &str) -> String {
		STANDARD.encode(text.as_bytes())
	}

	fn body(nonce: &str, verb: &str, paths: &[&str]) -> Vec<u8> {
		let mut text = format!("{nonce};{verb}");
		for path in paths {
			text.push(';');
			text.push_str(&b64(path));
		}
		text.into_bytes()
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
	fn numbered_keeps_the_extension() {
		assert_eq!(numbered("a.txt", 2), "a (2).txt");
		assert_eq!(numbered("a.tar.gz", 1), "a.tar (1).gz");
		assert_eq!(numbered("noext", 1), "noext (1)");
		assert_eq!(numbered(".env", 1), ".env (1)");
	}

	#[test]
	fn upload_target_never_overwrites_and_refuses_bad_names() {
		let dir = fresh("target");
		let (first, part) = upload_target(&dir, "a.txt").expect("target");
		assert_eq!(first.file_name().and_then(|n| n.to_str()), Some("a.txt"));
		assert!(part.to_string_lossy().ends_with(PART_SUFFIX));
		fs::write(&first, b"x").expect("write");
		let (second, _) = upload_target(&dir, "a.txt").expect("target");
		assert_eq!(
			second.file_name().and_then(|n| n.to_str()),
			Some("a (1).txt")
		);
		assert_eq!(
			upload_target(&dir, "../a.txt").map(|_| ()),
			Err(TransferError::BadName)
		);
		assert_eq!(
			upload_target(&first, "b.txt").map(|_| ()),
			Err(TransferError::NotDir)
		);
		let _ = fs::remove_dir_all(&dir);
	}

	#[test]
	fn copy_into_saves_a_copy_and_leaves_no_part_file() {
		let dir = fresh("copy");
		let other = fresh("copy-src");
		fs::write(other.join("f.bin"), [7u8; 9]).expect("write");
		assert_eq!(
			copy_into(&dir, &other.join("f.bin")).as_deref(),
			Ok("f.bin")
		);
		assert_eq!(
			copy_into(&dir, &other.join("f.bin")).as_deref(),
			Ok("f (1).bin")
		);
		assert_eq!(fs::read(dir.join("f.bin")).expect("read").len(), 9);
		let names: Vec<String> = fs::read_dir(&dir)
			.expect("list")
			.flatten()
			.map(|entry| entry.file_name().to_string_lossy().to_string())
			.collect();
		assert!(
			!names.iter().any(|name| name.ends_with(PART_SUFFIX)),
			"{names:?}"
		);
		let _ = fs::remove_dir_all(&dir);
		let _ = fs::remove_dir_all(&other);
	}

	#[test]
	fn a_wrong_secret_code_is_ignored_silently() {
		let dir = fresh("nonce");
		let here = dir.display().to_string();
		assert_eq!(parse_request(&body("beef", "u", &[&here]), "cafe"), None);
		assert_eq!(parse_request(&body("", "u", &[&here]), "cafe"), None);
		assert_eq!(parse_request(b"not base64 at all", "cafe"), None);
		assert_eq!(parse_request(&body("cafe", "x", &[&here]), "cafe"), None);
		assert!(matches!(
			parse_request(&body("cafe", "u", &[&here]), "cafe"),
			Some(Parsed::Ask(Request::Upload { .. }))
		));
		let _ = fs::remove_dir_all(&dir);
	}

	#[test]
	fn download_resolves_names_against_the_shell_folder() {
		let dir = fresh("down");
		fs::write(dir.join("a.txt"), b"hi").expect("write");
		fs::create_dir_all(dir.join("sub")).expect("mkdir");
		let here = dir.display().to_string();
		let parsed = parse_request(&body("cafe", "d", &[&here, "a.txt", "sub"]), "cafe");
		let Some(Parsed::Ask(Request::Download { items })) = parsed else {
			panic!("expected a download, got {parsed:?}");
		};
		assert_eq!(items.len(), 2);
		assert!(items[0].ends_with("a.txt"));
		assert!(!is_single_file(&items));
		assert_eq!(download_name(&items), "pocket7erm.zip");
		assert_eq!(download_name(&items[..1]), "a.txt");
		assert_eq!(download_name(&items[1..]), "sub.zip");
		assert_eq!(
			parse_request(&body("cafe", "d", &[&here, "missing"]), "cafe"),
			Some(Parsed::Refused("not_found"))
		);
		assert_eq!(
			parse_request(&body("cafe", "d", &[&here]), "cafe"),
			Some(Parsed::Refused("not_found"))
		);
		assert_eq!(
			parse_request(&body("cafe", "u", &["/no/such/folder/anywhere"]), "cafe"),
			Some(Parsed::Refused("not_dir"))
		);
		let _ = fs::remove_dir_all(&dir);
	}

	#[test]
	fn tokens_work_until_replaced_and_are_unguessable() {
		let registry = Registry::new();
		let dir = fresh("token");
		let first = registry
			.offer(Request::Upload { dir: dir.clone() })
			.expect("offer");
		assert_eq!(first.k, "u");
		assert_eq!(first.t.len(), 32);
		assert!(registry.get(&first.t).is_some());
		assert!(registry.get("nope").is_none());
		assert!(registry.get("").is_none());
		let second = registry
			.offer(Request::Upload { dir: dir.clone() })
			.expect("offer");
		assert_ne!(first.t, second.t);
		for _ in 0..MAX_TOKENS + 5 {
			registry.offer(Request::Upload { dir: dir.clone() });
		}
		assert!(lock(&registry.map).len() <= MAX_TOKENS);
		let _ = fs::remove_dir_all(&dir);
	}

	#[test]
	fn filter_removes_our_sequence_and_keeps_everything_else() {
		let mut filter = OscFilter::new();
		let (shown, bodies) = filter.feed(b"before\x1b]7767;abc;u;Zm9v\x1b\\after");
		assert_eq!(shown, b"beforeafter");
		assert_eq!(bodies, vec![b"abc;u;Zm9v".to_vec()]);

		// BEL ends it too, and other sequences pass through. BEL 也能結束，其他序列原樣通過。
		let (shown, bodies) = filter.feed(b"\x1b]7;file://h/p\x1b\\x\x1b]7767;q\x07y\x1b[31mred");
		assert_eq!(shown, b"\x1b]7;file://h/p\x1b\\xy\x1b[31mred");
		assert_eq!(bodies, vec![b"q".to_vec()]);
	}

	#[test]
	fn filter_works_when_the_chunks_cut_it_anywhere() {
		let whole: &[u8] = b"hi\x1b]7767;secret;d;QQ==;Qg==\x1b\\bye";
		for cut in 0..whole.len() {
			let mut filter = OscFilter::new();
			let (mut shown, mut bodies) = filter.feed(&whole[..cut]);
			let (more, more_bodies) = filter.feed(&whole[cut..]);
			shown.extend(more);
			bodies.extend(more_bodies);
			assert_eq!(shown, b"hibye", "cut at {cut}");
			assert_eq!(bodies, vec![b"secret;d;QQ==;Qg==".to_vec()], "cut at {cut}");
		}
	}

	#[test]
	fn filter_gives_back_a_lone_escape_and_drops_broken_or_huge_sequences() {
		let mut filter = OscFilter::new();
		let (shown, _) = filter.feed(b"a\x1b");
		assert_eq!(shown, b"a");
		assert_eq!(filter.finish(), b"\x1b");

		let mut filter = OscFilter::new();
		let (shown, bodies) = filter.feed(b"\x1b]7767;abc\x1bXrest");
		assert_eq!(shown, b"rest");
		assert!(bodies.is_empty());

		let mut filter = OscFilter::new();
		let mut huge: Vec<u8> = PREFIX.to_vec();
		huge.extend(vec![b'x'; MAX_OSC_BYTES + 10]);
		let (_, bodies) = filter.feed(&huge);
		assert!(bodies.is_empty());
	}

	#[test]
	fn a_folder_becomes_a_zip_with_its_files_inside() {
		let dir = fresh("zip");
		fs::create_dir_all(dir.join("proj/inner")).expect("mkdir");
		fs::write(dir.join("proj/a.txt"), b"hello").expect("write");
		fs::write(dir.join("proj/inner/b.txt"), b"world").expect("write");
		fs::write(dir.join("loose.txt"), b"x").expect("write");
		let mut bytes: Vec<u8> = Vec::new();
		write_zip(&[dir.join("proj"), dir.join("loose.txt")], &mut bytes).expect("zip");
		let mut archive = zip::ZipArchive::new(io::Cursor::new(bytes)).expect("read zip");
		let mut names: Vec<String> = archive
			.file_names()
			.flatten()
			.map(|name| name.to_string())
			.collect();
		names.sort();
		assert_eq!(
			names,
			vec![
				"loose.txt",
				"proj/",
				"proj/a.txt",
				"proj/inner/",
				"proj/inner/b.txt"
			]
		);
		let mut text = String::new();
		io::Read::read_to_string(
			&mut archive.by_name("proj/inner/b.txt").expect("entry"),
			&mut text,
		)
		.expect("read");
		assert_eq!(text, "world");
		let _ = fs::remove_dir_all(&dir);
	}

	#[test]
	fn powershell_commands_carry_the_secret_code() {
		let script = powershell_commands("deadbeef");
		assert!(script.contains("function global:uuu"));
		assert!(script.contains("function global:ddd"));
		assert_eq!(script.matches("7767;deadbeef;").count(), 2);
	}

	#[cfg(unix)]
	#[test]
	fn scripts_are_installed_and_runnable() {
		let dir = fresh("scripts");
		let hook = Hook::new(&dir).expect("hook");
		assert_eq!(hook.nonce.len(), 32);
		use std::os::unix::fs::PermissionsExt;
		for name in ["uuu", "ddd"] {
			let mode = fs::metadata(dir.join(name))
				.expect("meta")
				.permissions()
				.mode();
			assert_eq!(mode & 0o111, 0o111, "{name}");
		}
		let _ = fs::remove_dir_all(&dir);
	}
}
