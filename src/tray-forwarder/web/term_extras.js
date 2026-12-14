// 原生 js。終端機的手機輔助：功能鍵列（Esc、Ctrl、方向、F1 到 F12 等）與雙指縮放字體。
// 視窗內的終端機與瀏覽器終端機頁面共用這一份。
"use strict";

window.TermExtras = (function () {
	const SIZE_KEY = "term_font_size";
	const MIN_SIZE = 8;
	const MAX_SIZE = 32;

	// 常用鍵與它們送給終端機的序列
	const ROWS = [
		[
			["Esc", "\x1b"],
			["Tab", "\t"],
			["Ctrl", "ctrl"],
			["Home", "\x1b[H"],
			["End", "\x1b[F"],
			["PgUp", "\x1b[5~"],
			["PgDn", "\x1b[6~"],
			["Up", "\x1b[A"],
			["Down", "\x1b[B"],
			["Left", "\x1b[D"],
			["Right", "\x1b[C"],
			["|", "|"],
			["~", "~"],
			["/", "/"],
			["-", "-"],
		],
		[
			["F1", "\x1bOP"],
			["F2", "\x1bOQ"],
			["F3", "\x1bOR"],
			["F4", "\x1bOS"],
			["F5", "\x1b[15~"],
			["F6", "\x1b[17~"],
			["F7", "\x1b[18~"],
			["F8", "\x1b[19~"],
			["F9", "\x1b[20~"],
			["F10", "\x1b[21~"],
			["F11", "\x1b[23~"],
			["F12", "\x1b[24~"],
		],
	];

	function loadSize(fallback) {
		const saved = Number(localStorage.getItem(SIZE_KEY));
		return saved >= MIN_SIZE && saved <= MAX_SIZE ? saved : fallback;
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
		let ctrlOn = false;
		const ctrlButtons = [];

		function setCtrl(on) {
			ctrlOn = on;
			for (const button of ctrlButtons) {
				button.setAttribute("aria-pressed", String(on));
			}
		}

		function typed(data) {
			if (ctrlOn) {
				setCtrl(false);
				options.send(toControl(data));
			} else {
				options.send(data);
			}
		}
		term.onData(typed);

		// 功能鍵列
		options.keysEl.replaceChildren();
		for (const row of ROWS) {
			const line = document.createElement("div");
			line.className = "keys-row";
			for (const [label, value] of row) {
				const button = document.createElement("button");
				button.type = "button";
				button.textContent = label;
				button.dataset.key = label;
				if (value === "ctrl") {
					button.setAttribute("aria-pressed", "false");
					ctrlButtons.push(button);
					button.addEventListener("click", () => {
						setCtrl(!ctrlOn);
						term.focus();
					});
				} else {
					// 按鍵不要搶走終端機的焦點，手機鍵盤才不會一直收起來
					button.addEventListener("pointerdown", (event) => event.preventDefault());
					button.addEventListener("click", () => {
						typed(value);
						term.focus();
					});
				}
				line.append(button);
			}
			options.keysEl.append(line);
		}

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
		element.style.touchAction = "pan-y";
		element.addEventListener("pointerdown", (event) => {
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
			pointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
			if (pointers.size === 2 && startDistance > 0) {
				setSize((startSize * distance()) / startDistance);
			}
		});
		const release = (event) => pointers.delete(event.pointerId);
		element.addEventListener("pointerup", release);
		element.addEventListener("pointercancel", release);
		element.addEventListener(
			"wheel",
			(event) => {
				if (event.ctrlKey) {
					event.preventDefault();
					setSize(term.options.fontSize + (event.deltaY < 0 ? 1 : -1));
				}
			},
			{ passive: false }
		);
	}

	return { attach: attach, loadSize: loadSize };
})();
