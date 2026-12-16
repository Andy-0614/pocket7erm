// 原生 js，沒有建置步驟。語系代碼：zh-tw、en。
// 所有動作都透過 Tauri 指令交給後端（core），這裡只負責顯示與輸入。
"use strict";

const { invoke, Channel } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const I18N = {
	"zh-tw": {
		app_title: "pocket7erm",
		language: "語言",
		lang_auto: "跟隨系統",
		on: "開",
		off: "關",
		err_not_system_user: "這個帳號不存在於這台電腦",
		add_port: "端口",
		add_user: "新增",
		remove: "刪除",
		remove_confirm: "確定？",
		terminal_hint: "點上面的使用者分頁，開啟他的終端機。",
		terminal_ended: "終端機已結束",
		cancel: "取消",
		settings: "設定",
		add_name: "使用者",
		config_title: "設定檔",
		autostart: "開機自動啟動",
		open_config: "開啟設定檔",
		remote: "遠端",
		win_minimize: "最小化",
		win_maximize: "最大化或還原",
		win_close: "關閉（縮到系統匣）",
		forward: "轉發",
		port_title: "轉發端口",
		port_desc: "改完立刻生效，不用重啟",
		port_label: "轉發端口",
		port_apply: "套用",
		port_auto: "自動挑空閒埠",
		err_port_in_use: "這個端口已被其他程式占用，請換一個",
		history_title: "指令紀錄",
		history_desc: "下過的指令保留多久，過期自動忘掉",
		history_0: "不保留",
		history_1: "1 天",
		history_3: "3 天（預設）",
		history_7: "7 天",
		history_30: "30 天",
		err_bad_history_days: "天數不正確",
		forward_desc: "把本機端口的連線轉給選中的使用者",
		autostart_desc: "登入 Windows 時自動開啟",
		remote_desc: "用手機經 Tailscale 連回這台電腦的 shell",
		copy_link: "複製連結",
		install_tailscale: "安裝 Tailscale",
		installing: "安裝中…",
		open_download: "開啟下載頁",
		installed_hint:
			"安裝完成。用 Google 登入 Tailscale，登入完關掉它的視窗（不要結束系統匣圖示），手機也裝 Tailscale 並登入同帳號，再按遠端開關",
		err_winget_missing: "這台電腦沒有 winget，請改用下載頁",
		err_install_failed: "安裝失敗，請改用下載頁",
		err_tailscale_missing: "找不到 Tailscale，請先安裝並登入：tailscale.com/download",
		err_tailscale_not_running: "Tailscale 沒有在執行，請先登入",
		err_tailscale_needs_login: "Tailscale 還沒登入，請先用 Google 登入",
		err_tailscale_serve_disabled: "已開啟網頁，請在那裡按啟用（只需一次），再按遠端開關",
		err_tailscale_timeout: "Tailscale 沒有回應，請確認它已登入後再試",
		err_tailscale_starting:
			"Tailscale 還在啟動，卡住的話請在系統匣右鍵 Tailscale 重新連線，再按遠端開關",
		err_tailscale_serve_failed: "Tailscale 轉送設定失敗",
		turning_on: "開啟中…",
		err_tailscale_no_identity: "讀不到 Tailscale 帳號",
		err_unknown_user: "找不到這個使用者",
		err_bad_name: "名字要 1 到 32 個字，不能有控制字元",
		err_duplicate_user: "已經有這個名字的使用者",
		err_bad_port: "端口要在 1 到 65535 之間",
		err_reserved_port: "這個端口是程式自己在用的，請換一個",
		err_last_user: "至少要留一個使用者",
		err_config_broken: "設定檔有問題，修好之前不能改設定",
		err_save_failed: "存到設定檔失敗",
		err_autostart_failed: "設定開機啟動失敗",
		err_bad_language: "不支援的語言",
		err_windows_other_user:
			"Windows 不能開其他帳號的終端機。請用該帳號登入 Windows 後再執行 pocket7erm",
		err_too_many_shells: "同時開的終端機太多了，請先關掉幾個",
		err_generic: "發生錯誤：{code}",
		err_bad_filename: "這個檔名不能用",
		err_not_found: "在目前資料夾找不到",
		err_exists: "這個名稱已經有了",
		err_not_dir: "目前的資料夾無法使用",
		err_too_big: "檔案太大",
		err_expired: "這個請求已過期，請再輸入一次指令",
		err_io: "電腦沒辦法完成",
		transfer_saved: "已存到目前資料夾：{names}",
		transfer_none: "沒有選任何檔案",
		transfer_shown: "已在檔案總管顯示：{name}",
	},
	en: {
		app_title: "pocket7erm",
		language: "Language",
		lang_auto: "Auto",
		on: "ON",
		off: "OFF",
		err_not_system_user: "This account does not exist on this computer",
		add_port: "Port",
		add_user: "Add",
		remove: "Remove",
		remove_confirm: "Sure?",
		terminal_hint: "Click a user tab above to open that user's terminal.",
		terminal_ended: "Terminal ended",
		cancel: "Cancel",
		settings: "Settings",
		add_name: "User",
		config_title: "Config file",
		autostart: "Start at login",
		open_config: "Open config file",
		remote: "Remote",
		win_minimize: "Minimize",
		win_maximize: "Maximize or restore",
		win_close: "Close (to the tray)",
		forward: "Forwarding",
		port_title: "Forwarding port",
		port_desc: "Applies at once, no restart",
		port_label: "Forwarding port",
		port_apply: "Apply",
		port_auto: "Pick a free port",
		err_port_in_use: "That port is taken by another program, pick another",
		history_title: "Command history",
		history_desc: "How long typed commands are kept, then forgotten",
		history_0: "Off",
		history_1: "1 day",
		history_3: "3 days (default)",
		history_7: "7 days",
		history_30: "30 days",
		err_bad_history_days: "Invalid number of days",
		forward_desc: "Send connections on the local port to the selected user",
		autostart_desc: "Open automatically when you sign in",
		remote_desc: "Reach this PC's shell from your phone through Tailscale",
		copy_link: "Copy link",
		install_tailscale: "Install Tailscale",
		installing: "Installing…",
		open_download: "Open download page",
		installed_hint:
			"Installed. Sign in to Tailscale with Google, close its window but keep the tray icon, install Tailscale on your phone with the same account, then press the Remote switch",
		err_winget_missing: "winget is not available on this PC, use the download page",
		err_install_failed: "Install failed, use the download page",
		err_tailscale_missing:
			"Tailscale not found. Install it and sign in: tailscale.com/download",
		err_tailscale_not_running: "Tailscale is not running. Sign in first",
		err_tailscale_needs_login: "Tailscale is not signed in. Sign in with Google first",
		err_tailscale_serve_disabled:
			"A web page opened. Press Enable there (one time only), then press the Remote switch",
		err_tailscale_timeout: "Tailscale did not respond. Make sure it is signed in and try again",
		err_tailscale_starting:
			"Tailscale is still starting. If it stays stuck, reconnect it from the tray icon, then press the Remote switch",
		err_tailscale_serve_failed: "Could not set up Tailscale serving",
		turning_on: "Turning on…",
		err_tailscale_no_identity: "Could not read the Tailscale account",
		err_unknown_user: "Unknown user",
		err_bad_name: "Name must be 1 to 32 characters with no control characters",
		err_duplicate_user: "A user with this name already exists",
		err_bad_port: "Port must be between 1 and 65535",
		err_reserved_port: "That port is used by the app itself, pick another",
		err_last_user: "At least one user must remain",
		err_config_broken:
			"The config file has a problem. Settings cannot change until it is fixed",
		err_save_failed: "Could not save the config file",
		err_autostart_failed: "Could not change start at login",
		err_bad_language: "Unsupported language",
		err_windows_other_user:
			"Windows cannot open a terminal for another account. Sign in to Windows as that account and run pocket7erm there",
		err_too_many_shells: "Too many terminals are open. Close a few first",
		err_generic: "Something went wrong: {code}",
		err_bad_filename: "That file name is not allowed",
		err_not_found: "Not found in the current folder",
		err_exists: "That name is already taken",
		err_not_dir: "The current folder is not available",
		err_too_big: "The file is too big",
		err_expired: "This request expired. Type the command again",
		err_io: "The computer could not do that",
		transfer_saved: "Saved in the current folder: {names}",
		transfer_none: "No file was chosen",
		transfer_shown: "Shown in the file manager: {name}",
	},
};

