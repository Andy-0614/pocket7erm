// rust 1.96 + axum 0.8 + tokio 1.54
// Remote page: a tiny web server on 127.0.0.1 that `tailscale serve` puts behind HTTPS.
// 遠端頁面：只綁 127.0.0.1 的小型網頁伺服器，由 `tailscale serve` 包上 HTTPS。
//
// Every request must carry the Tailscale login header AND match the stored owner hash,
// and the Host must be this PC's Tailscale name. Anything else gets 403.
// 每個請求都要帶 Tailscale 登入標頭且等於已存的擁有者雜湊，Host 必須是這台電腦的 Tailscale 名稱，否則回 403。

use std::collections::HashMap;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use futures_util::StreamExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::broadcast::error::RecvError;
use tracing::{info, warn};

use crate::hub::{Hub, Shared, Source};
use crate::remote_auth::{self, OwnerHash};
use crate::terminal::Launch;
use crate::transfer::{
	MAX_UPLOAD_BYTES, Request, TransferError, download_name, is_single_file, upload_target,
	write_zip,
};

/// Everything the handlers need. 處理函數需要的所有東西
pub struct RemoteCtx {
	pub hub: Arc<Hub>,
	pub owner: OwnerHash,
	/// Expected Host, this PC's Tailscale name. 預期的 Host，也就是這台電腦的 Tailscale 名稱
	pub host: String,
	/// Which user's shell the phone attaches to. 手機接上哪個使用者的 shell
	pub user: String,
	pub launch: Launch,
}

const PAGE: &str = include_str!("../../web/remote.html");
const REMOTE_JS: &str = include_str!("../../web/remote.js");
const EARLY_JS: &str = include_str!("../../web/early.js");
const XTERM_JS: &str = include_str!("../../web/vendor/xterm.js");
const XTERM_CSS: &str = include_str!("../../web/vendor/xterm.css");
const TRANSFER_JS: &str = include_str!("../../web/transfer.js");
const EXTRAS_JS: &str = include_str!("../../web/term_extras.js");
const FAVICON: &str = include_str!("../../web/favicon.svg");
const FONTS_CSS: &str = include_str!("../../web/vendor/fonts/slices/fonts.css");
/// Font slices: ASCII of the mono font, then the CJK font cut by how common a character is.
/// 字型分片：等寬字型的 ASCII，以及依常用度切開的中文字型。
const FONT_SLICES: [(&str, &[u8]); 11] = [
	(
		"AnnotationMono-ascii.woff2",
		include_bytes!("../../web/vendor/fonts/slices/AnnotationMono-ascii.woff2"),
	),
	(
		"jf-openhuninn-01.woff2",
		include_bytes!("../../web/vendor/fonts/slices/jf-openhuninn-01.woff2"),
	),
	(
		"jf-openhuninn-02.woff2",
		include_bytes!("../../web/vendor/fonts/slices/jf-openhuninn-02.woff2"),
	),
	(
		"jf-openhuninn-03.woff2",
		include_bytes!("../../web/vendor/fonts/slices/jf-openhuninn-03.woff2"),
	),
	(
		"jf-openhuninn-04.woff2",
		include_bytes!("../../web/vendor/fonts/slices/jf-openhuninn-04.woff2"),
	),
	(
		"jf-openhuninn-05.woff2",
		include_bytes!("../../web/vendor/fonts/slices/jf-openhuninn-05.woff2"),
	),
	(
		"jf-openhuninn-06.woff2",
		include_bytes!("../../web/vendor/fonts/slices/jf-openhuninn-06.woff2"),
	),
	(
		"jf-openhuninn-07.woff2",
		include_bytes!("../../web/vendor/fonts/slices/jf-openhuninn-07.woff2"),
	),
	(
		"jf-openhuninn-08.woff2",
		include_bytes!("../../web/vendor/fonts/slices/jf-openhuninn-08.woff2"),
	),
	(
		"jf-openhuninn-09.woff2",
		include_bytes!("../../web/vendor/fonts/slices/jf-openhuninn-09.woff2"),
	),
	(
		"jf-openhuninn-10.woff2",
		include_bytes!("../../web/vendor/fonts/slices/jf-openhuninn-10.woff2"),
	),
];

/// Build the router. 建立路由。
pub fn router(ctx: Arc<RemoteCtx>) -> Router {
	// Compress in the background: the server starts at once, the first visit does not pay for it.
	// 在背景壓縮：伺服器立刻啟動，第一次來訪也不用等。
	std::thread::spawn(warm_up);
	Router::new()
		.route("/", get(page))
		.route(
			"/remote.js",
			get(|headers: HeaderMap| asset(headers, REMOTE_JS, "text/javascript")),
		)
		.route(
			"/transfer.js",
			get(|headers: HeaderMap| asset(headers, TRANSFER_JS, "text/javascript")),
		)
		.route(
			"/early.js",
			get(|headers: HeaderMap| asset(headers, EARLY_JS, "text/javascript")),
		)
		.route(
			"/xterm.js",
			get(|headers: HeaderMap| asset(headers, XTERM_JS, "text/javascript")),
		)
		.route(
			"/term_extras.js",
			get(|headers: HeaderMap| asset(headers, EXTRAS_JS, "text/javascript")),
		)
		.route(
			"/xterm.css",
			get(|headers: HeaderMap| asset(headers, XTERM_CSS, "text/css")),
		)
		.route(
			"/favicon.svg",
			get(|headers: HeaderMap| asset(headers, FAVICON, "image/svg+xml")),
		)
		.route("/fonts/fonts.css", get(font_css))
		.route("/fonts/{name}", get(font_slice))
		.route("/ws", get(socket))
		.route("/api/download", get(download))
		.route("/api/upload", post(upload))
		.with_state(ctx)
}

