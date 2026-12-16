// rust 1.96 + tokio 1.54
// Terminal hub: one persistent shell per user, shared by the desktop window and the remote page.
// 終端機中樞：每個使用者一個常駐 shell，桌面視窗與遠端網頁共用同一個。

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use tokio::sync::{broadcast, mpsc};

use crate::terminal::{Launch, Session};
use crate::transfer::{OscFilter, Registry, offer_json, parse_request};

/// Scrollback kept per shell so a late viewer can see earlier output.
/// 每個 shell 保留的歷史輸出上限，晚加入的畫面才看得到之前的內容。
const SCROLLBACK_LIMIT: usize = 256 * 1024;

/// Which screen typed into the shell last. A `uuu` or `ddd` answers on that screen only.
/// 最後是哪個畫面對 shell 輸入。`uuu` 或 `ddd` 只在那個畫面回應。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
	Desktop,
	Remote,
}

impl Source {
	fn code(self) -> u8 {
		match self {
			Source::Desktop => 0,
			Source::Remote => 1,
		}
	}
}

/// A transfer offer for the screen that typed the command: JSON with a token, never a path.
/// 給輸入指令那個畫面的傳檔邀請：JSON，裡面是 token，不是路徑。
#[derive(Clone, Debug)]
pub struct Offered {
	pub source: Source,
	pub json: String,
}

/// One running shell plus its output fan-out.
/// 一個執行中的 shell，以及把輸出分給所有觀看者的管道。
pub struct Shared {
	pub id: u32,
	session: Mutex<Session>,
	sender: broadcast::Sender<Vec<u8>>,
	offers: broadcast::Sender<Offered>,
	last_source: AtomicU8,
	scrollback: Mutex<Vec<u8>>,
	ended: AtomicBool,
	/// Current terminal size (cols, rows). Set by the desktop window; the phone only reads it.
	/// 目前終端機大小（欄、列）。由桌面視窗決定，手機只讀取。
	size: Mutex<(u16, u16)>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
	mutex
		.lock()
		.unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Shared {
	/// A shell with empty history and no viewers yet. 還沒有歷史、也還沒有觀看者的 shell。
	fn new(id: u32, session: Session, size: (u16, u16)) -> Shared {
		let (sender, _) = broadcast::channel::<Vec<u8>>(256);
		let (offers, _) = broadcast::channel::<Offered>(16);
		Shared {
			id,
			session: Mutex::new(session),
			sender,
			offers,
			last_source: AtomicU8::new(Source::Desktop.code()),
			scrollback: Mutex::new(Vec::new()),
			ended: AtomicBool::new(false),
			size: Mutex::new(size),
		}
	}

	/// Subscribe and get the history in one step, so no output is lost or doubled in between.
	/// 訂閱並同時取得歷史，中間不漏也不重複。
	pub fn attach(&self) -> (Vec<u8>, broadcast::Receiver<Vec<u8>>) {
		let history = lock(&self.scrollback);
		let receiver = self.sender.subscribe();
		(history.clone(), receiver)
	}

	/// Watch for transfer offers made by `uuu` and `ddd`. 接收 `uuu` 與 `ddd` 產生的傳檔邀請。
	pub fn offers(&self) -> broadcast::Receiver<Offered> {
		self.offers.subscribe()
	}

	pub fn is_ended(&self) -> bool {
		self.ended.load(Ordering::Relaxed)
	}

	pub fn write_input(&self, data: &[u8], source: Source) -> Result<(), String> {
		self.last_source.store(source.code(), Ordering::Relaxed);
		lock(&self.session)
			.write_input(data)
			.map_err(|error| error.to_string())
	}

	pub fn resize(&self, cols: u16, rows: u16) -> Result<(), String> {
		let (cols, rows) = (cols.clamp(1, 500), rows.clamp(1, 500));
		lock(&self.session).resize(cols, rows)?;
		*lock(&self.size) = (cols, rows);
		Ok(())
	}

	/// The size the shell runs at, so a viewer can draw the same grid. Shell 目前的大小，觀看者照這個格子畫。
	pub fn size(&self) -> (u16, u16) {
		*lock(&self.size)
	}

	fn last_source(&self) -> Source {
		if self.last_source.load(Ordering::Relaxed) == Source::Remote.code() {
			Source::Remote
		} else {
			Source::Desktop
		}
	}

	/// Turn one private sequence from the shell into an offer for the screen that typed the command.
	/// 把 shell 發的一段私有序列變成邀請，給輸入指令的那個畫面。
	fn offer(&self, body: &[u8], nonce: &str, registry: &Registry) {
		let Some(parsed) = parse_request(body, nonce) else {
			return;
		};
		if let Some(json) = offer_json(registry, parsed) {
			let _ = self.offers.send(Offered {
				source: self.last_source(),
				json,
			});
		}
	}

	/// Feed shell output to the history and to every viewer. An empty chunk means the shell ended.
	/// 把 shell 的輸出存進歷史並分給所有觀看者；空的一塊代表 shell 結束。
	fn publish(&self, bytes: Vec<u8>) {
		let mut history = lock(&self.scrollback);
		history.extend_from_slice(&bytes);
		if history.len() > SCROLLBACK_LIMIT {
			let excess = history.len() - SCROLLBACK_LIMIT;
			history.drain(..excess);
		}
		let _ = self.sender.send(bytes);
	}
}

/// Most shells alive at once. 同時活著的 shell 上限。
const MAX_SHELLS: usize = 16;

/// All shells, found by user name.
/// 所有 shell，用使用者名稱找。
pub struct Hub {
	shells: Mutex<HashMap<String, Arc<Shared>>>,
	next_id: AtomicU32,
	/// Tokens of `uuu` and `ddd` requests, for the remote page and the desktop window.
	/// `uuu` 與 `ddd` 請求的 token，給遠端網頁與桌面視窗用。
	pub transfers: Arc<Registry>,
}

impl Default for Hub {
	fn default() -> Hub {
		Hub::new()
	}
}

impl Hub {
	pub fn new() -> Hub {
		Hub {
			shells: Mutex::new(HashMap::new()),
			next_id: AtomicU32::new(1),
			transfers: Arc::new(Registry::new()),
		}
	}

