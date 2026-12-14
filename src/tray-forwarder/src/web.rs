// rust 1.96 + axum 0.8 + tokio 1.54 + rust-embed 8.14 + qrcode 0.15
// 網頁控制台：REST API、SSE 即時同步、WebSocket 終端機、靜態檔、QR Code。
// 只綁 127.0.0.1，對外由 tailscale serve 代理，身分靠 Tailscale-User-Login 標頭。

use std::convert::Infallible;
use std::io;
use std::sync::Arc;

use axum::extract::ws::{Message, WebSocket};
use axum::extract::{Request, State, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::stream::{Stream, unfold};
use qrcode::QrCode;
use qrcode::render::svg;
use rust_embed::RustEmbed;
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;
use tower_http::compression::CompressionLayer;
use tracing::{info, warn};

use crate::state::{SharedState, Snapshot};
use crate::terminal::{self, Session};

/// 把 web/ 資料夾嵌進執行檔（debug 建置時直接讀硬碟，改前端不用重編）
#[derive(RustEmbed)]
#[folder = "web/"]
struct Assets;

/// 網頁用得到的設定。
pub struct WebSettings {
	pub allowed_logins: Vec<String>,
	pub terminal_enabled: bool,
	pub shell: String,
	pub public_url: String,
}

#[derive(Clone)]
pub struct WebContext {
	pub state: SharedState,
	pub settings: Arc<WebSettings>,
}

/// 回給前端的完整畫面資料。
#[derive(Serialize)]
struct StateView {
	#[serde(flatten)]
	snapshot: Snapshot,
	terminal_enabled: bool,
}

#[derive(Deserialize)]
struct EnabledBody {
	enabled: bool,
}

#[derive(Deserialize)]
struct UserBody {
	name: String,
}

/// 只綁本機。
pub async fn bind(port: u16) -> io::Result<TcpListener> {
	TcpListener::bind(("127.0.0.1", port)).await
}

pub async fn serve(listener: TcpListener, context: WebContext) -> io::Result<()> {
	axum::serve(listener, router(context)).await
}

pub fn router(context: WebContext) -> Router {
	Router::new()
		.route("/api/state", get(get_state))
		.route("/api/enabled", post(set_enabled))
		.route("/api/user", post(set_user))
		.route("/api/events", get(events))
		.route("/api/terminal", get(terminal_socket))
		.route("/qr", get(qr_code))
		.fallback(static_file)
		.layer(CompressionLayer::new())
		.layer(middleware::from_fn_with_state(context.clone(), guard))
		.with_state(context)
}

// ---------- 身分與來源檢查 ----------

/// 每個請求都先過這關：
/// 1. 帶 Tailscale-User-Login 的，帳號必須在白名單（白名單是空的就全部拒絕）。
/// 2. 沒帶的，只有 Host 是本機位址才放行。tailscale funnel 進來的請求沒有這個標頭，
///    但 Host 是公開網域，會在這裡被擋掉。同時也擋掉 DNS rebinding。
/// 3. 有 Origin 的，必須與 Host 相同，擋掉別的網站對本機發的跨站請求與 WebSocket 劫持。
async fn guard(State(context): State<WebContext>, request: Request, next: Next) -> Response {
	let headers: &HeaderMap = request.headers();
	let host: String = header_text(headers, "host").to_ascii_lowercase();
	let login: String = header_text(headers, "tailscale-user-login");

	if !login.is_empty() {
		let mut allowed: bool = false;
		for candidate in &context.settings.allowed_logins {
			if candidate.eq_ignore_ascii_case(&login) {
				allowed = true;
			}
		}
		if !allowed {
			warn!("rejected {login}: not in allowed_logins");
			return (StatusCode::FORBIDDEN, "forbidden: account not allowed").into_response();
		}
	} else if !is_local_host(&host) {
		warn!("rejected request without Tailscale identity and non-local Host: {host}");
		return (StatusCode::FORBIDDEN, "forbidden: no identity").into_response();
	}

	let origin: String = header_text(headers, "origin").to_ascii_lowercase();
	if !origin.is_empty() {
		let origin_host: &str = origin
			.strip_prefix("https://")
			.or_else(|| origin.strip_prefix("http://"))
			.unwrap_or("");
		if origin_host != host {
			warn!("rejected cross-site request: Origin {origin} differs from Host {host}");
			return (StatusCode::FORBIDDEN, "forbidden: origin mismatch").into_response();
		}
	}
	next.run(request).await
}

fn header_text(headers: &HeaderMap, name: &str) -> String {
	match headers.get(name) {
		Some(value) => value.to_str().unwrap_or("").trim().to_string(),
		None => String::new(),
	}
}

fn is_local_host(host: &str) -> bool {
	let name: &str = match host.rsplit_once(':') {
		Some((before, after)) if !after.contains(']') => before,
		_ => host,
	};
	name == "127.0.0.1" || name == "localhost" || name == "[::1]"
}

// ---------- API ----------

fn view_of(context: &WebContext) -> StateView {
	StateView {
		snapshot: context.state.snapshot(),
		terminal_enabled: context.settings.terminal_enabled,
	}
}

async fn get_state(State(context): State<WebContext>) -> Json<StateView> {
	Json(view_of(&context))
}

async fn set_enabled(
	State(context): State<WebContext>,
	Json(body): Json<EnabledBody>,
) -> Json<StateView> {
	context.state.set_enabled(body.enabled);
	Json(view_of(&context))
}

async fn set_user(State(context): State<WebContext>, Json(body): Json<UserBody>) -> Response {
	match context.state.select_user(&body.name) {
		Ok(_) => Json(view_of(&context)).into_response(),
		Err(error) => (StatusCode::BAD_REQUEST, error.to_string()).into_response(),
	}
}

/// SSE：一連上就送目前狀態，之後每次狀態改變再送一次。
async fn events(
	State(context): State<WebContext>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
	let receiver = context.state.subscribe();
	let terminal_enabled: bool = context.settings.terminal_enabled;
	let stream = unfold((receiver, true), move |(mut receiver, first)| async move {
		if !first && receiver.changed().await.is_err() {
			return None;
		}
		let view = StateView {
			snapshot: receiver.borrow_and_update().clone(),
			terminal_enabled,
		};
		let data: String = serde_json::to_string(&view).unwrap_or_default();
		let event: Result<Event, Infallible> = Ok(Event::default().data(data));
		Some((event, (receiver, false)))
	});
	Sse::new(stream).keep_alive(KeepAlive::default())
}

// ---------- 終端機 WebSocket ----------

/// 前端傳來的訊息：t = "i" 是輸入（d），t = "r" 是調整大小（c 欄、r 列）。
#[derive(Deserialize)]
struct ClientMessage {
	t: String,
	d: Option<String>,
	c: Option<u16>,
	r: Option<u16>,
}

async fn terminal_socket(State(context): State<WebContext>, upgrade: WebSocketUpgrade) -> Response {
	if !context.settings.terminal_enabled {
		return (StatusCode::NOT_FOUND, "terminal is disabled").into_response();
	}
	let shell: String = terminal::pick_shell(&context.settings.shell);
	upgrade.on_upgrade(move |socket| run_terminal(socket, shell))
}

async fn run_terminal(mut socket: WebSocket, shell: String) {
	let (mut session, mut output) = match Session::spawn(&shell, 80, 24) {
		Ok(pair) => pair,
		Err(error) => {
			let detail: String = format!("{shell}: {error}");
			let text: String =
				serde_json::json!({ "t": "error", "code": "shell_failed", "detail": detail })
					.to_string();
			let _ = socket.send(Message::Text(text.into())).await;
			return;
		}
	};
	info!("terminal started: {shell}");
	loop {
		tokio::select! {
			chunk = output.recv() => match chunk {
				Some(bytes) => {
					if socket.send(Message::Binary(bytes.into())).await.is_err() {
						break;
					}
				}
				None => break,
			},
			incoming = socket.recv() => match incoming {
				Some(Ok(Message::Text(text))) => handle_client_message(&mut session, text.as_str()),
				Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
				Some(Ok(_)) => {}
			},
		}
	}
	info!("terminal ended");
}

fn handle_client_message(session: &mut Session, text: &str) {
	let message: ClientMessage = match serde_json::from_str(text) {
		Ok(message) => message,
		Err(_) => return,
	};
	if message.t == "i" {
		if let Some(data) = message.d {
			let _ = session.write_input(data.as_bytes());
		}
	} else if message.t == "r" {
		let cols: u16 = message.c.unwrap_or(80).clamp(1, 500);
		let rows: u16 = message.r.unwrap_or(24).clamp(1, 500);
		let _ = session.resize(cols, rows);
	}
}

// ---------- QR Code 與靜態檔 ----------

/// 給手機掃的 QR Code，內容是設定檔的 public_url。
async fn qr_code(State(context): State<WebContext>) -> Response {
	let url: &str = context.settings.public_url.trim();
	if url.is_empty() {
		return (
			StatusCode::NOT_FOUND,
			"Set public_url in config.toml / 請先在 config.toml 設定 public_url",
		)
			.into_response();
	}
	let code = match QrCode::new(url.as_bytes()) {
		Ok(code) => code,
		Err(error) => {
			return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
		}
	};
	let image: String = code.render::<svg::Color>().min_dimensions(320, 320).build();
	([(header::CONTENT_TYPE, "image/svg+xml")], image).into_response()
}

async fn static_file(uri: Uri) -> Response {
	let mut path: String = uri.path().trim_start_matches('/').to_string();
	if path.is_empty() {
		path = "index.html".to_string();
	}
	if path.starts_with('.') || path.contains("/.") {
		return StatusCode::NOT_FOUND.into_response();
	}
	match Assets::get(&path) {
		Some(file) => {
			let headers = [
				(header::CONTENT_TYPE, mime_of(&path)),
				(header::CACHE_CONTROL, "no-cache"),
			];
			(headers, file.data.into_owned()).into_response()
		}
		None => StatusCode::NOT_FOUND.into_response(),
	}
}

fn mime_of(path: &str) -> &'static str {
	let extension: &str = path.rsplit('.').next().unwrap_or("");
	match extension {
		"html" => "text/html; charset=utf-8",
		"css" => "text/css; charset=utf-8",
		"js" => "text/javascript; charset=utf-8",
		"json" | "webmanifest" => "application/manifest+json",
		"svg" => "image/svg+xml",
		"png" => "image/png",
		"txt" => "text/plain; charset=utf-8",
		_ => "application/octet-stream",
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::state::{AppState, UserEntry};
	use axum::body::Body;
	use axum::http::Request as HttpRequest;
	use tower::ServiceExt;

	fn context(terminal_enabled: bool, allowed: &[&str]) -> WebContext {
		let users = vec![
			UserEntry {
				name: "alice".to_string(),
				target_port: 3001,
			},
			UserEntry {
				name: "bob".to_string(),
				target_port: 3002,
			},
		];
		let settings = WebSettings {
			allowed_logins: allowed.iter().map(|login| login.to_string()).collect(),
			terminal_enabled,
			shell: String::new(),
			public_url: "https://pc.example.ts.net".to_string(),
		};
		WebContext {
			state: AppState::new(users, "alice").unwrap(),
			settings: Arc::new(settings),
		}
	}

	async fn status_of(context: WebContext, request: HttpRequest<Body>) -> StatusCode {
		router(context).oneshot(request).await.unwrap().status()
	}

	fn get_request(uri: &str, headers: &[(&str, &str)]) -> HttpRequest<Body> {
		let mut builder = HttpRequest::builder().uri(uri);
		for (name, value) in headers {
			builder = builder.header(*name, *value);
		}
		builder.body(Body::empty()).unwrap()
	}

	fn post_request(uri: &str, headers: &[(&str, &str)], body: &str) -> HttpRequest<Body> {
		let mut builder = HttpRequest::builder()
			.method("POST")
			.uri(uri)
			.header("content-type", "application/json");
		for (name, value) in headers {
			builder = builder.header(*name, *value);
		}
		builder.body(Body::from(body.to_string())).unwrap()
	}

	#[tokio::test]
	async fn local_host_without_login_is_allowed() {
		let request = get_request("/api/state", &[("host", "127.0.0.1:7777")]);
		assert_eq!(
			status_of(context(false, &[]), request).await,
			StatusCode::OK
		);
	}

	#[tokio::test]
	async fn public_host_without_login_is_rejected() {
		let request = get_request("/api/state", &[("host", "pc.example.ts.net")]);
		assert_eq!(
			status_of(context(false, &["me@example.com"]), request).await,
			StatusCode::FORBIDDEN
		);
	}

	#[tokio::test]
	async fn listed_login_is_allowed() {
		let headers = [
			("host", "pc.example.ts.net"),
			("tailscale-user-login", "Me@Example.com"),
		];
		let request = get_request("/api/state", &headers);
		assert_eq!(
			status_of(context(false, &["me@example.com"]), request).await,
			StatusCode::OK
		);
	}

	#[tokio::test]
	async fn unlisted_login_is_rejected() {
		let headers = [
			("host", "pc.example.ts.net"),
			("tailscale-user-login", "eve@example.com"),
		];
		let request = get_request("/api/state", &headers);
		assert_eq!(
			status_of(context(false, &["me@example.com"]), request).await,
			StatusCode::FORBIDDEN
		);
	}

	#[tokio::test]
	async fn empty_allow_list_rejects_every_login() {
		let headers = [
			("host", "pc.example.ts.net"),
			("tailscale-user-login", "me@example.com"),
		];
		let request = get_request("/api/state", &headers);
		assert_eq!(
			status_of(context(false, &[]), request).await,
			StatusCode::FORBIDDEN
		);
	}

	#[tokio::test]
	async fn cross_site_post_is_rejected_and_state_unchanged() {
		let ctx = context(false, &[]);
		let headers = [
			("host", "127.0.0.1:7777"),
			("origin", "https://evil.example"),
		];
		let request = post_request("/api/enabled", &headers, r#"{"enabled":true}"#);
		assert_eq!(status_of(ctx.clone(), request).await, StatusCode::FORBIDDEN);
		assert!(!ctx.state.snapshot().enabled);
	}

	#[tokio::test]
	async fn same_origin_post_changes_state() {
		let ctx = context(false, &[]);
		let headers = [
			("host", "127.0.0.1:7777"),
			("origin", "http://127.0.0.1:7777"),
		];
		let request = post_request("/api/enabled", &headers, r#"{"enabled":true}"#);
		assert_eq!(status_of(ctx.clone(), request).await, StatusCode::OK);
		assert!(ctx.state.snapshot().enabled);
	}

	#[tokio::test]
	async fn unknown_user_is_bad_request() {
		let ctx = context(false, &[]);
		let request = post_request(
			"/api/user",
			&[("host", "localhost:7777")],
			r#"{"name":"mallory"}"#,
		);
		assert_eq!(
			status_of(ctx.clone(), request).await,
			StatusCode::BAD_REQUEST
		);
		assert_eq!(ctx.state.snapshot().current_user, "alice");
	}

	#[tokio::test]
	async fn known_user_is_selected() {
		let ctx = context(false, &[]);
		let request = post_request(
			"/api/user",
			&[("host", "localhost:7777")],
			r#"{"name":"bob"}"#,
		);
		assert_eq!(status_of(ctx.clone(), request).await, StatusCode::OK);
		assert_eq!(ctx.state.snapshot().current_user, "bob");
	}

	#[tokio::test]
	async fn qr_code_is_svg_when_public_url_set() {
		let request = get_request("/qr", &[("host", "127.0.0.1:7777")]);
		let response = router(context(false, &[])).oneshot(request).await.unwrap();
		assert_eq!(response.status(), StatusCode::OK);
		assert_eq!(
			response.headers().get("content-type").unwrap(),
			"image/svg+xml"
		);
	}

	#[test]
	fn local_host_detection() {
		assert!(is_local_host("127.0.0.1:7777"));
		assert!(is_local_host("localhost"));
		assert!(!is_local_host("pc.example.ts.net"));
		assert!(!is_local_host("127.0.0.1.evil.example"));
	}
}