/// Check the caller. Returns None when allowed, or the 403 response.
/// 檢查來電者。允許回傳 None，否則回傳 403。
fn deny(ctx: &RemoteCtx, headers: &HeaderMap) -> Option<Response> {
	let login = headers
		.get(remote_auth::LOGIN_HEADER)
		.and_then(|value| value.to_str().ok())
		.unwrap_or("");
	let host = headers
		.get(header::HOST)
		.and_then(|value| value.to_str().ok())
		.unwrap_or("");
	if remote_auth::is_owner(&ctx.owner, login) && remote_auth::host_allowed(host, &ctx.host) {
		return None;
	}
	warn!("remote request refused");
	Some((StatusCode::FORBIDDEN, "forbidden").into_response())
}

/// Security headers on every response: no caching, no framing, strict CSP, HSTS.
/// 每個回應都帶的安全標頭：不快取、不被嵌入、嚴格 CSP、HSTS。
fn secured(mut response: Response) -> Response {
	let headers = response.headers_mut();
	let pairs: [(&str, &str); 6] = [
		("cache-control", "no-store"),
		("x-content-type-options", "nosniff"),
		("x-frame-options", "DENY"),
		("referrer-policy", "no-referrer"),
		("strict-transport-security", "max-age=31536000"),
		(
			"content-security-policy",
			"default-src 'self'; style-src 'self' 'unsafe-inline'; connect-src 'self'; frame-ancestors 'none'",
		),
	];
	for (name, value) in pairs {
		headers.insert(
			header::HeaderName::from_static(name),
			HeaderValue::from_static(value),
		);
	}
	response
}

async fn page(State(ctx): State<Arc<RemoteCtx>>, headers: HeaderMap) -> Response {
	if let Some(refused) = deny(&ctx, &headers) {
		return secured(refused);
	}
	text_reply(&headers, page_text(), "text/html; charset=utf-8")
}

async fn asset(headers: HeaderMap, body: &'static str, mime: &'static str) -> Response {
	// Assets are public code, the page itself is behind the owner check. Their address carries a hash of
	// their content (?v=), so they can be cached for good: a changed file gets a new address.
	// 靜態檔是公開程式碼；頁面本身才有擁有者檢查。它們的網址帶著內容雜湊（?v=），所以能永久快取：
	// 檔案一改，網址就跟著變。
	let mut response = text_reply(&headers, body, mime);
	response.headers_mut().insert(
		header::CACHE_CONTROL,
		HeaderValue::from_static("public, max-age=31536000, immutable"),
	);
	response
}

/// Which compression a browser asked for. 瀏覽器要求哪一種壓縮。
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Packing {
	Brotli,
	Gzip,
}

impl Packing {
	fn label(self) -> &'static str {
		match self {
			Packing::Brotli => "br",
			Packing::Gzip => "gzip",
		}
	}
}

type PackedCache = Mutex<HashMap<(usize, Packing), Arc<Vec<u8>>>>;

/// Compressed copies, made once per text and kind. A slow link pays for every byte, and xterm.js alone is 489 KB.
/// 壓縮過的副本，每段文字每種壓縮只做一次。慢速連線每個位元組都要付出代價，光 xterm.js 就有 489 KB。
fn packed(body: &'static str, packing: Packing) -> Arc<Vec<u8>> {
	static CACHE: OnceLock<PackedCache> = OnceLock::new();
	let mut cache = CACHE
		.get_or_init(|| Mutex::new(HashMap::new()))
		.lock()
		.unwrap_or_else(|poisoned| poisoned.into_inner());
	let key = (body.as_ptr() as usize, packing);
	if let Some(found) = cache.get(&key) {
		return Arc::clone(found);
	}
	let bytes = match packing {
		Packing::Gzip => {
			let mut encoder =
				flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
			encoder
				.write_all(body.as_bytes())
				.and_then(|()| encoder.finish())
				.unwrap_or_default()
		}
		Packing::Brotli => {
			let mut out: Vec<u8> = Vec::new();
			let mut input = body.as_bytes();
			let params = brotli::enc::BrotliEncoderParams {
				quality: 11,
				..Default::default()
			};
			match brotli::BrotliCompress(&mut input, &mut out, &params) {
				Ok(_) => out,
				Err(_) => Vec::new(),
			}
		}
	};
	let bytes = Arc::new(bytes);
	cache.insert(key, Arc::clone(&bytes));
	bytes
}

/// Do all the compression now, so the first visitor does not wait for it.
/// 現在就把壓縮全做完，第一個來的人才不用等。
fn warm_up() {
	let texts: [&'static str; 8] = [
		page_text(),
		REMOTE_JS,
		EARLY_JS,
		TRANSFER_JS,
		XTERM_JS,
		EXTRAS_JS,
		XTERM_CSS,
		FONTS_CSS,
	];
	for text in texts {
		packed(text, Packing::Brotli);
		packed(text, Packing::Gzip);
	}
}

