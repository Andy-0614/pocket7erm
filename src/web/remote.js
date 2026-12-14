// 原生 js + xterm.js 6，沒有建置步驟。
// Remote terminal client: binary frames in = shell output, text frames out = keys and size.
// 遠端終端機客戶端：收到的二進位 = shell 輸出，送出的文字 = 按鍵與大小。
"use strict";

// Two languages only. 只有兩種語系。
const TEXT = navigator.language.toLowerCase().startsWith("zh")
	? { loading: "連線中，同步畫面…", live: "已連線", ended: "shell 已結束", lost: "連線中斷，重新整理可重連" }
	: { loading: "Connecting, syncing the screen…", live: "connected", ended: "shell ended", lost: "disconnected, reload to reconnect" };

const bar = document.getElementById("bar");
const term = new Terminal({
	cursorBlink: true,
	fontSize: TermExtras.loadSize(14),
	scrollback: 5000,
	fontFamily: TermExtras.fontFamily,
	theme: TermExtras.theme,
});
const fit = new FitAddon.FitAddon();
term.loadAddon(fit);
term.open(document.getElementById("term"));

// wss only: the page itself was served over https by Tailscale.
// 只用 wss：頁面本身就是 Tailscale 提供的 https。
const socket = new WebSocket(`wss://${location.host}/ws`);
socket.binaryType = "arraybuffer";

// Loading cover: keys are ignored until the shell finished repainting (no output for a moment),
// or after 6 seconds at most, so it can never get stuck.
// 載入遮罩：shell 重畫完（一小段時間沒有新輸出）之前忽略按鍵，最久 6 秒，不會卡死。
const cover = document.getElementById("loading");
document.getElementById("loading-text").textContent = TEXT.loading;
let loading = true;
let quietTimer = 0;
function finishLoading() {
	loading = false;
	cover.hidden = true;
	clearTimeout(quietTimer);
	term.focus();
}
function waitQuiet() {
	if (loading) {
		clearTimeout(quietTimer);
		quietTimer = setTimeout(finishLoading, 400);
	}
}
setTimeout(finishLoading, 6000);

// Tell the shell the size only when it really changed, and only after it settled.
// Each resize makes the shell repaint its prompt line, which wipes what you were typing.
// 大小真的變了、而且穩定後才通知 shell。每次改大小 shell 都會重畫提示列，會把正在打的字洗掉。
let sentSize = "";
let sizeTimer = 0;
function pushSize() {
	if (socket.readyState !== WebSocket.OPEN) {
		return;
	}
	const size = `r${term.cols},${term.rows}`;
	if (size !== sentSize) {
		sentSize = size;
		socket.send(size);
	}
}
function sendSize() {
	fit.fit();
	clearTimeout(sizeTimer);
	sizeTimer = setTimeout(pushSize, 250);
}

// While old output is replayed, the terminal answers old questions in it (cursor position, focus).
// Those answers are stale: typed into the shell they show up as garbage and eat real keys.
// 重播舊輸出時，終端機會回答裡面舊的詢問（游標位置、焦點）。這些回答已過期，送進 shell 會變亂碼並吃掉真正的按鍵。
const AUTO_REPLY = /^\x1b\[(?:\d+;\d+R|[IO]|[?>]?[\d;]*c)$/;
let replaying = false;
let firstFrame = true;

// Round trip time, measured by the page itself over the same socket.
// 來回延遲，由頁面自己在同一條連線上量。
let latency = "";
function showBar() {
	bar.textContent = latency ? `${TEXT.live} · ${latency}` : TEXT.live;
}
function ping() {
	if (socket.readyState === WebSocket.OPEN) {
		socket.send(`p${performance.now()}`);
	}
}
setInterval(ping, 5000);

socket.addEventListener("open", () => {
	showBar();
	fit.fit();
	pushSize();
	ping();
	waitQuiet();
});
socket.addEventListener("message", (event) => {
	if (typeof event.data === "string") {
		if (event.data.startsWith("p")) {
			// Answer to our ping. 這是對我們 ping 的回應
			latency = `${Math.round(performance.now() - Number(event.data.slice(1)))} ms`;
			showBar();
			return;
		}
		// "x" = the shell ended. "x" 代表 shell 結束
		bar.textContent = TEXT.ended;
		finishLoading();
		return;
	}
	const bytes = new Uint8Array(event.data);
	waitQuiet();
	if (firstFrame) {
		// The first frame is the saved history. A very short one is a brand new shell, which really
		// is waiting for the terminal to answer its startup question, so it is not muted.
		// 第一包是保存的歷史。很短代表是全新的 shell，它真的在等終端機回答啟動時的詢問，所以不擋。
		firstFrame = false;
		replaying = bytes.length > 1500;
		term.write(bytes, () => {
			replaying = false;
		});
		return;
	}
	term.write(bytes);
});
socket.addEventListener("close", () => {
	bar.textContent = TEXT.lost;
	finishLoading();
});
// Shared with the desktop window: key row (Esc, Ctrl, Alt, Fn, arrows) and pinch to change font size.
// 與桌面視窗共用：功能鍵列（Esc、Ctrl、Alt、Fn、方向鍵）與雙指縮放字體。
TermExtras.attach({
	term: term,
	fit: fit,
	send: (keys) => {
		// Terminal answers (startup question of a new shell) must pass even while loading.
		// 終端機的回答（新 shell 啟動時的詢問）載入中也要放行。
		if ((!loading || AUTO_REPLY.test(keys)) && socket.readyState === WebSocket.OPEN) {
			socket.send(`i${keys}`);
		}
	},
	ignoreInput: (data) => (loading && !AUTO_REPLY.test(data)) || (replaying && AUTO_REPLY.test(data)),
	keysEl: document.getElementById("keys"),
	element: document.getElementById("term"),
});
// A new font size changes the grid, so tell the shell.
// 字體大小改變會讓欄列數變動，要通知 shell。
term.onResize(() => {
	clearTimeout(sizeTimer);
	sizeTimer = setTimeout(pushSize, 250);
});
window.addEventListener("resize", sendSize);
