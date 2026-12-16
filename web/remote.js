// 原生 js + xterm.js 6，沒有建置步驟。
// Remote terminal client: binary frames in = shell output, text frames out = keys and size.
// 遠端終端機客戶端：收到的二進位 = shell 輸出，送出的文字 = 按鍵與大小。
"use strict";

// Two languages only. 只有兩種語系。
let TEXT = {
	loading: "Connecting, syncing the screen…",
	live: "connected",
	ended: "shell ended",
	lost: "disconnected, reload to reconnect",
};
if (navigator.language.toLowerCase().startsWith("zh")) {
	TEXT = {
		loading: "連線中，同步畫面…",
		live: "已連線",
		ended: "shell 已結束",
		lost: "連線中斷，重新整理可重連",
	};
}

const bar = document.getElementById("bar");
const term = new Terminal({
	cursorBlink: true,
	fontSize: TermExtras.loadSize(14),
	scrollback: 5000,
	fontFamily: TermExtras.fontFamily,
	theme: TermExtras.theme,
});
term.open(document.getElementById("grid"));
const scroller = document.getElementById("term");

// wss only: the page itself was served over https by Tailscale.
// 只用 wss：頁面本身就是 Tailscale 提供的 https。
// early.js (in the head) already opened the socket. early.js（在 head 裡）已經開好連線。
const socket = window.pocketSocket;
socket.binaryType = "arraybuffer";
const handlers = {};
function on(type, handler) {
	handlers[type] = handler;
	socket.addEventListener(type, handler);
}

// Loading cover: keys are ignored until the shell finished repainting (no output for a moment),
// or after 6 seconds at most, so it can never get stuck.
// 載入遮罩：shell 重畫完（一小段時間沒有新輸出）之前忽略按鍵，最久 6 秒，不會卡死。
// The font list is big, so it is added without blocking the first paint. Text shows in the phone font until its slice arrives.
// 字型清單很大，所以用不擋住首次繪製的方式加入。字的對應分片到之前，先用手機字型顯示。
const fontLink = document.createElement("link");
fontLink.rel = "stylesheet";
fontLink.href = "/fonts/fonts.css";
document.head.append(fontLink);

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