/// A short hash of every asset, so a changed file gets a new address and an old copy is never reused.
/// 所有靜態檔的短雜湊：檔案一改就換新網址，不會用到舊的副本。
fn asset_version() -> String {
	let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
	let parts = [
		REMOTE_JS,
		EARLY_JS,
		TRANSFER_JS,
		XTERM_JS,
		EXTRAS_JS,
		XTERM_CSS,
	];
	for part in parts {
		for byte in part.bytes() {
			hash ^= u64::from(byte);
			hash = hash.wrapping_mul(0x0100_0000_01b3);
		}
	}
	format!("{hash:016x}")
}

/// The folder separator of this PC, shown on the phone's key row. 這台電腦的資料夾分隔字元，顯示在手機的功能鍵列。
fn path_separator() -> &'static str {
	if cfg!(windows) { "\\" } else { "/" }
}

/// The page with the asset hash filled in, made once. 填好靜態檔雜湊的頁面，只做一次。
fn page_text() -> &'static str {
	static TEXT: OnceLock<&'static str> = OnceLock::new();
	TEXT.get_or_init(|| {
		let page = PAGE.replace("__V__", &asset_version());
		Box::leak(page.replace("__SEP__", path_separator()).into_boxed_str())
	})
}

/// A text reply: brotli or gzip when the browser accepts it. 文字回應；瀏覽器接受時用 brotli 或 gzip。
fn text_reply(headers: &HeaderMap, body: &'static str, mime: &'static str) -> Response {
	let accepted = headers
		.get(header::ACCEPT_ENCODING)
		.and_then(|value| value.to_str().ok())
		.unwrap_or("");
	let mut choice: Option<Packing> = None;
	if accepted.contains("gzip") {
		choice = Some(Packing::Gzip);
	}
	if accepted.contains("br") {
		choice = Some(Packing::Brotli);
	}
	if let Some(packing) = choice {
		let bytes = packed(body, packing);
		if !bytes.is_empty() {
			return secured(
				(
					[
						(header::CONTENT_TYPE, mime),
						(header::CONTENT_ENCODING, packing.label()),
						(header::VARY, "accept-encoding"),
					],
					bytes.as_ref().clone(),
				)
					.into_response(),
			);
		}
	}
	secured(([(header::CONTENT_TYPE, mime)], body).into_response())
}

/// The font face list. Public, and cached like the fonts. 字型宣告清單：公開，快取方式跟字型一樣。
async fn font_css(headers: HeaderMap) -> Response {
	let mut response = text_reply(&headers, FONTS_CSS, "text/css");
	response.headers_mut().insert(
		header::CACHE_CONTROL,
		HeaderValue::from_static("public, max-age=604800"),
	);
	response
}

/// One font slice by file name, 404 for anything else. 依檔名給一片字型，其他一律 404。
async fn font_slice(axum::extract::Path(name): axum::extract::Path<String>) -> Response {
	for (known, bytes) in FONT_SLICES {
		if known == name {
			return font(bytes).await;
		}
	}
	StatusCode::NOT_FOUND.into_response()
}

/// Fonts are public and big, so let the phone cache them for a week.
/// 字體是公開的又很大，讓手機快取一週。
async fn font(bytes: &'static [u8]) -> Response {
	let mut response = secured(([(header::CONTENT_TYPE, "font/woff2")], bytes).into_response());
	response.headers_mut().insert(
		header::CACHE_CONTROL,
		HeaderValue::from_static("public, max-age=604800, immutable"),
	);
	response
}

async fn socket(
	State(ctx): State<Arc<RemoteCtx>>,
	headers: HeaderMap,
	upgrade: Result<WebSocketUpgrade, axum::extract::ws::rejection::WebSocketUpgradeRejection>,
) -> Response {
	// Identity first, so a stranger never gets as far as the upgrade check.
	// 先驗身分，陌生人連升級檢查都到不了。
	if let Some(refused) = deny(&ctx, &headers) {
		return secured(refused);
	}
	let Ok(upgrade) = upgrade else {
		return secured((StatusCode::BAD_REQUEST, "websocket only").into_response());
	};
	let origin = headers
		.get(header::ORIGIN)
		.and_then(|value| value.to_str().ok())
		.unwrap_or("");
	if !remote_auth::origin_allowed(origin, &ctx.host) {
		warn!("remote websocket refused: bad origin");
		return secured((StatusCode::FORBIDDEN, "forbidden").into_response());
	}
	secured(
		upgrade
			.max_message_size(64 * 1024)
			.on_upgrade(move |socket| bridge(ctx, socket)),
	)
}

// ---- File transfer routes. 檔案傳輸路由 ----
// A screen never names a path. It only holds a token that the hub made when the shell ran `uuu`
// or `ddd`. Same owner and Host checks as everything else. Uploading (POST) also needs the page's
// own Origin and a custom header, so another website cannot make the owner's browser upload.
// 畫面從不指定路徑，只拿著中樞在 shell 執行 `uuu` 或 `ddd` 時發的 token。與其他路由相同的擁有者與 Host 檢查。
// 上傳（POST）另外要有本頁自己的 Origin 與自訂標頭，別的網站才不能叫擁有者的瀏覽器上傳。

