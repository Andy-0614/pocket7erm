// ESLint flat config for the plain-JS front end in web/.
// web/ 純 JS 前端的 ESLint 設定（flat config）。
import js from "@eslint/js";
import globals from "globals";

export default [
	{ ignores: ["node_modules/**", "web/vendor/**", "target/**", "gen/**", ".claude/**"] },
	js.configs.recommended,
	{
		files: ["web/**/*.js"],
		languageOptions: {
			sourceType: "script",
			globals: { ...globals.browser, Terminal: "readonly", FitAddon: "readonly", TermExtras: "readonly", PocketTransfer: "readonly" },
		},
		rules: {
			// Basic syntax only (andy-lint-format-types rule 3). / 只用基本語法（規則 3）。
			"no-ternary": "error",
			"no-nested-ternary": "error",
			"no-console": "error",
			"no-var": "error",
			"prefer-const": "error",
			eqeqeq: "error",
		},
	},
	{
		// Tooling config files run in Node. / 工具設定檔在 Node 執行。
		files: ["eslint.config.js"],
		languageOptions: { sourceType: "module", globals: globals.node },
	},
];
