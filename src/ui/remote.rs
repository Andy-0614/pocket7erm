// rust 1.96 + axum 0.8 + tokio 1.54
// Remote page: a tiny web server on 127.0.0.1 that `tailscale serve` puts behind HTTPS.
// 遠端頁面：只綁 127.0.0.1 的小型網頁伺服器，由 `tailscale serve` 包上 HTTPS。
//
// Every request must carry the Tailscale login header AND match the stored owner hash,
// and the Host must be this PC's Tailscale name. Anything else gets 403.
// 每個請求都要帶 Tailscale 登入標頭且等於已存的擁有者雜湊，Host 必須是這台電腦的 Tailscale 名稱，否則回 403。

use std::collections::HashMap;
use std::io;
use std::sync::Arc;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use futures_util::StreamExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::broadcast::error::RecvError;
use tracing::{info, warn};

use crate::files::{FileError, MAX_UPLOAD_BYTES, Sandbox};
use crate::hub::{Hub, Shared};
use crate::remote_auth::{self, OwnerHash};
use crate::terminal::Launch;

/// Everything the handlers need. 處理函數需要的所有東西
pub struct RemoteCtx {
	pub hub: Arc<Hub>,
	pub owner: OwnerHash,
	/// Expected Host, this PC's Tailscale name. 預期的 Host，也就是這台電腦的 Tailscale 名稱
	pub host: String,
	/// Which user's shell the phone attaches to. 手機接上哪個使用者的 shell
	pub user: String,
	pub launch: Launch,
	/// The one folder the phone may reach. None when it cannot be created: file routes answer 503.
	/// 手機唯一能碰的資料夾。建不起來時為 None：檔案路由回 503。
	pub files: Option<Sandbox>,
}

const PAGE: &str = include_str!("../../web/remote.html");
const REMOTE_JS: &str = include_str!("../../web/remote.js");
const XTERM_JS: &str = include_str!("../../web/vendor/xterm.js");
const XTERM_CSS: &str = include_str!("../../web/vendor/xterm.css");
const FILES_JS: &str = include_str!("../../web/files.js");
const EXTRAS_JS: &str = include_str!("../../web/term_extras.js");
const FAVICON: &str = include_str!("../../web/favicon.svg");
const MONO_FONT: &[u8] = include_bytes!("../../web/vendor/fonts/AnnotationMono-VF.ttf");
const CJK_FONT: &[u8] = include_bytes!("../../web/vendor/fonts/jf-openhuninn-2.1.ttf");

/// Build the router. 建立路由。
pub fn router(ctx: Arc<RemoteCtx>) -> Router {
	Router::new()
		.route("/", get(page))
		.route("/remote.js", get(|| asset(REMOTE_JS, "text/javascript")))
		.route("/files.js", get(|| asset(FILES_JS, "text/javascript")))
		.route("/xterm.js", get(|| asset(XTERM_JS, "text/javascript")))
		.route(
			"/term_extras.js",
			get(|| asset(EXTRAS_JS, "text/javascript")),
		)
		.route("/xterm.css", get(|| asset(XTERM_CSS, "text/css")))
		.route("/favicon.svg", get(|| asset(FAVICON, "image/svg+xml")))
		.route("/fonts/AnnotationMono-VF.ttf", get(|| font(MONO_FONT)))
		.route("/fonts/jf-openhuninn-2.1.ttf", get(|| font(CJK_FONT)))
		.route("/ws", get(socket))
		.route("/api/files", get(files_list))
		.route("/api/download", get(files_download))
		.route("/api/upload", post(files_upload))
		.route("/api/mkdir", post(files_mkdir))
		.route("/api/rename", post(files_rename))
		.route("/api/rm", post(files_remove))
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
	secured(Html(PAGE).into_response())
}

async fn asset(body: &'static str, mime: &'static str) -> Response {
	// Assets are public code, the page itself is behind the owner check.
	// 靜態檔是公開程式碼；頁面本身才有擁有者檢查。
	secured(([(header::CONTENT_TYPE, mime)], body).into_response())
}