/// Header the page adds to every upload. 頁面在每次上傳加的標頭
const WRITE_HEADER: &str = "x-pocket7erm";
/// Read size of a download. 下載時每次讀的大小
const CHUNK_BYTES: usize = 64 * 1024;
/// Size of one piece of a zip stream. zip 串流每一塊的大小
const ZIP_CHUNK_BYTES: usize = 64 * 1024;

/// JSON answer with a status. 帶狀態碼的 JSON 回應
fn json_reply(status: StatusCode, value: &serde_json::Value) -> Response {
	secured(
		(
			status,
			[(header::CONTENT_TYPE, "application/json")],
			value.to_string(),
		)
			.into_response(),
	)
}

/// Status code for a refused transfer step. 被拒絕的傳檔步驟對應的狀態碼
fn error_status(error: &TransferError) -> StatusCode {
	match error {
		TransferError::BadName | TransferError::NotDir => StatusCode::BAD_REQUEST,
		TransferError::NotFound => StatusCode::NOT_FOUND,
		TransferError::Exists => StatusCode::CONFLICT,
		TransferError::TooBig => StatusCode::PAYLOAD_TOO_LARGE,
		TransferError::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
	}
}

fn error_reply(error: &TransferError) -> Response {
	if let TransferError::Io(detail) = error {
		warn!("file transfer failed: {detail}");
	}
	json_reply(
		error_status(error),
		&serde_json::json!({ "error": error.code() }),
	)
}

/// The request behind a token, or the answer to send when the caller or the token is not good.
/// token 對應的請求；呼叫者或 token 不行時，回傳要送出的回應。
fn request_for(
	ctx: &RemoteCtx,
	headers: &HeaderMap,
	query: &HashMap<String, String>,
) -> Result<Request, Response> {
	if let Some(refused) = deny(ctx, headers) {
		return Err(secured(refused));
	}
	let token: &str = query.get("token").map_or("", String::as_str);
	ctx.hub.transfers.get(token).ok_or_else(|| {
		json_reply(
			StatusCode::NOT_FOUND,
			&serde_json::json!({ "error": "expired" }),
		)
	})
}

/// Percent-encode for the `filename*` form of Content-Disposition. 把檔名做百分比編碼，給 `filename*` 用
fn percent_encode(text: &str) -> String {
	let mut encoded = String::new();
	for byte in text.bytes() {
		if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.') {
			encoded.push(char::from(byte));
		} else {
			encoded.push_str(&format!("%{byte:02X}"));
		}
	}
	encoded
}

/// Content-Disposition that keeps Chinese names intact. 不弄壞中文檔名的 Content-Disposition
fn attachment(name: &str) -> String {
	let mut plain = String::new();
	for character in name.chars() {
		if character.is_ascii() && character != '"' && character != '\\' {
			plain.push(character);
		} else {
			plain.push('_');
		}
	}
	format!(
		"attachment; filename=\"{plain}\"; filename*=UTF-8''{}",
		percent_encode(name)
	)
}

/// A `Write` that hands its bytes to a stream, so a zip can be sent while it is still being made.
/// 把寫入的位元組交給串流的 `Write`，zip 還在產生時就能邊做邊送。
struct ChannelWriter(tokio::sync::mpsc::Sender<Result<Bytes, io::Error>>);

impl io::Write for ChannelWriter {
	fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
		self.0
			.blocking_send(Ok(Bytes::copy_from_slice(buffer)))
			.map_err(|_| io::Error::from(io::ErrorKind::BrokenPipe))?;
		Ok(buffer.len())
	}

	fn flush(&mut self) -> io::Result<()> {
		Ok(())
	}
}

/// A whole zip as a streaming response body. 整份 zip 變成串流的回應內容
fn zip_body(items: Vec<PathBuf>) -> Body {
	let (sender, receiver) = tokio::sync::mpsc::channel::<Result<Bytes, io::Error>>(8);
	tokio::task::spawn_blocking(move || {
		let out = io::BufWriter::with_capacity(ZIP_CHUNK_BYTES, ChannelWriter(sender.clone()));
		if let Err(error) = write_zip(&items, out) {
			warn!("zip download stopped: {error}");
			let _ = sender.blocking_send(Err(error));
		}
	});
	Body::from_stream(futures_util::stream::unfold(
		receiver,
		|mut receiver| async move { receiver.recv().await.map(|item| (item, receiver)) },
	))
}

/// One file as a streaming response body. 單一檔案變成串流的回應內容
fn file_body(file: tokio::fs::File) -> Body {
	Body::from_stream(futures_util::stream::unfold(file, |mut file| async move {
		let mut buffer: Vec<u8> = vec![0; CHUNK_BYTES];
		match file.read(&mut buffer).await {
			Ok(0) => None,
			Ok(count) => {
				buffer.truncate(count);
				Some((Ok::<Bytes, io::Error>(Bytes::from(buffer)), file))
			}
			Err(error) => Some((Err(error), file)),
		}
	}))
}