let view = null;
let lang = "en";

const $ = (id) => document.getElementById(id);

// ---------- 語系 ----------

function resolveLanguage(setting) {
	if (setting === "zh-tw" || setting === "en") {
		return setting;
	}
	if ((navigator.language || "").toLowerCase().startsWith("zh")) {
		return "zh-tw";
	}
	return "en";
}

function t(key, values) {
	let text = (I18N[lang] && I18N[lang][key]) || I18N.en[key] || key;
	for (const name in values || {}) {
		text = text.replace("{" + name + "}", values[name]);
	}
	return text;
}

function applyStaticText() {
	document.documentElement.lang = "en";
	if (lang === "zh-tw") {
		document.documentElement.lang = "zh-TW";
	}
	for (const element of document.querySelectorAll("[data-i18n]")) {
		if (element.dataset.armed === "true") {
			continue;
		}
		element.textContent = t(element.dataset.i18n);
	}
	for (const element of document.querySelectorAll("[data-i18n-label]")) {
		const label = t(element.dataset.i18nLabel);
		element.setAttribute("aria-label", label);
		element.title = label;
	}
	for (const element of document.querySelectorAll("[data-i18n-placeholder]")) {
		element.placeholder = t(element.dataset.i18nPlaceholder);
	}
	document.title = t("app_title");
}

