// rust 1.96 + tokio 1.54
// Terminal hub: one persistent shell per user, shared by the desktop window and the remote page.
// 終端機中樞：每個使用者一個常駐 shell，桌面視窗與遠端網頁共用同一個。

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use tokio::sync::{broadcast, mpsc};

use crate::terminal::{Launch, Session};

/// Scrollback kept per shell so a late viewer can see earlier output.
/// 每個 shell 保留的歷史輸出上限，晚加入的畫面才看得到之前的內容。
const SCROLLBACK_LIMIT: usize = 256 * 1024;

/// One running shell plus its output fan-out.
/// 一個執行中的 shell，以及把輸出分給所有觀看者的管道。
pub struct Shared {
	pub id: u32,
	session: Mutex<Session>,
	sender: broadcast::Sender<Vec<u8>>,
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
	/// Subscribe and get the history in one step, so no output is lost or doubled in between.
	/// 訂閱並同時取得歷史，中間不漏也不重複。
	pub fn attach(&self) -> (Vec<u8>, broadcast::Receiver<Vec<u8>>) {
		let history = lock(&self.scrollback);
		let receiver = self.sender.subscribe();
		(history.clone(), receiver)
	}

	pub fn is_ended(&self) -> bool {
		self.ended.load(Ordering::Relaxed)
	}

	pub fn write_input(&self, data: &[u8]) -> Result<(), String> {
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
		let (sender, _) = broadcast::channel::<Vec<u8>>(256);
		let shared = Arc::new(Shared {
			id: self.next_id.fetch_add(1, Ordering::Relaxed),
			session: Mutex::new(session),
			sender,
			scrollback: Mutex::new(Vec::new()),
			ended: AtomicBool::new(false),
			size: Mutex::new((cols.clamp(1, 500), rows.clamp(1, 500))),
		});
		shells.insert(user.to_string(), Arc::clone(&shared));
		pump(Arc::clone(&shared), output);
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
fn pump(shared: Arc<Shared>, mut output: mpsc::Receiver<Vec<u8>>) {
	// A plain thread keeps core free of any UI or runtime package.
	// 用一般執行緒，core 不必依賴任何視窗或執行環境套件。
	std::thread::spawn(move || {
		while let Some(bytes) = output.blocking_recv() {
			shared.publish(bytes);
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
		let (sender, _) = broadcast::channel::<Vec<u8>>(8);
		let launch = Launch::plain(&crate::terminal::pick_shell(""));
		let (session, _) = Session::spawn(&launch, 80, 24).expect("spawn shell");
		Shared {
			id: 1,
			session: Mutex::new(session),
			sender,
			scrollback: Mutex::new(Vec::new()),
			ended: AtomicBool::new(false),
			size: Mutex::new((80, 24)),
		}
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