async fn download(
	State(ctx): State<Arc<RemoteCtx>>,
	headers: HeaderMap,
	Query(query): Query<HashMap<String, String>>,
) -> Response {
	let items: Vec<PathBuf> = match request_for(&ctx, &headers, &query) {
		Ok(Request::Download { items }) => items,
		Ok(Request::Upload { .. }) => {
			return json_reply(
				StatusCode::BAD_REQUEST,
				&serde_json::json!({ "error": "wrong_kind" }),
			);
		}
		Err(refused) => return refused,
	};
	let name: String = download_name(&items);
	let mut response: Response = if is_single_file(&items) {
		let file = match tokio::fs::File::open(&items[0]).await {
			Ok(file) => file,
			Err(error) => return error_reply(&TransferError::from(error)),
		};
		let size: Option<u64> = file.metadata().await.ok().map(|info| info.len());
		let mut response = Response::new(file_body(file));
		if let Some(size) = size {
			response
				.headers_mut()
				.insert(header::CONTENT_LENGTH, HeaderValue::from(size));
		}
		response.headers_mut().insert(
			header::CONTENT_TYPE,
			HeaderValue::from_static("application/octet-stream"),
		);
		response
	} else {
		let mut response = Response::new(zip_body(items));
		response.headers_mut().insert(
			header::CONTENT_TYPE,
			HeaderValue::from_static("application/zip"),
		);
		response
	};
	if let Ok(value) = HeaderValue::from_str(&attachment(&name)) {
		response
			.headers_mut()
			.insert(header::CONTENT_DISPOSITION, value);
	}
	secured(response)
}

/// Write the body into the temporary file. Err when it is too big or the connection broke.
/// 把請求內容寫進暫存檔。太大或連線中斷就回 Err。
async fn save_body(body: Body, part: &std::path::Path) -> Result<(), TransferError> {
	let mut file = tokio::fs::OpenOptions::new()
		.write(true)
		.create_new(true)
		.open(part)
		.await?;
	let mut stream = body.into_data_stream();
	let mut written: u64 = 0;
	while let Some(chunk) = stream.next().await {
		let chunk = chunk.map_err(|error| TransferError::Io(error.to_string()))?;
		written += chunk.len() as u64;
		if written > MAX_UPLOAD_BYTES {
			return Err(TransferError::TooBig);
		}
		file.write_all(&chunk).await?;
	}
	file.flush().await?;
	Ok(())
}

async fn upload(
	State(ctx): State<Arc<RemoteCtx>>,
	headers: HeaderMap,
	Query(query): Query<HashMap<String, String>>,
	body: Body,
) -> Response {
	let dir: PathBuf = match request_for(&ctx, &headers, &query) {
		Ok(Request::Upload { dir }) => dir,
		Ok(Request::Download { .. }) => {
			return json_reply(
				StatusCode::BAD_REQUEST,
				&serde_json::json!({ "error": "wrong_kind" }),
			);
		}
		Err(refused) => return refused,
	};
	let origin = headers
		.get(header::ORIGIN)
		.and_then(|value| value.to_str().ok())
		.unwrap_or("");
	if !remote_auth::origin_allowed(origin, &ctx.host) || !headers.contains_key(WRITE_HEADER) {
		warn!("upload refused: bad origin or missing header");
		return secured((StatusCode::FORBIDDEN, "forbidden").into_response());
	}
	let announced: u64 = headers
		.get(header::CONTENT_LENGTH)
		.and_then(|value| value.to_str().ok())
		.and_then(|text| text.parse().ok())
		.unwrap_or(0);
	if announced > MAX_UPLOAD_BYTES {
		return error_reply(&TransferError::TooBig);
	}
	let name: &str = query.get("name").map_or("", String::as_str);
	let (target, part) = match upload_target(&dir, name) {
		Ok(found) => found,
		Err(error) => return error_reply(&error),
	};
	// A leftover temporary file from a broken upload is safe to replace.
	// 中斷的上傳留下的暫存檔可以直接換掉。
	let _ = tokio::fs::remove_file(&part).await;
	if let Err(error) = save_body(body, &part).await {
		let _ = tokio::fs::remove_file(&part).await;
		return error_reply(&error);
	}
	if let Err(error) = tokio::fs::rename(&part, &target).await {
		let _ = tokio::fs::remove_file(&part).await;
		return error_reply(&TransferError::from(error));
	}
	let saved: String = target
		.file_name()
		.and_then(|value| value.to_str())
		.unwrap_or("")
		.to_string();
	info!("file received");
	json_reply(StatusCode::OK, &serde_json::json!({ "name": saved }))
}