// ---------- 呼叫後端 ----------

function messageFor(error) {
	const code = String(error);
	const key = "err_" + code;
	if (I18N[lang][key]) {
		return t(key);
	}
	return t("err_generic", { code: code });
}

function showMessage(text) {
	$("message").textContent = text;
}

/** 呼叫後端指令。成功就用回傳的新畫面資料重畫，失敗顯示對應語系的錯誤。 */
async function call(command, args, button) {
	if (button) {
		button.disabled = true;
	}
	showMessage("");
	try {
		const result = await invoke(command, args || {});
		if (result && typeof result === "object" && "users" in result) {
			render(result);
		}
		return result;
	} catch (error) {
		showMessage(messageFor(error));
		return null;
	} finally {
		if (button) {
			button.disabled = false;
		}
	}
}

// ---------- 畫面 ----------

function setSwitch(buttonId, stateId, on) {
	$(buttonId).setAttribute("aria-checked", String(on));
	let stateKey = "off";
	if (on) {
		stateKey = "on";
	}
	$(stateId).textContent = t(stateKey);
}

function renderUsers(state) {
	const box = $("users");
	box.replaceChildren();
	for (const user of state.users) {
		const active = user.name === state.current_user;
		const item = document.createElement("div");
		item.className = "tab-item";
		item.dataset.active = String(active);

		const pick = document.createElement("button");
		pick.type = "button";
		pick.className = "tab";
		pick.setAttribute("role", "tab");
		pick.setAttribute("aria-selected", String(active));
		const name = document.createElement("span");
		name.textContent = user.name;
		const port = document.createElement("span");
		port.className = "port";
		// Green: traffic goes to this user. Orange: nothing is listening on that port.
		// 綠色：流量正轉給這位使用者。橘色：那個端口沒有程式在監聽。
		let portState = "off";
		if (active && state.enabled) {
			portState = "idle";
			if (state.target_listening) {
				portState = "on";
			}
		}
		port.dataset.state = portState;
		port.textContent = ":" + user.target_port;
		pick.append(name, port);
		pick.addEventListener("click", () => onPick(user.name, pick));

		const remove = document.createElement("button");
		remove.type = "button";
		remove.className = "tab-remove";
		remove.setAttribute("aria-label", t("remove") + " " + user.name);
		remove.title = t("remove") + " " + user.name;
		remove.innerHTML =
			'<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>';
		remove.addEventListener("click", () => onRemove(remove, user.name));

		item.append(pick, remove);
		box.append(item);
	}
}