// The PC window decides the shell size ("s<cols>,<rows>"). The phone draws that same grid and
// scrolls sideways, and never sends its own size, so a narrow phone cannot squeeze the PC terminal.
// 電腦視窗決定 shell 大小（"s<欄>,<列>"）。手機畫出同樣的格子、用左右滑動看，不送自己的大小，窄螢幕就不會擠壓電腦的終端機。
function applySize(text) {
	const [cols, rows] = text.split(",").map(Number);
	if (cols > 0 && rows > 0 && (cols !== term.cols || rows !== term.rows)) {
		term.resize(cols, rows);
	}
}
// The white line under the last command line. Hidden while the history is scrolled, because the
// last command is not on screen then.
// 最後一行指令下面的白線。捲到歷史時會隱藏，因為那時最後一行指令不在畫面上。
const endLine = document.createElement("div");
endLine.id = "endline";
document.getElementById("grid").append(endLine);
// How many cells a row's text covers, counted from the left up to its last character. A wide
// character (Chinese) covers two cells.
// 一列的字佔幾格：從左數到最後一個字。寬字元（中文）佔兩格。
function textCells(line) {
	if (!line) {
		return 0;
	}
	for (let column = term.cols - 1; column >= 0; column--) {
		const cell = line.getCell(column);
		if (cell && cell.getChars() !== "") {
			return column + Math.max(cell.getWidth(), 1);
		}
	}
	return 0;
}
// Looks at the screen rows: the last row that has text, and the widest text in cells. Blank rows below
// the last command do not count, so the line sits right under that command. With an empty screen
// the cursor row is used.
// 看畫面上的列：最後一個有字的列，以及最寬那行字有幾格。最後一行指令下面的空白列不算，
// 所以線會貼在那行指令正下方。畫面全空時用游標所在列。
function measureText() {
	const buffer = term.buffer.active;
	let lastRow = -1;
	let widest = 0;
	for (let row = 0; row < term.rows; row++) {
		const cells = textCells(buffer.getLine(buffer.viewportY + row));
		if (cells > 0) {
			lastRow = row;
			widest = Math.max(widest, cells);
		}
	}
	if (lastRow < 0) {
		lastRow = buffer.cursorY;
	}
	// The cursor cell counts too, so a prompt with nothing typed yet is still fully reachable.
	// 游標那一格也算，這樣剛出現提示符、還沒打字時，游標也看得到。
	return { lastRow: lastRow, cells: Math.max(widest, buffer.cursorX + 1) };
}
// The white line sits under the last command. The grid is cut to the widest text (but never narrower
// than the screen), so swiping sideways stops at the end of the longest text, not at the full shell width.
// 白線貼在最後一行指令下面。格子裁到最寬的字（但不會比螢幕窄），所以左右滑只會滑到最長的字為止，
// 不是整個 shell 的寬度。
function placeEndLine() {
	const screen = document.querySelector("#grid .xterm-screen");
	if (!screen) {
		return;
	}
	const buffer = term.buffer.active;
	const cellWidth = screen.offsetWidth / term.cols;
	const cellHeight = screen.offsetHeight / term.rows;
	const text = measureText();
	const grid = document.getElementById("grid");
	// As wide as the screen, or as the widest text when that is wider. So the line always spans the
	// screen, and swiping right stops at the end of the widest text.
	// 跟螢幕一樣寬；最寬的字比螢幕寬時就用字寬。所以線永遠橫跨螢幕，右滑只會滑到最寬的字為止。
	const room = scroller.clientWidth - 12;
	const width = Math.max(Math.ceil(text.cells * cellWidth), room);
	grid.style.width = `${width}px`;
	endLine.hidden = buffer.viewportY !== buffer.baseY;
	// Measured against the grid itself, because the screen sits inside the .xterm box.
	// 對照 grid 本身量，因為 screen 在 .xterm 盒子裡面。
	const gridRect = grid.getBoundingClientRect();
	const screenRect = screen.getBoundingClientRect();
	endLine.style.top = `${screenRect.top - gridRect.top + (text.lastRow + 1) * cellHeight}px`;
	endLine.style.left = `${screenRect.left - gridRect.left}px`;
	endLine.style.width = `${width}px`;
}
term.onScroll(placeEndLine);
// Space kept under the last row: the white line and the connection text sit there. It matches the
// bottom padding of #term in remote.html.
// 最後一列下面留的空間：白線和連線文字在這裡。跟 remote.html 裡 #term 的底部內邊距一致。
const BOTTOM_ROOM = 30;
// Keep the cursor in view: scroll the grid so the cursor cell is visible, only when it is outside.
// 讓游標保持在畫面內：只有游標跑到可視範圍外才捲動。
function followCursor() {
	const screen = document.querySelector("#grid .xterm-screen");
	if (!screen) {
		return;
	}
	placeEndLine();
	const cellWidth = screen.offsetWidth / term.cols;
	const cellHeight = screen.offsetHeight / term.rows;
	const buffer = term.buffer.active;
	const left = buffer.cursorX * cellWidth;
	const top = buffer.cursorY * cellHeight;
	if (
		left < scroller.scrollLeft ||
		left + cellWidth > scroller.scrollLeft + scroller.clientWidth - 12
	) {
		scroller.scrollLeft = Math.max(0, left + cellWidth - scroller.clientWidth + 12);
	}
	if (
		top < scroller.scrollTop ||
		top + cellHeight > scroller.scrollTop + scroller.clientHeight - BOTTOM_ROOM
	) {
		scroller.scrollTop = Math.max(0, top + cellHeight - scroller.clientHeight + BOTTOM_ROOM);
	}
}
// The on-screen keyboard shrinks the visual viewport only (overlays-content). Fit the page to it,
// so the scroll range follows the visible height and the cursor stays in view.
// 螢幕鍵盤只會縮小可視區域（overlays-content）。讓頁面貼合它，捲動範圍才會跟著可視高度走，游標也保持在畫面內。
function fitViewport() {
	const viewport = window.visualViewport;
	if (!viewport) {
		return;
	}
	// With overlays-content Chrome does not shrink the page for the keyboard, it draws over it.
	// The VirtualKeyboard API says how tall that keyboard is, so the key row can stay above it.
	// overlays-content 時 Chrome 不會為了鍵盤縮小頁面，而是直接蓋在上面。
	// VirtualKeyboard 介面會告訴我們鍵盤多高，功能鍵列才能留在它上面。
	let covered = 0;
	if (navigator.virtualKeyboard) {
		covered = navigator.virtualKeyboard.boundingRect.height;
	}
	document.body.style.height = `${viewport.height - covered}px`;
	document.body.style.transform = `translateY(${viewport.offsetTop}px)`;
	followCursor();
}
if (navigator.virtualKeyboard) {
	navigator.virtualKeyboard.overlaysContent = true;
	navigator.virtualKeyboard.addEventListener("geometrychange", fitViewport);
}
if (window.visualViewport) {
	window.visualViewport.addEventListener("resize", fitViewport);
	window.visualViewport.addEventListener("scroll", fitViewport);
}
window.addEventListener("resize", fitViewport);
fitViewport();
// A fake fit for the shared helpers: only re-measures, never changes the grid.
// 給共用工具用的假 fit：只重新量測，不改格子數。
const noFit = { fit: () => followCursor() };