/// Join the browser and the shared shell. Output goes out as binary, input comes in as text.
/// 把瀏覽器與共用的 shell 接起來。輸出用二進位送出，輸入用文字收進。
/// Text protocol: `i<keys>` input, `p<time>` ping. Server text `s<cols>,<rows>` is the shell size,
/// `x` means the shell ended. The phone never resizes the shell: the PC window decides the size and
/// the phone scrolls sideways, so a narrow phone does not squeeze the PC terminal.
/// 文字協定：`i<按鍵>` 輸入、`p<時間>` 延遲測量；伺服器送 `s<欄>,<列>` 是 shell 大小，`x` 代表 shell 已結束。
/// 手機不會改 shell 大小：大小由電腦視窗決定，手機用左右滑動看，窄螢幕就不會擠壓電腦的終端機。
async fn bridge(ctx: Arc<RemoteCtx>, mut socket: WebSocket) {
	let shell: Arc<Shared> = match ctx.hub.open(&ctx.user, &ctx.launch, 80, 24) {
		Ok(shell) => shell,
		Err(error) => {
			warn!("remote shell failed: {error}");
			let _ = socket.send(Message::Text("x".into())).await;
			return;
		}
	};
	info!("remote connected");
	let (history, mut receiver) = shell.attach();
	let mut offers = shell.offers();
	let mut shown_size = shell.size();
	if socket.send(size_message(shown_size)).await.is_err() {
		return;
	}
	let mut size_tick = tokio::time::interval(std::time::Duration::from_millis(400));
	if !history.is_empty()
		&& socket
			.send(Message::Binary(Bytes::from(history)))
			.await
			.is_err()
	{
		return;
	}
	loop {
		tokio::select! {
			_ = size_tick.tick() => {
				let now = shell.size();
				if now != shown_size {
					shown_size = now;
					if socket.send(size_message(now)).await.is_err() {
						return;
					}
				}
			}
			output = receiver.recv() => match output {
				Ok(bytes) if bytes.is_empty() => {
					let _ = socket.send(Message::Text("x".into())).await;
					return;
				}
				Ok(bytes) => {
					if socket.send(Message::Binary(Bytes::from(bytes))).await.is_err() {
						return;
					}
				}
				Err(RecvError::Lagged(_)) => continue,
				Err(RecvError::Closed) => return,
			},
			offered = offers.recv() => {
				// Only the screen that typed `uuu` or `ddd` gets the offer: "t<json>".
				// 只有輸入 `uuu` 或 `ddd` 的那個畫面會收到邀請："t<json>"。
				if let Ok(offered) = offered
					&& offered.source == Source::Remote
					&& socket.send(Message::Text(format!("t{}", offered.json).into())).await.is_err()
				{
					return;
				}
			}
			incoming = socket.recv() => match incoming {
				Some(Ok(Message::Text(text))) => {
					// "p<time>" is a latency ping: echo it back unchanged. "p<時間>" 是延遲測量，原樣回傳。
					if text.as_str().starts_with('p') {
						if socket.send(Message::Text(text)).await.is_err() {
							break;
						}
					} else {
						handle_text(&shell, text.as_str());
					}
				}
				Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
				Some(Ok(_)) => {}
			},
		}
	}
	info!("remote disconnected");
}

fn handle_text(shell: &Shared, text: &str) {
	if let Some(keys) = text.strip_prefix('i') {
		let _ = shell.write_input(keys.as_bytes(), Source::Remote);
	}
}

/// The `s<cols>,<rows>` message that tells the phone how big the shell is.
/// 告訴手機 shell 多大的 `s<欄>,<列>` 訊息。
fn size_message((cols, rows): (u16, u16)) -> Message {
	Message::Text(format!("s{cols},{rows}").into())
}

#[cfg(test)]
mod tests {
	use super::*;
	use tokio::io::{AsyncReadExt, AsyncWriteExt};
	use tokio::net::{TcpListener, TcpStream};

	/// Send one raw HTTP request and return the whole answer as text.
	/// 送一個原始 HTTP 請求，回傳整個回應文字。
	async fn fetch(port: u16, path: &str, host: &str, login: Option<&str>) -> String {
		let mut stream = TcpStream::connect(("127.0.0.1", port))
			.await
			.expect("connect");
		let mut request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n");
		if let Some(login) = login {
			request.push_str(&format!("Tailscale-User-Login: {login}\r\n"));
		}
		request.push_str("\r\n");
		stream.write_all(request.as_bytes()).await.expect("write");
		// Bytes, because a font is binary. 用位元組讀，因為字體是二進位。
		let mut answer: Vec<u8> = Vec::new();
		stream.read_to_end(&mut answer).await.expect("read");
		String::from_utf8_lossy(&answer).to_string()
	}