/** Clicking a tab selects that user and shows his shell. It is started the first time, then kept. */
/** 點分頁：選中該使用者並顯示他的 shell。第一次才啟動，之後一直留著。 */
async function onPick(name, button) {
	const result = await call("select_user", { name: name }, button);
	if (!result) {
		return;
	}
	openFor(name);
}

/** First press only arms it (text turns into "Sure?"); press again within 3 seconds to delete. */
/** 第一次按刪除只是「武裝」，文字變成確定？，3 秒內再按一次才真的刪。 */
function onRemove(button, name) {
	if (button.dataset.armed === "true") {
		call("remove_user", { name: name }, button);
		return;
	}
	button.dataset.armed = "true";
	button.textContent = t("remove_confirm");
	setTimeout(() => {
		if (button.isConnected && view) {
			renderUsers(view);
		}
	}, 3000);
}

function render(state) {
	view = state;
	lang = resolveLanguage(state.language);
	applyStaticText();
	let languageChoice = "auto";
	if (state.language === "zh-tw" || state.language === "en") {
		languageChoice = state.language;
	}
	$("lang-select").value = languageChoice;

	const errorBox = $("error");
	errorBox.hidden = !state.error;
	$("error-text").textContent = state.error || "";
	$("error-port-form").hidden = !state.port_busy;
	if (document.activeElement !== $("port-input")) {
		$("port-input").value = String(state.listen_port);
	}

	setSwitch("toggle", "toggle-state", state.enabled);
	renderUsers(state);
	fillSystemUsers(state);
	// 終端機跟著選中的使用者走：換人只是換顯示哪一個 shell
	const names = new Set(state.users.map((user) => user.name));
	for (const session of [...sessions.values()]) {
		if (!names.has(session.name)) {
			closeSession(session);
		}
	}
	if (active && active.name !== state.current_user) {
		openFor(state.current_user);
	}

	setSwitch("autostart", "autostart-state", state.autostart);
	$("history-select").value = String(state.history_days);

	$("config-path").textContent = state.config_path;
	// Re-draw so the on/off label follows the language. 重畫，開關文字才會跟著語系。
	if (lastRemote) {
		renderRemote(lastRemote);
	}
}

/** 新增使用者的下拉選單：只列這台電腦真實存在、而且還沒加進清單的帳號。 */
let systemUsers = null;
async function fillSystemUsers(state) {
	if (systemUsers === null) {
		try {
			systemUsers = await invoke("list_system_users");
		} catch {
			systemUsers = [];
		}
	}
	const select = $("add-name");
	const previous = select.value;
	const taken = new Set(state.users.map((user) => user.name));
	select.replaceChildren();
	for (const name of systemUsers) {
		if (!taken.has(name)) {
			const option = document.createElement("option");
			option.value = name;
			option.textContent = name;
			select.append(option);
		}
	}
	if (previous) {
		select.value = previous;
	}
	const empty = select.options.length === 0;
	select.disabled = empty;
	$("add-port").disabled = empty;
}

// ---------- 其他按鈕 ----------

$("toggle").addEventListener("click", () =>
	call("set_enabled", { enabled: !(view && view.enabled) }, $("toggle")),
);

$("add-form").addEventListener("submit", async (event) => {
	event.preventDefault();
	const name = $("add-name").value;
	const targetPort = Number($("add-port").value);
	const result = await call("add_user", { name: name, targetPort: targetPort }, event.submitter);
	if (result) {
		$("add-port").value = "";
		setAddPop(false);
	}
});

$("autostart").addEventListener("click", () =>
	call("set_autostart", { enabled: !(view && view.autostart) }, $("autostart")),
);
$("open-config").addEventListener("click", () => call("open_config_file", {}, $("open-config")));

