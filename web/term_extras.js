// 原生 js。終端機的手機輔助：按鍵列（Esc、可黏住的 Ctrl、Alt、Fn、四個方向鍵）與雙指縮放字體。
// Fn 是黏住的修飾鍵：Fn 加數字鍵是 F1 到 F12，Fn 加方向鍵是 Home、End、PgUp、PgDn。
// Ctrl、Alt 可以和方向鍵組合，例如 Ctrl+Alt+上 送出 ESC [ 1 ; 7 A。
// 視窗內的終端機與瀏覽器終端機頁面共用這一份。
"use strict";

window.TermExtras = (function () {
	// Shared look of the terminal, so the window and the phone page match.
	// 終端機共用外觀，視窗與手機頁面才會一致。
	const FONT_FAMILY = '"Annotation Mono", "jf-openhuninn", ui-monospace, Consolas, monospace';
	const THEME = {
		background: "#1d1824",
		foreground: "#f4e9ee",
		cursor: "#ffb3c6",
		selectionBackground: "#5a4a6a",
		black: "#2f2738",
		red: "#ff9aa2",
		green: "#b5ead7",
		yellow: "#ffe5b4",
		blue: "#a0c4ff",
		magenta: "#e0b0ff",
		cyan: "#9bf6ff",
		white: "#f4e9ee",
		brightBlack: "#786c82",
		brightRed: "#ffb3ba",
		brightGreen: "#c9f5e3",
		brightYellow: "#fff1cf",
		brightBlue: "#bdd5ff",
		brightMagenta: "#ecc9ff",
		brightCyan: "#c1fbff",
		brightWhite: "#ffffff",
	};
	const SIZE_KEY = "term_font_size";
	const MIN_SIZE = 8;
	const MAX_SIZE = 32;

	// 按鍵列。type: "mod" 是 Ctrl、Alt 這類按一下黏住、下一個鍵才生效的修飾鍵；
	// "csi" 是方向、Home 這類會帶修飾鍵的鍵（xterm 格式 ESC [ 1 ; 修飾 終止字元）；
	// 其餘直接送 seq。
	const KEYS = [
		{ label: "Esc", seq: "\x1b" },
		{ label: "Ctrl", type: "mod", mod: "ctrl" },
		{ label: "Alt", type: "mod", mod: "alt" },
		{ label: "Fn", type: "mod", mod: "fn" },
		// Quote and path separator: phone keyboards hide them on a second page. The separator key shows
		// "\" on a Windows PC and "/" elsewhere (options.pathSeparator), so paths come out right.
		// 引號與路徑分隔：手機鍵盤把它們藏在第二頁。分隔鍵在 Windows 電腦上是「\」，其他系統是「/」
		// （options.pathSeparator），路徑才不會打錯。
		{ label: '"', seq: '"' },
		{ label: "\\", seq: "\\", separator: true },
		{
			label: "Left",
			type: "csi",
			number: "1",
			final: "D",
			icon: "\u2190",
			fn: { number: "1", final: "H" },
		},
		{
			label: "Right",
			type: "csi",
			number: "1",
			final: "C",
			icon: "\u2192",
			fn: { number: "1", final: "F" },
		},
		{
			label: "Up",
			type: "csi",
			number: "1",
			final: "A",
			icon: "\u2191",
			fn: { number: "5", final: "~" },
		},
		{
			label: "Down",
			type: "csi",
			number: "1",
			final: "B",
			icon: "\u2193",
			fn: { number: "6", final: "~" },
		},
	];

	// Fn 按住時，數字鍵變功能鍵：1 到 9 是 F1 到 F9，0 是 F10，- 是 F11，= 是 F12
	const FN_KEYS = {
		1: "\x1bOP",
		2: "\x1bOQ",
		3: "\x1bOR",
		4: "\x1bOS",
		5: "\x1b[15~",
		6: "\x1b[17~",
		7: "\x1b[18~",
		8: "\x1b[19~",
		9: "\x1b[20~",
		0: "\x1b[21~",
		"-": "\x1b[23~",
		"=": "\x1b[24~",
	};

	/** xterm 的修飾鍵代碼：1 + Alt(2) + Ctrl(4)。Ctrl+Alt 是 7，Ctrl 是 5，Alt 是 3。 */
	function modifierCode(ctrl, alt) {
		let code = 1;
		if (alt) {
			code = code + 2;
		}
		if (ctrl) {
			code = code + 4;
		}
		return code;
	}

	/** 方向鍵等 CSI 鍵的序列。沒有修飾鍵時用最短寫法（ESC [ A），有修飾鍵加 1;代碼。 */
	function csiSequence(key, ctrl, alt) {
		if (!ctrl && !alt) {
			if (key.number === "1") {
				return "\x1b[" + key.final;
			}
			return "\x1b[" + key.number + key.final;
		}
		return "\x1b[" + key.number + ";" + modifierCode(ctrl, alt) + key.final;
	}

	function loadSize(fallback) {
		const saved = Number(localStorage.getItem(SIZE_KEY));
		if (saved >= MIN_SIZE && saved <= MAX_SIZE) {
			return saved;
		}
		return fallback;
	}

	/** Ctrl 加一個字元：a 到 z 變成 0x01 到 0x1a，其他常見符號照 ASCII 規則。 */
	function toControl(data) {
		if (data.length !== 1) {
			return data;
		}
		const code = data.toUpperCase().charCodeAt(0);
		if (code >= 64 && code <= 95) {
			return String.fromCharCode(code - 64);
		}
		return data;
	}

	/**
	 * 接上功能鍵列與縮放。
	 * options: term, fit（FitAddon）, send（把字串送給後端）, keysEl（放按鍵的容器）, element（終端機容器）
	 */
	function attach(options) {
		const term = options.term;
		const fit = options.fit;
		// Fonts load after the terminal is created: nudge the size so it measures the real glyphs again.
		// 字體比終端機晚載入：輕推一下字體大小，讓它用真的字形重新量測。
		document.fonts.ready.then(() => {
			const size = term.options.fontSize;
			term.options.fontSize = size + 1;
			term.options.fontSize = size;
			fit.fit();
		});
		const state = { ctrl: false, alt: false, fn: false };
		const modButtons = [];

		function refreshMods() {
			for (const button of modButtons) {
				button.setAttribute("aria-pressed", String(state[button.dataset.mod]));
			}
		}

		function clearMods() {
			state.ctrl = false;
			state.alt = false;
			state.fn = false;
			refreshMods();
		}

		/** 打字（含手機鍵盤）：黏住的 Ctrl、Alt 套在這個字上。Alt 是前面加 ESC。 */
		function typed(data) {
			// The page may veto automatic terminal replies (see remote.js). 頁面可以擋掉終端機的自動回覆（見 remote.js）。
			if (options.ignoreInput && options.ignoreInput(data)) {
				return;
			}
			if (state.fn && FN_KEYS[data]) {
				clearMods();
				options.send(FN_KEYS[data]);
				return;
			}
			let out = data;
			if (state.ctrl) {
				out = toControl(out);
			}
			if (state.alt) {
				out = "\x1b" + out;
			}
			clearMods();
			options.send(out);
		}
		term.onData(typed);

		// 按鍵列
		options.keysEl.replaceChildren();
		const line = document.createElement("div");
		line.className = "keys-row";
		for (const key of KEYS) {
			const button = document.createElement("button");
			button.type = "button";
			let character = key.seq;
			let shown = key.icon || key.label;
			if (key.separator && options.pathSeparator) {
				character = options.pathSeparator;
				shown = character;
			}
			button.textContent = shown;
			button.setAttribute("aria-label", key.label);
			// 按鍵不要搶走終端機的焦點，手機鍵盤才不會一直收起來
			button.addEventListener("pointerdown", (event) => event.preventDefault());
			if (key.type === "mod") {
				button.dataset.mod = key.mod;
				button.setAttribute("aria-pressed", "false");
				modButtons.push(button);
				button.addEventListener("click", () => {
					state[key.mod] = !state[key.mod];
					refreshMods();
					term.focus();
				});
			} else if (key.type === "csi") {
				button.addEventListener("click", () => {
					// Fn 加方向鍵：左 Home、右 End、上 PgUp、下 PgDn
					let target = key;
					if (state.fn) {
						target = key.fn;
					}
					options.send(csiSequence(target, state.ctrl, state.alt));
					clearMods();
					term.focus();
				});
			} else {
				button.addEventListener("click", () => {
					typed(character);
					term.focus();
				});
			}
			line.append(button);
		}
		options.keysEl.append(line);

		// 字體大小：雙指縮放，桌面用 Ctrl 加滾輪
		function setSize(size) {
			const clamped = Math.max(MIN_SIZE, Math.min(MAX_SIZE, Math.round(size)));
			if (clamped === term.options.fontSize) {
				return;
			}
			term.options.fontSize = clamped;
			localStorage.setItem(SIZE_KEY, String(clamped));
			fit.fit();
		}

		const pointers = new Map();
		let startDistance = 0;
		let startSize = 0;
		function distance() {
			const points = Array.from(pointers.values());
			return Math.hypot(points[0].x - points[1].x, points[0].y - points[1].y);
		}
		const element = options.element;
		// none: the browser must not pan or zoom the page, we scroll the history and change the font size ourselves.
		// none：不讓瀏覽器平移或縮放頁面，歷史捲動與字體大小都由我們處理。
		element.style.touchAction = "none";
		let dragRest = 0;
		element.addEventListener("pointerdown", (event) => {
			// A finger whose release was missed would block every later drag: with a new first touch, forget old ones.
			// 漏掉放開事件的手指會擋住之後所有拖曳：新的第一指按下時，忘掉舊的。
			if (event.isPrimary) {
				pointers.clear();
			}
			pointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
			if (pointers.size === 2) {
				startDistance = distance();
				startSize = term.options.fontSize;
			}
		});
		element.addEventListener("pointermove", (event) => {
			if (!pointers.has(event.pointerId)) {
				return;
			}
			const previous = pointers.get(event.pointerId);
			pointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
			if (pointers.size === 2 && startDistance > 0) {
				setSize((startSize * distance()) / startDistance);
			} else if (pointers.size === 1 && event.pointerType === "touch") {
				// One finger drag scrolls the history: finger down = older lines.
				// 單指拖曳捲動歷史：手指往下拉，看到比較舊的內容。
				// A sideways drag pans the grid when the page has a scroller (phone page).
				// 頁面有捲動容器（手機頁）時，左右拖曳是平移格子。
				if (options.scroller) {
					options.scroller.scrollLeft -= event.clientX - previous.x;
				}
				// The real row height: after zooming out the grid is shorter than the screen.
				// 真正的列高：縮小字體後，格子比螢幕矮。
				const lineHeight = Math.max(
					term.element.getBoundingClientRect().height / term.rows,
					1,
				);
				if (
					options.scroller &&
					Math.abs(event.clientX - previous.x) > Math.abs(event.clientY - previous.y)
				) {
					return;
				}
				let moveY = event.clientY - previous.y;
				if (options.scroller) {
					// The grid can be taller than the screen (keyboard open): pan it first, and only
					// the part left over at the edge scrolls the history.
					// 格子可能比螢幕高（鍵盤開著）：先平移格子，到邊界剩下的才捲歷史。
					const before = options.scroller.scrollTop;
					options.scroller.scrollTop = before - moveY;
					moveY -= before - options.scroller.scrollTop;
				}
				dragRest += moveY;
				const lines = Math.trunc(dragRest / lineHeight);
				if (lines !== 0) {
					term.scrollLines(-lines);
					dragRest -= lines * lineHeight;
				}
			}
		});
		const release = (event) => {
			pointers.delete(event.pointerId);
			dragRest = 0;
			startDistance = 0;
		};
		element.addEventListener("pointerup", release);
		element.addEventListener("pointercancel", release);
		element.addEventListener(
			"wheel",
			(event) => {
				if (event.ctrlKey) {
					event.preventDefault();
					let step = -1;
					if (event.deltaY < 0) {
						step = 1;
					}
					setSize(term.options.fontSize + step);
				}
			},
			{ passive: false },
		);
	}

	return {
		attach: attach,
		loadSize: loadSize,
		csiSequence: csiSequence,
		fontFamily: FONT_FAMILY,
		theme: THEME,
	};
})();