	#[tokio::test]
	async fn scripts_are_gzipped_only_when_the_browser_accepts_it() {
		let port = start().await;
		let ask = |encoding: &'static str| async move {
			let mut stream = TcpStream::connect(("127.0.0.1", port))
				.await
				.expect("connect");
			let request = format!(
				"GET /xterm.js HTTP/1.1\r\nHost: {HOST}\r\nConnection: close\r\nTailscale-User-Login: owner@example.com\r\n{encoding}\r\n"
			);
			stream.write_all(request.as_bytes()).await.expect("write");
			let mut answer: Vec<u8> = Vec::new();
			stream.read_to_end(&mut answer).await.expect("read");
			answer
		};
		let packed = ask("Accept-Encoding: gzip\r\n").await;
		let plain = ask("").await;
		let packed_head = String::from_utf8_lossy(&packed[..200]).to_lowercase();
		assert!(
			packed_head.contains("content-encoding: gzip"),
			"{packed_head}"
		);
		assert!(
			!String::from_utf8_lossy(&plain[..200])
				.to_lowercase()
				.contains("content-encoding")
		);
		assert!(
			packed.len() * 2 < plain.len(),
			"{} vs {}",
			packed.len(),
			plain.len()
		);
		let brotli = ask("Accept-Encoding: br, gzip\r\n").await;
		let brotli_head = String::from_utf8_lossy(&brotli[..400]).to_lowercase();
		assert!(
			brotli_head.contains("content-encoding: br"),
			"{brotli_head}"
		);
		assert!(brotli_head.contains("immutable"), "{brotli_head}");
		assert!(brotli.len() < packed.len(), "brotli should beat gzip");
		let page = fetch(port, "/", HOST, Some("owner@example.com")).await;
		assert!(
			page.contains("/xterm.js?v="),
			"the page must carry the asset hash"
		);
		assert!(!page.contains("__V__"), "the placeholder must be filled in");
		assert!(
			!page.contains("__SEP__"),
			"the path separator must be filled in"
		);
		assert!(
			page.contains(&format!(
				"name=\"path-separator\" content=\"{}\"",
				path_separator()
			)),
			"the page must carry this PC's separator"
		);
		assert!(
			page.to_lowercase().contains("no-store"),
			"the page itself is never cached"
		);
	}

	async fn start() -> u16 {
		start_with_hub().await.0
	}

	/// Send one request with a body and return the whole answer as text.
	/// 送一個帶內容的請求，回傳整個回應文字。
	async fn send(
		port: u16,
		method: &str,
		path: &str,
		extra: &[(&str, &str)],
		body: &[u8],
	) -> String {
		let mut stream = TcpStream::connect(("127.0.0.1", port))
			.await
			.expect("connect");
		let mut request = format!(
			"{method} {path} HTTP/1.1\r\nContent-Length: {}\r\nConnection: close\r\n",
			body.len()
		);
		for (name, value) in extra {
			request.push_str(&format!("{name}: {value}\r\n"));
		}
		request.push_str("\r\n");
		stream.write_all(request.as_bytes()).await.expect("write");
		stream.write_all(body).await.expect("body");
		let mut answer: Vec<u8> = Vec::new();
		stream.read_to_end(&mut answer).await.expect("read");
		String::from_utf8_lossy(&answer).to_string()
	}

	#[tokio::test]
	async fn only_the_owner_on_the_right_host_gets_in() {
		let port = start().await;
		let host = "pc.tail1234.ts.net";
		let ok = fetch(port, "/", host, Some("owner@example.com")).await;
		assert!(ok.starts_with("HTTP/1.1 200"), "{ok}");
		assert!(ok.to_lowercase().contains("content-security-policy"));
		assert!(ok.to_lowercase().contains("strict-transport-security"));
		let anonymous = fetch(port, "/", host, None).await;
		assert!(anonymous.starts_with("HTTP/1.1 403"), "{anonymous}");
		let stranger = fetch(port, "/", host, Some("mallory@example.com")).await;
		assert!(stranger.starts_with("HTTP/1.1 403"), "{stranger}");
		let rebound = fetch(port, "/", "evil.com", Some("owner@example.com")).await;
		assert!(rebound.starts_with("HTTP/1.1 403"), "{rebound}");
		let font = fetch(
			port,
			"/fonts/AnnotationMono-ascii.woff2",
			host,
			Some("owner@example.com"),
		)
		.await;
		assert!(
			font.starts_with("HTTP/1.1 200"),
			"{}",
			&font[..font.len().min(200)]
		);
		assert!(font.to_lowercase().contains("max-age=604800"));
		let socket = fetch(port, "/ws", host, Some("mallory@example.com")).await;
		assert!(socket.starts_with("HTTP/1.1 403"), "{socket}");
	}

	const HOST: &str = "pc.tail1234.ts.net";

	/// Headers of a request from the owner's own page. 擁有者自己頁面送出的請求標頭。
	fn owner_page() -> Vec<(&'static str, &'static str)> {
		vec![
			("Host", HOST),
			("Tailscale-User-Login", "owner@example.com"),
			("Origin", "https://pc.tail1234.ts.net"),
			("x-pocket7erm", "1"),
		]
	}

	/// Start a server and keep a handle to its token registry. 啟動伺服器，並留著它的 token 登記簿。
	async fn start_with_hub() -> (u16, Arc<Hub>) {
		let hub = Arc::new(Hub::new());
		let ctx = Arc::new(RemoteCtx {
			hub: Arc::clone(&hub),
			owner: remote_auth::hash_owner("owner@example.com").expect("hash"),
			host: HOST.to_string(),
			user: "andy".to_string(),
			launch: Launch::plain("none"),
		});
		let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
		let port = listener.local_addr().expect("addr").port();
		tokio::spawn(async move {
			let _ = axum::serve(listener, router(ctx)).await;
		});
		(port, hub)
	}

	fn temp_dir(tag: &str) -> PathBuf {
		let dir =
			std::env::temp_dir().join(format!("pocket7erm-http-{}-{tag}", std::process::id()));
		let _ = std::fs::remove_dir_all(&dir);
		std::fs::create_dir_all(&dir).expect("make dir");
		dir
	}

	#[tokio::test]
	async fn upload_saves_into_the_shell_folder_and_never_overwrites() {
		let dir = temp_dir("up");
		let (port, hub) = start_with_hub().await;
		let offer = hub
			.transfers
			.offer(Request::Upload { dir: dir.clone() })
			.expect("offer");
		let page = owner_page();
		let url = format!("/api/upload?token={}&name=%E5%A0%B1%E5%91%8A.txt", offer.t);

		let first = send(port, "POST", &url, &page, b"hello").await;
		assert!(first.starts_with("HTTP/1.1 200"), "{first}");
		let second = send(port, "POST", &url, &page, b"second").await;
		assert!(second.contains("報告 (1).txt"), "{second}");
		assert_eq!(std::fs::read(dir.join("報告.txt")).expect("read"), b"hello");
		assert_eq!(
			std::fs::read(dir.join("報告 (1).txt")).expect("read"),
			b"second"
		);

		for bad in ["..%2Fx", "a%2Fb", "con", "x.p7part"] {
			let url = format!("/api/upload?token={}&name={bad}", offer.t);
			let answer = send(port, "POST", &url, &page, b"x").await;
			assert!(answer.starts_with("HTTP/1.1 400"), "{bad}: {answer}");
		}
		let _ = std::fs::remove_dir_all(&dir);
	}

	#[tokio::test]
	async fn download_sends_a_file_or_a_zip() {
		let dir = temp_dir("down");
		std::fs::write(dir.join("報告.txt"), b"hello").expect("write");
		std::fs::create_dir_all(dir.join("proj")).expect("mkdir");
		std::fs::write(dir.join("proj/a.txt"), b"inside").expect("write");
		let (port, hub) = start_with_hub().await;
		let page = owner_page();

		let one = hub
			.transfers
			.offer(Request::Download {
				items: vec![dir.join("報告.txt")],
			})
			.expect("offer");
		let url = format!("/api/download?token={}", one.t);
		let got = send(port, "GET", &url, &page, b"").await;
		assert!(got.starts_with("HTTP/1.1 200"), "{got}");
		assert!(got.ends_with("hello"), "{got}");
		assert!(
			got.contains("filename*=UTF-8''%E5%A0%B1%E5%91%8A.txt"),
			"{got}"
		);

		let folder = hub
			.transfers
			.offer(Request::Download {
				items: vec![dir.join("proj")],
			})
			.expect("offer");
		let url = format!("/api/download?token={}", folder.t);
		let zipped = send(port, "GET", &url, &page, b"").await;
		assert!(zipped.starts_with("HTTP/1.1 200"), "{zipped}");
		assert!(
			zipped.to_lowercase().contains("application/zip"),
			"{zipped}"
		);
		assert!(zipped.contains("proj.zip"), "{zipped}");
		assert!(zipped.contains("proj/a.txt"), "the zip lists its files");
		let _ = std::fs::remove_dir_all(&dir);
	}

	#[tokio::test]
	async fn a_token_is_not_a_path_and_the_wrong_kind_is_refused() {
		let dir = temp_dir("kind");
		let (port, hub) = start_with_hub().await;
		let page = owner_page();
		let up = hub
			.transfers
			.offer(Request::Upload { dir: dir.clone() })
			.expect("offer");
		// An upload token cannot download, and a made-up token or a path is nothing.
		// 上傳的 token 不能拿來下載，編出來的 token 或路徑什麼都不是。
		let url = format!("/api/download?token={}", up.t);
		let wrong = send(port, "GET", &url, &page, b"").await;
		assert!(wrong.starts_with("HTTP/1.1 400"), "{wrong}");
		for fake in ["", "nope", "../../etc/passwd", "C%3A%2FWindows"] {
			let url = format!("/api/download?token={fake}");
			let answer = send(port, "GET", &url, &page, b"").await;
			assert!(answer.starts_with("HTTP/1.1 404"), "{fake}: {answer}");
		}
		let none = send(port, "GET", "/api/download?path=/etc/passwd", &page, b"").await;
		assert!(none.starts_with("HTTP/1.1 404"), "{none}");
		let _ = std::fs::remove_dir_all(&dir);
	}

	#[tokio::test]
	async fn transfer_routes_refuse_strangers_and_foreign_pages() {
		let dir = temp_dir("deny");
		let (port, hub) = start_with_hub().await;
		let up = hub
			.transfers
			.offer(Request::Upload { dir: dir.clone() })
			.expect("offer");
		let url = format!("/api/upload?token={}&name=a.txt", up.t);

		let stranger = [
			("Host", HOST),
			("Tailscale-User-Login", "mallory@example.com"),
			("Origin", "https://pc.tail1234.ts.net"),
			("x-pocket7erm", "1"),
		];
		let denied = send(port, "POST", &url, &stranger, b"x").await;
		assert!(denied.starts_with("HTTP/1.1 403"), "{denied}");

		// The owner's browser, but another website drives it: wrong Origin, or no custom header.
		// 擁有者的瀏覽器被別的網站操縱：Origin 不對，或沒有自訂標頭。
		let foreign = [
			("Host", HOST),
			("Tailscale-User-Login", "owner@example.com"),
			("Origin", "https://evil.example.com"),
			("x-pocket7erm", "1"),
		];
		let blocked = send(port, "POST", &url, &foreign, b"x").await;
		assert!(blocked.starts_with("HTTP/1.1 403"), "{blocked}");
		let no_header = [
			("Host", HOST),
			("Tailscale-User-Login", "owner@example.com"),
			("Origin", "https://pc.tail1234.ts.net"),
		];
		let blocked = send(port, "POST", &url, &no_header, b"x").await;
		assert!(blocked.starts_with("HTTP/1.1 403"), "{blocked}");
		assert!(!dir.join("a.txt").exists());
		let _ = std::fs::remove_dir_all(&dir);
	}
}