// ---------- Remote 遠端 ----------

/** Show the remote switch, link and QR from the backend's answer. 依後端回傳顯示遠端開關、連結與 QR。 */
function renderRemote(remote) {
	setSwitch("remote", "remote-state", remote.running);
	// Missing Tailscale shows the install buttons; running shows link and QR.
	// 沒裝 Tailscale 顯示安裝按鈕；執行中顯示連結與 QR。
	$("remote-install-box").hidden = remote.installed;
	$("remote-live-box").hidden = !remote.running;
	$("remote-panel").hidden = remote.installed && !remote.running;
	$("remote-url").textContent = remote.url;
	// The QR is an SVG made by our own backend, never by remote input.
	// QR 是我們自己的後端產生的 SVG，不來自遠端輸入。
	$("remote-qr").innerHTML = remote.qr_svg;
	remoteUrl = remote.url;
	lastRemote = remote;
}
let remoteUrl = "";
let lastRemote = null;

// Window buttons. The close button only hides the window to the tray (see CloseRequested in lib.rs).
// 視窗按鈕。關閉鈕只是把視窗收進系統匣（見 lib.rs 的 CloseRequested）。
let appWindow = null;
if (window.__TAURI__.window) {
	appWindow = window.__TAURI__.window.getCurrentWindow();
}
if (appWindow) {
	$("win-min").addEventListener("click", () => appWindow.minimize());
	$("win-max").addEventListener("click", () => appWindow.toggleMaximize());
	$("win-close").addEventListener("click", () => appWindow.close());
}

$("remote").addEventListener("click", async () => {
	const on = $("remote").getAttribute("aria-checked") !== "true";
	// Show progress at once, the backend can take several seconds.
	// 立刻顯示進度，後端可能要好幾秒。
	if (on) {
		showMessage(t("turning_on"));
	} else {
		showMessage("");
	}
	$("remote").disabled = true;
	try {
		renderRemote(await invoke("remote_set", { enabled: on }));
		showMessage("");
	} catch (error) {
		showMessage(messageFor(error));
	} finally {
		$("remote").disabled = false;
	}
});
$("remote-install").addEventListener("click", async () => {
	const button = $("remote-install");
	showMessage("");
	button.disabled = true;
	button.textContent = t("installing");
	try {
		renderRemote(await invoke("remote_install"));
		showMessage(t("installed_hint"));
	} catch (error) {
		showMessage(messageFor(error));
	} finally {
		button.disabled = false;
		button.textContent = t("install_tailscale");
	}
});
$("remote-download").addEventListener("click", () =>
	invoke("remote_open_download").catch(() => {}),
);
$("remote-copy").addEventListener("click", () => {
	navigator.clipboard.writeText(remoteUrl).catch(() => {});
});
invoke("remote_status")
	.then(renderRemote)
	.catch(() => {});
// Applies to shells opened from now on; expired commands are dropped when one opens.
// 之後新開的 shell 才套用；過期的指令在開 shell 時清掉。
$("history-select").addEventListener("change", (event) =>
	call("set_history_days", { days: Number(event.target.value) }),
);
// Change the forwarding port from the sidebar or the busy-port banner. 從側邊欄或撞埠橫幅改轉發端口。
async function applyPort(value) {
	const result = await call("set_listen_port", { port: Number(value) });
	if (result && $("error-port")) {
		$("error-port").value = "";
	}
}
$("port-form").addEventListener("submit", (event) => {
	event.preventDefault();
	applyPort($("port-input").value);
});
$("error-port-form").addEventListener("submit", (event) => {
	event.preventDefault();
	applyPort($("error-port").value);
});
// Free port: let the OS hand one out through a throw-away probe on the backend side is overkill,
// so pick a random one in the private range and let the backend reject it if taken.
// 自動挑空閒埠：在動態埠範圍隨機挑一個，被占用就由後端拒絕再按一次。
$("error-port-auto").addEventListener("click", () => {
	applyPort(49152 + Math.floor(Math.random() * 16000));
});
$("lang-select").addEventListener("change", (event) =>
	call("set_language", { code: event.target.value }),
);