	/// Return the user's live shell, or start one. An ended shell is replaced.
	/// 回傳該使用者還活著的 shell；沒有就開一個，已結束的會被換掉。
	pub fn open(
		&self,
		user: &str,
		launch: &Launch,
		cols: u16,
		rows: u16,
	) -> Result<Arc<Shared>, String> {
		let mut shells = lock(&self.shells);
		if let Some(existing) = shells.get(user)
			&& !existing.is_ended()
		{
			return Ok(Arc::clone(existing));
		}
		// One shell per user name, so this only matters with a very long user list. Count the live ones.
		// 每個使用者名稱一個 shell，所以只有使用者清單很長時才會碰到。算還活著的。
		let live = shells.values().filter(|shell| !shell.is_ended()).count();
		if live >= MAX_SHELLS {
			return Err("too_many_shells".to_string());
		}
		let (session, output) = Session::spawn(launch, cols.clamp(1, 500), rows.clamp(1, 500))?;
		let shared = Arc::new(Shared::new(
			self.next_id.fetch_add(1, Ordering::Relaxed),
			session,
			(cols.clamp(1, 500), rows.clamp(1, 500)),
		));
		shells.insert(user.to_string(), Arc::clone(&shared));
		let nonce: Option<String> = launch.transfer.as_ref().map(|hook| hook.nonce.clone());
		pump(
			Arc::clone(&shared),
			output,
			nonce,
			Arc::clone(&self.transfers),
		);
		Ok(shared)
	}

	pub fn by_id(&self, id: u32) -> Option<Arc<Shared>> {
		lock(&self.shells)
			.values()
			.find(|shell| shell.id == id)
			.cloned()
	}

	/// Drop the user's shell. The child process ends with it.
	/// 移除該使用者的 shell，子程序一併結束。
	pub fn close_user(&self, user: &str) {
		lock(&self.shells).remove(user);
	}

	/// Drop every shell, used when the app quits.
	/// 移除全部 shell，結束 App 時用。
	pub fn clear(&self) {
		lock(&self.shells).clear();
	}
}

/// Move PTY output from the blocking reader into the shared fan-out.
/// 把 PTY 的輸出從阻塞讀取端搬進共用的分流。
/// The private `uuu` and `ddd` sequences are taken out of the output on the way: they are not text for the screen.
/// 路上會把私有的 `uuu` 與 `ddd` 序列從輸出拿掉：它們不是要給畫面看的文字。
fn pump(
	shared: Arc<Shared>,
	mut output: mpsc::Receiver<Vec<u8>>,
	nonce: Option<String>,
	registry: Arc<Registry>,
) {
	// A plain thread keeps core free of any UI or runtime package.
	// 用一般執行緒，core 不必依賴任何視窗或執行環境套件。
	std::thread::spawn(move || {
		let mut filter = OscFilter::new();
		while let Some(bytes) = output.blocking_recv() {
			let (shown, requests) = filter.feed(&bytes);
			if let Some(code) = &nonce {
				for request in requests {
					shared.offer(&request, code, &registry);
				}
			}
			// An empty chunk means "ended", so only real text is published here.
			// 空的一塊代表「結束」，所以這裡只發布真正的文字。
			if !shown.is_empty() {
				shared.publish(shown);
			}
		}
		let rest = filter.finish();
		if !rest.is_empty() {
			shared.publish(rest);
		}
		shared.ended.store(true, Ordering::Relaxed);
		shared.publish(Vec::new());
	});
}

#[cfg(test)]
mod tests {
	use super::*;

	fn bare() -> Shared {
		// A Shared without a real shell, only for history tests.
		// 不帶真 shell 的 Shared，只測歷史。
		let launch = Launch::plain(&crate::terminal::pick_shell(""));
		let (session, _) = Session::spawn(&launch, 80, 24).expect("spawn shell");
		Shared::new(1, session, (80, 24))
	}

