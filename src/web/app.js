// 原生 js，沒有建置步驟。語系代碼：zh-tw、en。
// 所有動作都透過 Tauri 指令交給後端（core），這裡只負責顯示與輸入。
"use strict";

const { invoke, Channel } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const I18N = {
	"zh-tw": {
		app_title: "pocket7erm",
		language: "語言",
		more: "更多設定",
		lang_auto: "跟隨系統",
		state_on: "已開啟",
		state_off: "已關閉",
		on: "開",
		off: "關",
		target_on: "轉發中 → 127.0.0.1:{port}",
		target_off: "目前沒有在轉發",
		target_idle: "目標端口 {port} 目前沒有程式在監聽，連進來會被直接斷線。請先啟動你要轉發的服務。",
		terminal_user: "終端機身分：{name}",
		guide_title: "第一次使用？看這裡",
		guide_step1: "按下面的大按鈕，變成綠色就是開始轉發。",
		guide_step2: "在「使用者」選一個人，之後的連線都會轉給他的端口。",
		guide_step3: "你的程式改連 127.0.0.1:{port}，流量就會轉到選中使用者的端口。",
		guide_step4: "要新增使用者，在「使用者」下面選這台電腦的帳號、填端口，按新增，不用改檔案。",
		guide_step5: "關掉這個視窗，程式會繼續在右下角系統匣執行。",
		users: "使用者",
		err_not_system_user: "這個帳號不存在於這台電腦",
		add_name: "名字",
		add_port: "端口",
		add_user: "新增",
		remove: "刪除",
		remove_confirm: "確定？",
		web_terminal: "瀏覽器終端機",
		web_hint: "每個使用者的端口就是那個使用者的終端機。用瀏覽器開下面的網址，就是選中使用者的 PowerShell。",
		web_enable: "開啟瀏覽器終端機",
		web_link_hint: "點連結用瀏覽器開啟，或複製。",
		web_copy: "複製連結",
		web_copied: "已複製",
		web_regen: "重新產生連結",
		web_regen_hint: "舊連結會立刻失效。連結外流時按這個。",
		web_regen_done: "已換新，舊連結失效",
		web_secret: "連結含有秘密 token，只給信任的人。",
		remote_enable: "允許手機與其他裝置連線",
		remote_hint: "同一個 Wi-Fi 或 Tailscale 下，用手機相機掃這個 QR Code。",
		remote_address: "位址",
		remote_none: "找不到手機連得到的位址，請先連上 Wi-Fi 或 Tailscale。",
		remote_warn: "區網是純 http，同網路的其他人可能看到 token。只在信任的網路開。",
		kind_tailscale: "Tailscale",
		kind_lan: "區網",
		kind_virtual: "虛擬網卡（手機通常連不到）",
		terminal: "終端機",
		terminal_hint: "在這個視窗裡直接操作這台電腦的 shell。",
		terminal_open: "開啟終端機",
		terminal_close: "關閉",
		terminal_ended: "終端機已結束",
		cancel: "取消",
		settings: "設定",
		autostart: "開機自動啟動",
		open_config: "開啟設定檔",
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
		err_generic: "發生錯誤：{code}",
	},
	en: {
		app_title: "pocket7erm",
		language: "Language",
		more: "More settings",
		lang_auto: "Auto",
		state_on: "On",
		state_off: "Off",
		on: "ON",
		off: "OFF",
		target_on: "Forwarding → 127.0.0.1:{port}",
		target_off: "Not forwarding",
		target_idle: "Nothing is listening on target port {port}, so connections are dropped. Start the service you want to forward first.",
		terminal_user: "Terminal user: {name}",
		guide_title: "First time? Start here",
		guide_step1: "Press the big button. Green means forwarding is on.",
		guide_step2: "Pick a user. New connections go to that user's port.",
		guide_step3: "Point your app at 127.0.0.1:{port}. Traffic goes to the selected user's port.",
		guide_step4: "To add a user, pick an account of this computer and enter a port under Users, then press Add. No file editing.",
		guide_step5: "Closing this window keeps the app running in the system tray.",
		users: "Users",
		err_not_system_user: "This account does not exist on this computer",
		add_name: "Name",
		add_port: "Port",
		add_user: "Add",
		remove: "Remove",
		remove_confirm: "Sure?",
		web_terminal: "Browser terminal",
		web_hint: "Each user's port serves that user's terminal. Open the address below in a browser to get the selected user's shell.",
		web_enable: "Enable browser terminal",
		web_link_hint: "Click the link to open it in your browser, or copy it.",
		web_copy: "Copy link",
		web_copied: "Copied",
		web_regen: "Regenerate link",
		web_regen_hint: "The old link stops working at once. Use it if the link leaked.",
		web_regen_done: "Link renewed, the old one is dead",
		web_secret: "The link contains a secret token. Only share it with people you trust.",
		remote_enable: "Allow phones and other devices",
		remote_hint: "On the same Wi-Fi or Tailscale, scan this code with the phone camera.",
		remote_address: "Address",
		remote_none: "No reachable address found. Connect to Wi-Fi or Tailscale first.",
		remote_warn: "Plain http on the local network: others on the same network may see the token. Only use it on a network you trust.",
		kind_tailscale: "Tailscale",
		kind_lan: "LAN",
		kind_virtual: "Virtual adapter (phone usually cannot reach)",
		terminal: "Terminal",
		terminal_hint: "A shell on this computer, right in this window.",
		terminal_open: "Open terminal",
		terminal_close: "Close",
		terminal_ended: "Terminal ended",
		cancel: "Cancel",
		settings: "Settings",
		autostart: "Start at login",
		open_config: "Open config file",
		err_unknown_user: "Unknown user",
		err_bad_name: "Name must be 1 to 32 characters with no control characters",
		err_duplicate_user: "A user with this name already exists",
		err_bad_port: "Port must be between 1 and 65535",
		err_reserved_port: "That port is used by the app itself, pick another",
		err_last_user: "At least one user must remain",
		err_config_broken: "The config file has a problem. Settings cannot change until it is fixed",
		err_save_failed: "Could not save the config file",
		err_autostart_failed: "Could not change start at login",
		err_bad_language: "Unsupported language",
		err_generic: "Something went wrong: {code}",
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
	return (navigator.language || "").toLowerCase().startsWith("zh") ? "zh-tw" : "en";
}

function t(key, values) {
	let text = (I18N[lang] && I18N[lang][key]) || I18N.en[key] || key;
	for (const name in values || {}) {
		text = text.replace("{" + name + "}", values[name]);
	}
	return text;
}

function applyStaticText() {
	document.documentElement.lang = lang === "zh-tw" ? "zh-TW" : "en";
	for (const element of document.querySelectorAll("[data-i18n]")) {
		if (element.dataset.armed === "true") {
			continue;
		}
		element.textContent = t(element.dataset.i18n);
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
	$(stateId).textContent = t(on ? "on" : "off");
}

function renderUsers(state) {
	const box = $("users");
	box.replaceChildren();
	for (const user of state.users) {
		const row = document.createElement("div");
		row.className = "user-row";

		const pick = document.createElement("button");
		pick.type = "button";
		pick.className = "user";
		pick.setAttribute("aria-pressed", String(user.name === state.current_user));
		const name = document.createElement("span");
		name.textContent = user.name;
		const port = document.createElement("span");
		port.className = "port";
		port.textContent = ":" + user.target_port;
		pick.append(name, port);
		pick.addEventListener("click", () => call("select_user", { name: user.name }, pick));

		const remove = document.createElement("button");
		remove.type = "button";
		remove.className = "remove";
		remove.setAttribute("aria-label", t("remove") + " " + user.name);
		remove.innerHTML =
			'<svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M3 6h18"/><path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6"/><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/></svg>';
		remove.addEventListener("click", () => onRemove(remove, user.name));

		row.append(pick, remove);
		box.append(row);
	}
}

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
	$("lang-select").value = state.language === "zh-tw" || state.language === "en" ? state.language : "auto";

	const errorBox = $("error");
	errorBox.hidden = !state.error;
	errorBox.textContent = state.error || "";

	$("toggle").setAttribute("aria-pressed", String(state.enabled));
	$("toggle-label").textContent = t(state.enabled ? "state_on" : "state_off");
	let port = null;
	for (const user of state.users) {
		if (user.name === state.current_user) {
			port = user.target_port;
		}
	}
	$("target").textContent = state.enabled && port !== null ? t("target_on", { port: port }) : t("target_off");
	const idle = $("target-idle");
	idle.hidden = !(state.enabled && port !== null && !state.target_listening);
	idle.textContent = idle.hidden ? "" : t("target_idle", { port: port });
	$("guide-step3").textContent = t("guide_step3", { port: state.listen_port });

	renderUsers(state);
	fillSystemUsers(state);
	// 終端機跟著選中的使用者走：換人就關掉重開
	if (terminal && terminalUser !== state.current_user) {
		closeTerminal();
		openTerminal();
	}

	setSwitch("autostart", "autostart-state", state.autostart);
	setSwitch("web-switch", "web-switch-state", state.web_terminal);
	$("web-box").hidden = !state.web_url;
	if (state.web_url) {
		$("web-link").textContent = state.web_url;
		$("web-link").href = state.web_url;
	}
	setSwitch("remote-switch", "remote-switch-state", state.allow_remote);
	renderRemote(state);

	$("config-path").textContent = state.config_path;

	// 第一次使用或還沒看過說明時展開
	if (state.first_run || !localStorage.getItem("guide_seen")) {
		$("guide").open = true;
		localStorage.setItem("guide_seen", "1");
	}
}

/** 新增使用者的下拉選單：只列這台電腦真實存在、而且還沒加進清單的帳號。 */
let systemUsers = null;
async function fillSystemUsers(state) {
	if (systemUsers === null) {
		try {
			systemUsers = await invoke("list_system_users");
		} catch (error) {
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

// ---------- 連結與手機 QR ----------

let remoteLinks = [];
let remoteKey = "";

/** 手機位址清單變了才重畫，避免每 3 秒閃一次。 */
function renderRemote(state) {
	$("remote-box").hidden = !state.allow_remote;
	const key = JSON.stringify(state.remote_links.map((link) => link.url)) + lang;
	if (key === remoteKey) {
		return;
	}
	remoteKey = key;
	remoteLinks = state.remote_links;
	const select = $("remote-select");
	select.replaceChildren();
	remoteLinks.forEach((link, index) => {
		const option = document.createElement("option");
		option.value = String(index);
		option.textContent = t("kind_" + link.kind) + "  " + link.adapter;
		select.append(option);
	});
	$("remote-empty").hidden = remoteLinks.length > 0;
	showRemote(0);
}

function showRemote(index) {
	const link = remoteLinks[index];
	$("remote-qr").hidden = !link;
	$("remote-select").hidden = !link;
	$("remote-url").textContent = link ? link.url : "";
	$("remote-copy").hidden = !link;
	if (link) {
		$("remote-qr").src = "data:image/svg+xml;charset=utf-8," + encodeURIComponent(link.svg);
	}
}

async function copyText(text) {
	await navigator.clipboard.writeText(text).catch(() => {});
	showMessage(t("web_copied"));
}

$("remote-select").addEventListener("change", (event) => showRemote(Number(event.target.value)));
$("remote-copy").addEventListener("click", () => {
	const link = remoteLinks[Number($("remote-select").value)];
	if (link) {
		copyText(link.url);
	}
});
$("remote-switch").addEventListener("click", () =>
	call("set_allow_remote", { enabled: !(view && view.allow_remote) }, $("remote-switch"))
);
// 連結不要在 App 視窗裡導向，改交給系統瀏覽器
$("web-link").addEventListener("click", (event) => {
	event.preventDefault();
	invoke("open_web_terminal").catch(() => {});
});

// ---------- 其他按鈕 ----------

$("toggle").addEventListener("click", () =>
	call("set_enabled", { enabled: !(view && view.enabled) }, $("toggle"))
);

$("add-form").addEventListener("submit", async (event) => {
	event.preventDefault();
	const name = $("add-name").value;
	const targetPort = Number($("add-port").value);
	const result = await call("add_user", { name: name, targetPort: targetPort }, event.submitter);
	if (result) {
		$("add-port").value = "";
		$("add-name").focus();
	}
});

$("autostart").addEventListener("click", () =>
	call("set_autostart", { enabled: !(view && view.autostart) }, $("autostart"))
);
$("web-switch").addEventListener("click", () =>
	call("set_web_terminal", { enabled: !(view && view.web_terminal) }, $("web-switch"))
);
$("web-copy").addEventListener("click", () => {
	if (view && view.web_url) {
		copyText(view.web_url);
	}
});
$("web-regen").addEventListener("click", async () => {
	if ($("web-regen").dataset.armed !== "true") {
		$("web-regen").dataset.armed = "true";
		$("web-regen").textContent = t("remove_confirm");
		setTimeout(() => {
			$("web-regen").dataset.armed = "false";
			$("web-regen").textContent = t("web_regen");
		}, 3000);
		return;
	}
	$("web-regen").dataset.armed = "false";
	$("web-regen").textContent = t("web_regen");
	if (await call("regenerate_token", {}, $("web-regen"))) {
		showMessage(t("web_regen_done"));
	}
});
$("open-config").addEventListener("click", () => call("open_config_file", {}, $("open-config")));
$("lang-select").addEventListener("change", (event) => call("set_language", { code: event.target.value }));

// ---------- 終端機 ----------

let terminal = null;
let fitAddon = null;
let terminalId = null;
let terminalUser = null;

function openTerminal() {
	terminalUser = view ? view.current_user : null;
	$("terminal-user").textContent = t("terminal_user", { name: terminalUser || "" });
	$("terminal-wrap").hidden = false;
	$("terminal-open").hidden = true;
	terminal = new Terminal({
		fontFamily: '"JetBrains Mono", ui-monospace, Consolas, monospace',
		fontSize: TermExtras.loadSize(14),
		cursorBlink: true,
		theme: { background: "#16161e", foreground: "#c0caf5", cursor: "#7aa2f7" },
	});
	fitAddon = new FitAddon.FitAddon();
	terminal.loadAddon(fitAddon);
	terminal.open($("terminal"));
	fitAddon.fit();

	// 複製貼上：有選取文字時 Ctrl+C 是複製（沒選取才是中斷），Ctrl+V 與 Ctrl+Shift+C/V 照常
	terminal.attachCustomKeyEventHandler((event) => {
		if (event.type !== "keydown" || !(event.ctrlKey || event.metaKey)) {
			return true;
		}
		const key = event.key.toLowerCase();
		if (key === "c" && (terminal.hasSelection() || event.shiftKey)) {
			copySelection();
			return false;
		}
		if (key === "v") {
			pasteClipboard();
			return false;
		}
		return true;
	});
	// 右鍵：有選取就複製，沒選取就貼上
	$("terminal").addEventListener("contextmenu", (event) => {
		event.preventDefault();
		if (terminal.hasSelection()) {
			copySelection();
		} else {
			pasteClipboard();
		}
	});

	const channel = new Channel();
	channel.onmessage = (data) => {
		const bytes = data instanceof ArrayBuffer ? new Uint8Array(data) : Uint8Array.from(data);
		if (bytes.length === 0) {
			terminal.write("\r\n" + t("terminal_ended") + "\r\n");
			return;
		}
		terminal.write(bytes);
	};
	invoke("terminal_open", { cols: terminal.cols, rows: terminal.rows, onData: channel })
		.then((id) => {
			terminalId = id;
			terminal.focus();
			// 開窗第一步先問「我是誰、在哪」。pwsh 的 pwd 與 bash 的 pwd 都能用
			invoke("terminal_write", { id: id, data: "whoami\r" })
				.then(() => invoke("terminal_write", { id: id, data: "pwd\r" }))
				.catch(() => {});
		})
		.catch((error) => {
			terminal.write("\r\n" + messageFor(error) + "\r\n");
		});
	TermExtras.attach({
		term: terminal,
		fit: fitAddon,
		send: (data) => {
			if (terminalId !== null) {
				invoke("terminal_write", { id: terminalId, data: data }).catch(() => {});
			}
		},
		keysEl: $("keys"),
		element: $("terminal"),
	});
	terminal.onResize(() => {
		if (terminalId !== null) {
			invoke("terminal_resize", { id: terminalId, cols: terminal.cols, rows: terminal.rows }).catch(() => {});
		}
	});
}

function copySelection() {
	const text = terminal.getSelection();
	if (text) {
		navigator.clipboard.writeText(text).catch(() => {});
		terminal.clearSelection();
	}
}

function pasteClipboard() {
	navigator.clipboard
		.readText()
		.then((text) => {
			if (text && terminal) {
				terminal.paste(text);
			}
		})
		.catch(() => {});
}

function closeTerminal() {
	if (terminalId !== null) {
		invoke("terminal_close", { id: terminalId }).catch(() => {});
		terminalId = null;
	}
	if (terminal) {
		terminal.dispose();
		terminal = null;
	}
	$("terminal-wrap").hidden = true;
	$("terminal-open").hidden = false;
}

$("terminal-open").addEventListener("click", openTerminal);
$("terminal-close").addEventListener("click", closeTerminal);
window.addEventListener("resize", () => {
	if (fitAddon && terminal) {
		fitAddon.fit();
	}
});

// ---------- 啟動 ----------

setInterval(async () => {
	try {
		render(await invoke("get_view"));
	} catch (error) {
		/* 下一輪再試 */
	}
}, 3000);

async function start() {
	await listen("view-changed", (event) => render(event.payload));
	render(await invoke("get_view"));
}
start().catch((error) => showMessage(messageFor(error)));