// ---------- 終端機 ----------

/**
 * One shell per user, kept alive in the background: switching tabs only hides it, so history and output stay.
 * 每個使用者一個 shell，常駐在背景：換分頁只是藏起來，歷史與輸出都留著。
 */
const sessions = new Map();
let active = null;
let autoOpened = false;

/**
 * Shorten a folder for the bottom bar: drive in brackets, home as ~, slashes as /.
 * C:\\Users -> [C] /Users, C:\\Users\\andy -> [C] ~, C:\\Users\\andy\\x -> [C] ~/x.
 * 縮短底部列的資料夾：磁碟代號放方括號、家目錄寫 ~、斜線一律 /。
 */
function shortDir(raw, user) {
	let rest = raw.replace(/\\/g, "/");
	let prefix = "";
	const drive = /^([A-Za-z]):(\/.*)?$/.exec(rest);
	if (drive) {
		prefix = "[" + drive[1].toUpperCase() + "] ";
		rest = drive[2] || "/";
	}
	const who = user.toLowerCase();
	const lower = rest.toLowerCase();
	for (const root of ["/users/", "/home/"]) {
		if (lower === root + who || lower.startsWith(root + who + "/")) {
			return prefix + "~" + rest.slice(root.length + who.length);
		}
	}
	return prefix + rest;
}

/** The bottom bar: who the shell runs as, and the folder it reports (start folder until it reports). */
/** 底部列：shell 的身分，以及它回報的資料夾（還沒回報前顯示起始資料夾）。 */
function setTermBar(session) {
	if (session !== active) {
		return;
	}
	const bar = $("terminal-user");
	bar.replaceChildren();
	const name = document.createElement("span");
	name.textContent = session.name;
	const where = document.createElement("span");
	where.className = "dir";
	where.textContent = session.dir;
	bar.append(name, where);
}

/** Shells report their folder with OSC 9;9 (PowerShell) or OSC 7 (bash). */
/** shell 用 OSC 9;9（PowerShell）或 OSC 7（bash）回報資料夾。 */
function watchFolder(session) {
	session.term.parser.registerOscHandler(9, (data) => {
		const match = /^9;"?(.*?)"?$/.exec(data);
		if (match) {
			session.dir = shortDir(match[1], session.name);
			setTermBar(session);
		}
		return true;
	});
	session.term.parser.registerOscHandler(7, (data) => {
		const match = /^file:\/\/[^/]*(\/.*)$/.exec(data);
		if (match) {
			let path = decodeURIComponent(match[1]);
			if (/^\/[A-Za-z]:/.test(path)) {
				path = path.slice(1);
			}
			session.dir = shortDir(path, session.name);
			setTermBar(session);
		}
		return true;
	});
}

/** Show one session and hide the others. */
/** 顯示一個 session，藏起其他的。 */
function showSession(session) {
	for (const other of sessions.values()) {
		other.el.hidden = other !== session;
	}
	active = session;
	$("terminal-wrap").hidden = false;
	$("terminal-empty").hidden = true;
	session.fit.fit();
	setTermBar(session);
	session.term.focus();
}

function showEmpty() {
	active = null;
	$("terminal-wrap").hidden = true;
	$("terminal-empty").hidden = false;
}

/** Make sure this user has a live shell and show it. A shell that has ended is replaced. */
/** 確保這個使用者有活著的 shell 並顯示它。已結束的會換新。 */
function openFor(name) {
	let session = sessions.get(name);
	if (session && session.ended) {
		closeSession(session);
		session = undefined;
	}
	if (!session) {
		session = createSession(name);
	}
	showSession(session);
}

