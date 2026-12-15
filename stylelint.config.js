// Stylelint rules for web/app.css. / web/app.css 的 Stylelint 規則。
export default {
	extends: ["stylelint-config-standard"],
	ignoreFiles: ["web/vendor/**", "node_modules/**", "target/**"],
	rules: {
		// Fixing it means reordering rules, which changes the cascade; the UI cannot be checked
		// by a tool here. Turned off on purpose.
		// 要修就得重排規則順序，會改變層疊結果，而介面無法用工具驗證，所以刻意關掉。
		"no-descending-specificity": null,
		// Kept: WebKitGTK (Tauri on Linux) and older Safari still need the prefix for text selection.
		// 保留：WebKitGTK（Tauri 在 Linux）與舊版 Safari 選取文字仍需要前綴。
		"property-no-vendor-prefix": [true, { ignoreProperties: ["user-select"] }],
	},
};