/// Fonts are public and big, so let the phone cache them for a week.
/// 字體是公開的又很大，讓手機快取一週。
async fn font(bytes: &'static [u8]) -> Response {
	let mut response = secured(([(header::CONTENT_TYPE, "font/ttf")], bytes).into_response());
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
// Same owner and Host checks as everything else. Changing routes (POST) also need the page's own
// Origin and a custom header, so another website cannot make the phone's browser delete files.
// 與其他路由相同的擁有者與 Host 檢查。會改東西的路由（POST）另外要有本頁自己的 Origin 與自訂標頭，
// 別的網站才不能叫手機的瀏覽器去刪檔案。

/// Header the page adds to every changing request. 頁面在每個會改東西的請求上加的標頭
const WRITE_HEADER: &str = "x-pocket7erm";
/// Read size of a download. 下載時每次讀的大小
const CHUNK_BYTES: usize = 64 * 1024;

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

/// Status code for a refused file operation. 被拒絕的檔案操作對應的狀態碼
fn error_status(error: &FileError) -> StatusCode {
	match error {
		FileError::BadPath | FileError::NotDir | FileError::IsDir => StatusCode::BAD_REQUEST,
		FileError::NotFound => StatusCode::NOT_FOUND,
		FileError::Exists | FileError::NotEmpty => StatusCode::CONFLICT,
		FileError::TooBig => StatusCode::PAYLOAD_TOO_LARGE,
		FileError::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
	}
}

fn error_reply(error: &FileError) -> Response {
	if let FileError::Io(detail) = error {
		warn!("file transfer failed: {detail}");
	}
	json_reply(
		error_status(error),
		&serde_json::json!({ "error": error.code() }),
	)
}

/// Owner check, then the folder. Err is the response to send back.
/// 先驗擁有者，再取資料夾。Err 是要回傳的回應。
fn files_gate<'a>(ctx: &'a RemoteCtx, headers: &HeaderMap) -> Result<&'a Sandbox, Response> {
	if let Some(refused) = deny(ctx, headers) {
		return Err(secured(refused));
	}
	match &ctx.files {
		Some(sandbox) => Ok(sandbox),
		None => Err(json_reply(
			StatusCode::SERVICE_UNAVAILABLE,
			&serde_json::json!({ "error": "unavailable" }),
		)),
	}
}

/// Same as `files_gate`, plus the extra checks for a request that changes something.
/// 與 `files_gate` 相同，再加上會改東西的請求要多做的檢查。
fn write_gate<'a>(ctx: &'a RemoteCtx, headers: &HeaderMap) -> Result<&'a Sandbox, Response> {
	let sandbox: &Sandbox = files_gate(ctx, headers)?;
	let origin = headers
		.get(header::ORIGIN)
		.and_then(|value| value.to_str().ok())
		.unwrap_or("");
	if !remote_auth::origin_allowed(origin, &ctx.host) || !headers.contains_key(WRITE_HEADER) {
		warn!("file change refused: bad origin or missing header");
		return Err(secured(
			(StatusCode::FORBIDDEN, "forbidden").into_response(),
		));
	}
	Ok(sandbox)
}

fn query_value<'a>(query: &'a HashMap<String, String>, key: &str) -> &'a str {
	query.get(key).map_or("", String::as_str)
}