function createSession(name) {
	for (const other of sessions.values()) {
		other.el.hidden = true;
	}
	const el = document.createElement("div");
	el.className = "term";
	$("terminal").append(el);
	$("terminal-wrap").hidden = false;
	$("terminal-empty").hidden = true;
	const term = new Terminal({
		fontFamily: TermExtras.fontFamily,
		fontSize: TermExtras.loadSize(14),
		cursorBlink: true,
		theme: TermExtras.theme,
	});
	const fit = new FitAddon.FitAddon();
	term.loadAddon(fit);
	term.open(el);
	fit.fit();
	const session = { name: name, el: el, term: term, fit: fit, id: null, ended: false, dir: "~" };
	sessions.set(name, session);
	watchFolder(session);

	// 複製貼上：有選取文字時 Ctrl+C 是複製（沒選取才是中斷），Ctrl+V 與 Ctrl+Shift+C/V 照常
	term.attachCustomKeyEventHandler((event) => {
		if (event.type !== "keydown" || !(event.ctrlKey || event.metaKey)) {
			return true;
		}
		const key = event.key.toLowerCase();
		if (key === "c" && (term.hasSelection() || event.shiftKey)) {
			copySelection(session);
			return false;
		}
		if (key === "v") {
			pasteClipboard(session);
			return false;
		}
		return true;
	});
	// 右鍵：有選取就複製，沒選取就貼上
	el.addEventListener("contextmenu", (event) => {
		event.preventDefault();
		if (term.hasSelection()) {
			copySelection(session);
		} else {
			pasteClipboard(session);
		}
	});

	const channel = new Channel();
	channel.onmessage = (data) => {
		let bytes;
		if (data instanceof ArrayBuffer) {
			bytes = new Uint8Array(data);
		} else {
			bytes = Uint8Array.from(data);
		}
		if (bytes.length === 0) {
			session.ended = true;
			term.write("\r\n" + t("terminal_ended") + "\r\n");
			return;
		}
		term.write(bytes);
	};
	const offers = new Channel();
	offers.onmessage = (text) => {
		handleOffer(session, text);
	};
	// The shell runs as the selected user, which is this session's user.
	// shell 以選中的使用者身分執行，也就是這個 session 的使用者。
	invoke("terminal_open", {
		user: session.name,
		cols: term.cols,
		rows: term.rows,
		onData: channel,
		onTransfer: offers,
	})
		.then((id) => {
			session.id = id;
			// 開窗第一步先問「我是誰、在哪」。pwsh 的 pwd 與 bash 的 pwd 都能用
			invoke("terminal_write", { id: id, data: "whoami\r" })
				.then(() => invoke("terminal_write", { id: id, data: "pwd\r" }))
				.catch(() => {});
		})
		.catch((error) => {
			term.write("\r\n" + messageFor(error) + "\r\n");
		});
	TermExtras.attach({
		term: term,
		fit: fit,
		send: (data) => {
			if (session.id !== null) {
				invoke("terminal_write", { id: session.id, data: data }).catch(() => {});
			}
		},
		keysEl: document.createElement("div"),
		element: el,
	});
	term.onResize(() => {
		if (session.id !== null) {
			invoke("terminal_resize", { id: session.id, cols: term.cols, rows: term.rows }).catch(
				() => {},
			);
		}
	});
	return session;
}

function copySelection(session) {
	const text = session.term.getSelection();
	if (text) {
		navigator.clipboard.writeText(text).catch(() => {});
		session.term.clearSelection();
	}
}

function pasteClipboard(session) {
	navigator.clipboard
		.readText()
		.then((text) => {
			if (text) {
				session.term.paste(text);
			}
		})
		.catch(() => {});
}

/** One line of feedback in the terminal itself, dimmed, so the window needs no extra bar. */
/** 在終端機裡顯示一行淡色回饋，視窗不需要額外的列。 */
function note(session, text) {
	session.term.write("\r\n\u001b[2m" + text + "\u001b[0m\r\n");
}

/**
 * An offer from `uuu` or `ddd` typed in this window. Here the file manager is the PC's own: `uuu`
 * opens it to pick files that are copied into the shell's folder, `ddd` shows the item in it.
 * 在這個視窗輸入 `uuu` 或 `ddd` 的邀請。這裡的檔案總管就是電腦自己的：`uuu` 開它來選檔案，
 * 複製進 shell 所在的資料夾；`ddd` 在裡面顯示該項目。
 */