	/// Wait for the next offer, resending `command` now and then because a new shell is slow to start.
	/// 等下一個邀請；新 shell 啟動很慢，所以每隔一會兒重送一次 `command`。
	fn wait_offer(
		shell: &Shared,
		offers: &mut broadcast::Receiver<Offered>,
		command: &str,
		source: Source,
		kind: &str,
	) -> Offered {
		let deadline = std::time::Instant::now() + std::time::Duration::from_secs(40);
		let mut last_send = std::time::Instant::now() - std::time::Duration::from_secs(60);
		let mut answered = false;
		while std::time::Instant::now() < deadline {
			// A new PowerShell asks where the cursor is and waits for the terminal to answer.
			// 新的 PowerShell 會問游標在哪，並等終端機回答。
			if !answered {
				let (screen, _) = shell.attach();
				if screen.windows(4).any(|part| part == b"\x1b[6n") {
					shell.write_input(b"\x1b[1;1R", source).expect("answer");
					answered = true;
				}
			}
			if last_send.elapsed() > std::time::Duration::from_secs(3) {
				shell
					.write_input(command.as_bytes(), source)
					.expect("write");
				last_send = std::time::Instant::now();
			}
			// Resent commands may leave older offers in the queue: only the wanted kind counts.
			// 重送的指令可能在佇列留下舊的邀請：只認想要的那種。
			if let Ok(offered) = offers.try_recv()
				&& offered.json.contains(&format!("\"k\":\"{kind}\""))
			{
				return offered;
			}
			std::thread::sleep(std::time::Duration::from_millis(50));
		}
		let (screen, _) = shell.attach();
		panic!(
			"no offer for {command:?}; screen: {:?}",
			String::from_utf8_lossy(&screen)
		);
	}

	#[test]
	fn uuu_and_ddd_in_a_real_shell_make_offers_and_stay_off_the_screen() {
		let dir = std::env::temp_dir().join(format!("pocket7erm-hub-{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&dir);
		std::fs::create_dir_all(&dir).expect("make dir");
		std::fs::write(dir.join("a.txt"), b"hi").expect("write");
		let hook = crate::transfer::Hook::new(&dir.join("bin")).expect("hook");
		let launch = Launch::plain(&crate::terminal::pick_shell(""))
			.with_history(None)
			.with_transfer(Some(hook));
		let hub = Hub::new();
		let shell = hub.open("t", &launch, 120, 30).expect("open");
		let mut offers = shell.offers();
		let here = std::fs::canonicalize(&dir).expect("canonical");
		let folder = here
			.file_name()
			.expect("name")
			.to_string_lossy()
			.to_string();
		let into = format!("cd '{}'\r", crate::transfer::plain(here.clone()).display());

		shell
			.write_input(into.as_bytes(), Source::Desktop)
			.expect("cd");
		let up = wait_offer(&shell, &mut offers, "uuu\r", Source::Remote, "u");
		assert_eq!(
			up.source,
			Source::Remote,
			"the offer goes to the screen that typed"
		);
		let value: serde_json::Value = serde_json::from_str(&up.json).expect("json");
		assert_eq!(value["k"], "u");
		assert_eq!(value["n"], folder.as_str());
		assert_eq!(value["t"].as_str().map(str::len), Some(32));
		assert!(
			hub.transfers
				.get(value["t"].as_str().expect("token"))
				.is_some()
		);

		let down = wait_offer(&shell, &mut offers, "ddd a.txt\r", Source::Desktop, "d");
		assert_eq!(down.source, Source::Desktop);
		let value: serde_json::Value = serde_json::from_str(&down.json).expect("json");
		assert_eq!(
			(value["k"].as_str(), value["n"].as_str()),
			(Some("d"), Some("a.txt"))
		);
		assert_eq!(value["z"], false);

		let missing = wait_offer(
			&shell,
			&mut offers,
			"ddd nothing-here\r",
			Source::Desktop,
			"e",
		);
		let value: serde_json::Value = serde_json::from_str(&missing.json).expect("json");
		assert_eq!(
			(value["k"].as_str(), value["n"].as_str()),
			(Some("e"), Some("not_found"))
		);

		let (history, _rx) = shell.attach();
		let screen = String::from_utf8_lossy(&history).to_string();
		assert!(
			!screen.contains("7767"),
			"the private sequence must not reach the screen: {screen:?}"
		);
		let _ = std::fs::remove_dir_all(&dir);
	}

	#[test]
	fn resize_is_remembered_and_clamped() {
		let shared = bare();
		assert_eq!(shared.size(), (80, 24));
		shared.resize(132, 40).unwrap();
		assert_eq!(shared.size(), (132, 40));
		shared.resize(9000, 0).unwrap();
		assert_eq!(shared.size(), (500, 1));
	}

	#[test]
	fn history_is_replayed_and_capped() {
		let shared = bare();
		shared.publish(b"hello".to_vec());
		let (history, _rx) = shared.attach();
		assert_eq!(history, b"hello");
		shared.publish(vec![b'x'; SCROLLBACK_LIMIT + 10]);
		let (history, _rx) = shared.attach();
		assert_eq!(history.len(), SCROLLBACK_LIMIT);
	}
}