// The server fills in this PC's folder separator. Anything else (not filled in, missing) falls back to "/":
// a wrong one does no harm, the shell on the PC reads both.
// 伺服器會填入這台電腦的資料夾分隔字元。其他情況（沒被填入、讀不到）一律用「/」：
// 打錯也沒關係，電腦上的 shell 兩種都看得懂。
function pathSeparator() {
	const meta = document.querySelector('meta[name="path-separator"]');
	if (meta && meta.content === "\\") {
		return "\\";
	}
	return "/";
}

// While old output is replayed, the terminal answers old questions in it (cursor position, focus).
// Those answers are stale: typed into the shell they show up as garbage and eat real keys.
// 重播舊輸出時，終端機會回答裡面舊的詢問（游標位置、焦點）。這些回答已過期，送進 shell 會變亂碼並吃掉真正的按鍵。
// Built from a variable: a regex literal with a raw escape character trips no-control-regex.
// 用變數組出來：正規表示式字面值直接帶控制字元會被 no-control-regex 擋。
const ESC = String.fromCharCode(27);
const AUTO_REPLY = new RegExp("^" + ESC + "\\[(?:\\d+;\\d+R|[IO]|[?>]?[\\d;]*c)$");
let replaying = false;
let firstFrame = true;

// Round trip time, measured by the page itself over the same socket.
// 來回延遲，由頁面自己在同一條連線上量。
let latency = "";
function showBar() {
	bar.textContent = TEXT.live;
	if (latency) {
		bar.textContent = `${TEXT.live} · ${latency}`;
	}
}
function ping() {
	if (socket.readyState === WebSocket.OPEN) {
		socket.send(`p${performance.now()}`);
	}
}
setInterval(ping, 5000);

on("open", () => {
	showBar();
	ping();
	waitQuiet();
});
on("message", (event) => {
	if (typeof event.data === "string") {
		if (event.data.startsWith("p")) {
			// Answer to our ping. 這是對我們 ping 的回應
			latency = `${Math.round(performance.now() - Number(event.data.slice(1)))} ms`;
			showBar();
			return;
		}
		if (event.data.startsWith("s")) {
			applySize(event.data.slice(1));
			return;
		}
		if (event.data.startsWith("t")) {
			// Offer from `uuu` or `ddd`. 來自 `uuu` 或 `ddd` 的邀請
			PocketTransfer.offer(event.data.slice(1));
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
			followCursor();
		});
		return;
	}
	term.write(bytes, followCursor);
});
// `uuu` types the chosen file names into the shell. `uuu` 會把選好的檔名打進 shell。
PocketTransfer.setTyper((text) => {
	if (socket.readyState === WebSocket.OPEN) {
		socket.send(`i${text}`);
	}
});
on("close", () => {
	bar.textContent = TEXT.lost;
	finishLoading();
});
// The socket may have opened, or even sent data, while the scripts were still loading: catch up.
// 腳本還在載入時，連線可能已經開了、甚至已經收到資料：在這裡補上。
if (socket.readyState === WebSocket.OPEN) {
	handlers.open();
}
if (socket.readyState === WebSocket.CLOSED) {
	handlers.close();
}
const queued = window.pocketBacklog || [];
window.pocketBacklog = null;
for (const event of queued) {
	handlers.message(event);
}
// Shared with the desktop window: key row (Esc, Ctrl, Alt, Fn, arrows) and pinch to change font size.
// 與桌面視窗共用：功能鍵列（Esc、Ctrl、Alt、Fn、方向鍵）與雙指縮放字體。
TermExtras.attach({
	term: term,
	fit: noFit,
	scroller: scroller,
	pathSeparator: pathSeparator(),
	send: (keys) => {
		// Terminal answers (startup question of a new shell) must pass even while loading.
		// 終端機的回答（新 shell 啟動時的詢問）載入中也要放行。
		if ((!loading || AUTO_REPLY.test(keys)) && socket.readyState === WebSocket.OPEN) {
			socket.send(`i${keys}`);
		}
	},
	ignoreInput: (data) =>
		(loading && !AUTO_REPLY.test(data)) || (replaying && AUTO_REPLY.test(data)),
	keysEl: document.getElementById("keys"),
	element: document.getElementById("term"),
});