async function handleOffer(session, text) {
	let offer;
	try {
		offer = JSON.parse(text);
	} catch {
		return;
	}
	if (offer.k === "e") {
		note(session, messageFor(offer.n));
		return;
	}
	try {
		const result = await invoke("transfer_run", { token: offer.t });
		if (offer.k === "d") {
			note(session, t("transfer_shown", { name: offer.n }));
		} else if (result.saved.length === 0) {
			note(session, t("transfer_none"));
		} else {
			note(session, t("transfer_saved", { names: result.saved.join(", ") }));
		}
	} catch (error) {
		note(session, messageFor(error));
	}
}

/** Close one user's shell for good (user removed, or the shell ended). */
/** 把一個使用者的 shell 關掉（使用者被移除，或 shell 已結束）。 */
function closeSession(session) {
	if (session.id !== null) {
		invoke("terminal_close", { user: session.name }).catch(() => {});
	}
	session.term.dispose();
	session.el.remove();
	sessions.delete(session.name);
	if (active === session) {
		showEmpty();
	}
}

function setSidebar(open) {
	$("sidebar").hidden = !open;
	$("menu-open").setAttribute("aria-expanded", String(open));
	// Hide the main-bar burger while the sidebar is open; the sidebar has its own.
	// 側邊欄開著時隱藏主欄的漢堡鈕，側邊欄自己有一個。
	$("menu-open").hidden = open;
	if (open) {
		$("menu-close").focus();
	} else {
		$("menu-open").focus();
	}
	// The sidebar pushes the terminal, so it must fit its new width.
	// 側邊欄會推動終端機，終端機要依新寬度重算大小。
	window.dispatchEvent(new Event("resize"));
}

/** Only one settings row is open at a time, so nothing needs scrolling. */
/** 設定列一次只展開一個，所以不用捲動。 */
function toggleRow(row) {
	const open = row.getAttribute("aria-expanded") !== "true";
	for (const other of document.querySelectorAll(".side-row[aria-controls]")) {
		other.setAttribute("aria-expanded", "false");
		$(other.getAttribute("aria-controls")).hidden = true;
	}
	if (open) {
		row.setAttribute("aria-expanded", "true");
		$(row.getAttribute("aria-controls")).hidden = false;
	}
}

function setAddPop(open) {
	$("add-form").hidden = !open;
	$("add-open").setAttribute("aria-expanded", String(open));
	if (open) {
		$("add-name").focus();
	}
}

$("menu-open").addEventListener("click", () => setSidebar($("sidebar").hidden));
$("menu-close").addEventListener("click", () => setSidebar(false));
for (const row of document.querySelectorAll(".side-row[aria-controls]")) {
	row.addEventListener("click", () => toggleRow(row));
}
$("add-open").addEventListener("click", () => setAddPop($("add-form").hidden));
document.addEventListener("keydown", (event) => {
	if (event.key !== "Escape") {
		return;
	}
	if (!$("sidebar").hidden) {
		setSidebar(false);
	} else if (!$("add-form").hidden) {
		setAddPop(false);
	}
});

window.addEventListener("resize", () => {
	if (active) {
		active.fit.fit();
	}
});

// ---------- 啟動 ----------

/** Open the current user's terminal once, but only while the window is visible (not hidden in the tray). */
/** 只開一次目前使用者的終端機，而且只在視窗看得到時開（藏在系統匣時不開）。 */
function autoOpenTerminal() {
	if (autoOpened || active || !view || document.visibilityState !== "visible") {
		return;
	}
	autoOpened = true;
	openFor(view.current_user);
}
document.addEventListener("visibilitychange", autoOpenTerminal);

setInterval(async () => {
	try {
		render(await invoke("get_view"));
	} catch {
		/* 下一輪再試 */
	}
}, 3000);

async function start() {
	await listen("view-changed", (event) => render(event.payload));
	render(await invoke("get_view"));
	autoOpenTerminal();
}
start().catch((error) => showMessage(messageFor(error)));
