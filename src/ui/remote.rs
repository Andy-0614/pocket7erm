// rust 1.96 + axum 0.8 + tokio 1.54
// Remote page: a tiny web server on 127.0.0.1 that `tailscale serve` puts behind HTTPS.
// 遠端頁面：只綁 127.0.0.1 的小型網頁伺服器，由 `tailscale serve` 包上 HTTPS。
//
// Every request must carry the Tailscale login header AND match the stored owner hash,
// and the Host must be this PC's Tailscale name. Anything else gets 403.
// 每個請求都要帶 Tailscale 登入標頭且等於已存的擁有者雜湊，Host 必須是這台電腦的 Tailscale 名稱，否則回 403。

use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use tokio::sync::broadcast::error::RecvError;
use tracing::{info, warn};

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
}

const PAGE: &str = include_str!("../../web/remote.html");
const REMOTE_JS: &str = include_str!("../../web/remote.js");
const XTERM_JS: &str = include_str!("../../web/vendor/xterm.js");
const XTERM_CSS: &str = include_str!("../../web/vendor/xterm.css");
const EXTRAS_JS: &str = include_str!("../../web/term_extras.js");
const FAVICON: &str = include_str!("../../web/favicon.svg");
const MONO_FONT: &[u8] = include_bytes!("../../web/vendor/fonts/AnnotationMono-VF.ttf");
const CJK_FONT: &[u8] = include_bytes!("../../web/vendor/fonts/jf-openhuninn-2.1.ttf");

/// Build the router. 建立路由。
pub fn router(ctx: Arc<RemoteCtx>) -> Router {
	Router::new()
		.route("/", get(page))
		.route("/remote.js", get(|| asset(REMOTE_JS, "text/javascript")))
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
		let ctx = Arc::new(RemoteCtx {
			hub: Arc::new(Hub::new()),
			owner: remote_auth::hash_owner("owner@example.com").expect("hash"),
			host: "pc.tail1234.ts.net".to_string(),
			user: "andy".to_string(),
			launch: Launch::plain("none"),
		});
		let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
		let port = listener.local_addr().expect("addr").port();
		tokio::spawn(async move {
			let _ = axum::serve(listener, router(ctx)).await;
		});
		port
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
}