async fn files_list(
	State(ctx): State<Arc<RemoteCtx>>,
	headers: HeaderMap,
	Query(query): Query<HashMap<String, String>>,
) -> Response {
	let listed =
		files_gate(&ctx, &headers).map(|sandbox| sandbox.list(query_value(&query, "path")));
	match listed {
		Err(refused) => refused,
		Ok(Err(error)) => error_reply(&error),
		Ok(Ok(entries)) => json_reply(StatusCode::OK, &serde_json::json!({ "entries": entries })),
	}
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
		if character.is_ascii() {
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

async fn files_download(
	State(ctx): State<Arc<RemoteCtx>>,
	headers: HeaderMap,
	Query(query): Query<HashMap<String, String>>,
) -> Response {
	let found =
		files_gate(&ctx, &headers).map(|sandbox| sandbox.download(query_value(&query, "path")));
	let (path, size) = match found {
		Err(refused) => return refused,
		Ok(Err(error)) => return error_reply(&error),
		Ok(Ok(found)) => found,
	};
	let file = match tokio::fs::File::open(&path).await {
		Ok(file) => file,
		Err(error) => return error_reply(&FileError::from(error)),
	};
	let name: String = path
		.file_name()
		.and_then(|value| value.to_str())
		.unwrap_or("download")
		.to_string();
	let stream = futures_util::stream::unfold(file, |mut file| async move {
		let mut buffer: Vec<u8> = vec![0; CHUNK_BYTES];
		match file.read(&mut buffer).await {
			Ok(0) => None,
			Ok(count) => {
				buffer.truncate(count);
				Some((Ok::<Bytes, io::Error>(Bytes::from(buffer)), file))
			}
			Err(error) => Some((Err(error), file)),
		}
	});
	let mut response: Response = Response::new(Body::from_stream(stream));
	let out = response.headers_mut();
	out.insert(
		header::CONTENT_TYPE,
		HeaderValue::from_static("application/octet-stream"),
	);
	out.insert(header::CONTENT_LENGTH, HeaderValue::from(size));
	if let Ok(value) = HeaderValue::from_str(&attachment(&name)) {
		out.insert(header::CONTENT_DISPOSITION, value);
	}
	secured(response)
}

/// Write the body into the temporary file. Err when it is too big or the connection broke.
/// 把請求內容寫進暫存檔。太大或連線中斷就回 Err。
async fn save_body(body: Body, part: &std::path::Path) -> Result<(), FileError> {
	let mut file = tokio::fs::OpenOptions::new()
		.write(true)
		.create_new(true)
		.open(part)
		.await?;
	let mut stream = body.into_data_stream();
	let mut written: u64 = 0;
	while let Some(chunk) = stream.next().await {
		let chunk = chunk.map_err(|error| FileError::Io(error.to_string()))?;
		written += chunk.len() as u64;
		if written > MAX_UPLOAD_BYTES {
			return Err(FileError::TooBig);
		}
		file.write_all(&chunk).await?;
	}
	file.flush().await?;
	Ok(())
}

async fn files_upload(
	State(ctx): State<Arc<RemoteCtx>>,
	headers: HeaderMap,
	Query(query): Query<HashMap<String, String>>,
	body: Body,
) -> Response {
	let sandbox: &Sandbox = match write_gate(&ctx, &headers) {
		Ok(sandbox) => sandbox,
		Err(refused) => return refused,
	};
	let announced: u64 = headers
		.get(header::CONTENT_LENGTH)
		.and_then(|value| value.to_str().ok())
		.and_then(|text| text.parse().ok())
		.unwrap_or(0);
	if announced > MAX_UPLOAD_BYTES {
		return error_reply(&FileError::TooBig);
	}
	let (target, part) =
		match sandbox.upload_target(query_value(&query, "path"), query_value(&query, "name")) {
			Ok(found) => found,
			Err(error) => return error_reply(&error),
		};
	// A leftover temporary file from a broken upload is safe to replace.
	// 中斷的上傳留下的暫存檔可以直接換掉。
	let _ = tokio::fs::remove_file(&part).await;
	let saved: Result<(), FileError> = save_body(body, &part).await;
	if let Err(error) = saved {
		let _ = tokio::fs::remove_file(&part).await;
		return error_reply(&error);
	}
	if let Err(error) = tokio::fs::rename(&part, &target).await {
		let _ = tokio::fs::remove_file(&part).await;
		return error_reply(&FileError::from(error));
	}
	let name: String = target
		.file_name()
		.and_then(|value| value.to_str())
		.unwrap_or("")
		.to_string();
	info!("file received");
	json_reply(StatusCode::OK, &serde_json::json!({ "name": name }))
}

/// Run one folder-changing operation behind the write checks and answer with its result.
/// 在寫入檢查之後執行一個會改動資料夾的操作，並回報結果。
fn change_reply(
	ctx: &RemoteCtx,
	headers: &HeaderMap,
	run: impl FnOnce(&Sandbox) -> Result<(), FileError>,
) -> Response {
	let sandbox: &Sandbox = match write_gate(ctx, headers) {
		Ok(sandbox) => sandbox,
		Err(refused) => return refused,
	};
	match run(sandbox) {
		Ok(()) => json_reply(StatusCode::OK, &serde_json::json!({})),
		Err(error) => error_reply(&error),
	}
}

async fn files_mkdir(
	State(ctx): State<Arc<RemoteCtx>>,
	headers: HeaderMap,
	Query(query): Query<HashMap<String, String>>,
) -> Response {
	change_reply(&ctx, &headers, |sandbox| {
		sandbox.make_dir(query_value(&query, "path"))
	})
}

async fn files_rename(
	State(ctx): State<Arc<RemoteCtx>>,
	headers: HeaderMap,
	Query(query): Query<HashMap<String, String>>,
) -> Response {
	change_reply(&ctx, &headers, |sandbox| {
		sandbox.rename(query_value(&query, "path"), query_value(&query, "to"))
	})
}

async fn files_remove(
	State(ctx): State<Arc<RemoteCtx>>,
	headers: HeaderMap,
	Query(query): Query<HashMap<String, String>>,
) -> Response {
	change_reply(&ctx, &headers, |sandbox| {
		sandbox.remove(query_value(&query, "path"))
	})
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
		let _ = shell.write_input(keys.as_bytes());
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

	async fn start() -> u16 {
		start_with(None).await
	}

	async fn start_with(files: Option<Sandbox>) -> u16 {
		let ctx = Arc::new(RemoteCtx {
			hub: Arc::new(Hub::new()),
			owner: remote_auth::hash_owner("owner@example.com").expect("hash"),
			host: "pc.tail1234.ts.net".to_string(),
			user: "andy".to_string(),
			launch: Launch::plain("none"),
			files,
		});
		let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
		let port = listener.local_addr().expect("addr").port();
		tokio::spawn(async move {
			let _ = axum::serve(listener, router(ctx)).await;
		});
		port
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
			"/fonts/AnnotationMono-VF.ttf",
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

	#[tokio::test]
	async fn files_work_for_the_owner_and_stay_inside_the_folder() {
		let folder = std::env::temp_dir().join(format!("pocket7erm-http-{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&folder);
		let port = start_with(Some(Sandbox::open(&folder).expect("open"))).await;
		let page = owner_page();

		let made = send(port, "POST", "/api/mkdir?path=docs", &page, b"").await;
		assert!(made.starts_with("HTTP/1.1 200"), "{made}");
		let up = send(
			port,
			"POST",
			"/api/upload?path=docs&name=%E5%A0%B1%E5%91%8A.txt",
			&page,
			b"hello",
		)
		.await;
		assert!(up.starts_with("HTTP/1.1 200"), "{up}");
		let again = send(
			port,
			"POST",
			"/api/upload?path=docs&name=%E5%A0%B1%E5%91%8A.txt",
			&page,
			b"second",
		)
		.await;
		assert!(again.contains("報告 (1).txt"), "{again}");

		let list = send(port, "GET", "/api/files?path=docs", &page, b"").await;
		assert!(
			list.contains("報告.txt") && list.contains("報告 (1).txt"),
			"{list}"
		);
		assert!(!list.contains(".p7part"), "{list}");

		let got = send(
			port,
			"GET",
			"/api/download?path=docs/%E5%A0%B1%E5%91%8A.txt",
			&page,
			b"",
		)
		.await;
		assert!(got.starts_with("HTTP/1.1 200"), "{got}");
		assert!(got.ends_with("hello"), "{got}");
		assert!(
			got.contains("filename*=UTF-8''%E5%A0%B1%E5%91%8A.txt"),
			"{got}"
		);

		let renamed = send(port, "POST", "/api/rename?path=docs/a&to=b", &page, b"").await;
		assert!(renamed.starts_with("HTTP/1.1 404"), "{renamed}");
		let removed = send(
			port,
			"POST",
			"/api/rm?path=docs/%E5%A0%B1%E5%91%8A.txt",
			&page,
			b"",
		)
		.await;
		assert!(removed.starts_with("HTTP/1.1 200"), "{removed}");

		for escape in ["../x", "docs/../../x", "C%3A/Windows", "..%5Cx"] {
			let read = send(
				port,
				"GET",
				&format!("/api/download?path={escape}"),
				&page,
				b"",
			)
			.await;
			assert!(read.starts_with("HTTP/1.1 400"), "{escape}: {read}");
			let write = send(
				port,
				"POST",
				&format!("/api/upload?path={escape}&name=a"),
				&page,
				b"x",
			)
			.await;
			assert!(write.starts_with("HTTP/1.1 400"), "{escape}: {write}");
		}
		let _ = std::fs::remove_dir_all(&folder);
	}

	#[tokio::test]
	async fn file_routes_refuse_strangers_and_foreign_pages() {
		let folder =
			std::env::temp_dir().join(format!("pocket7erm-http-deny-{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&folder);
		let port = start_with(Some(Sandbox::open(&folder).expect("open"))).await;

		let stranger = [
			("Host", HOST),
			("Tailscale-User-Login", "mallory@example.com"),
			("Origin", "https://pc.tail1234.ts.net"),
			("x-pocket7erm", "1"),
		];
		let denied = send(port, "GET", "/api/files", &stranger, b"").await;
		assert!(denied.starts_with("HTTP/1.1 403"), "{denied}");
		let denied = send(port, "POST", "/api/mkdir?path=x", &stranger, b"").await;
		assert!(denied.starts_with("HTTP/1.1 403"), "{denied}");

		// The owner's browser, but another website drives it: wrong Origin, or no custom header.
		// 擁有者的瀏覽器被別的網站操縱：Origin 不對，或沒有自訂標頭。
		let foreign = [
			("Host", HOST),
			("Tailscale-User-Login", "owner@example.com"),
			("Origin", "https://evil.example.com"),
			("x-pocket7erm", "1"),
		];
		let blocked = send(port, "POST", "/api/mkdir?path=x", &foreign, b"").await;
		assert!(blocked.starts_with("HTTP/1.1 403"), "{blocked}");
		let no_header = [
			("Host", HOST),
			("Tailscale-User-Login", "owner@example.com"),
			("Origin", "https://pc.tail1234.ts.net"),
		];
		let blocked = send(port, "POST", "/api/rm?path=x", &no_header, b"").await;
		assert!(blocked.starts_with("HTTP/1.1 403"), "{blocked}");
		assert!(!folder.join("x").exists());
		let _ = std::fs::remove_dir_all(&folder);
	}

	#[tokio::test]
	async fn file_routes_answer_503_without_a_folder() {
		let port = start().await;
		let page = owner_page();
		let answer = send(port, "GET", "/api/files", &page, b"").await;
		assert!(answer.starts_with("HTTP/1.1 503"), "{answer}");
	}
}
