# Contributing / 參與貢獻

[English](#english) · [繁體中文](#繁體中文)

## English

Thanks for helping. This is a small personal project, so please keep changes focused.

- Open an issue first for anything bigger than a small fix, so we agree on the direction.
- Remote access is for your own phone only. A sharing feature is out of scope.
- The app listens only on `127.0.0.1`. Please do not add any other way to reach it from the network.
- Every user-visible text needs both English and Traditional Chinese.
- Comments are bilingual, English first, then Traditional Chinese.
- Keep logic in `src/core/` and display in `src/ui/`. Core must not depend on Tauri.
- No mock or fake data in production code. Real logic must use real data and real interfaces. Test data lives only in `#[cfg(test)]` blocks next to the code they test (unit tests) or in `tests/` (integration tests), and never ships in the app.
- Before sending a pull request, run `pnpm install` once, then `pnpm check:all` in the project root. It runs every check below, and CI runs the same ones:
  - Rust: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`.
  - `web/` (JS, CSS, HTML), Markdown, YAML, JSON: Prettier (format), ESLint, Stylelint, markdownlint (lint).
  - Duplicate code: jscpd. Dead code: knip (JS), the `dead_code` warnings in clippy (Rust).
  - Run `pnpm format` to fix formatting. Fix the cause of a lint error; do not add `eslint-disable` or `#[allow(...)]`.
  - Rules turned off on purpose, with the reason, are in `eslint.config.js` and `stylelint.config.js`.
- Commit messages look like `feat(2026121500): short description` (`feat`, `fix`, `style`, `docs`, `init`, then the date and hour).
- Security problems: do not open a public issue, see [SECURITY.md](SECURITY.md).

## 繁體中文

謝謝你的幫忙。這是個人的小專案，請讓每次修改保持專注。

- 比小修正大的改動，請先開 issue 討論方向。
- 遠端只給自己的手機用，不做分享給別人的功能。
- 程式只聽 `127.0.0.1`，請不要加任何其他從網路連進來的方式。
- 每段使用者看得到的文字，都要有英文與繁體中文。
- 註解雙語，英文在前、繁體中文在後。
- 邏輯放 `src/core/`，顯示放 `src/ui/`。core 不能依賴 Tauri。
- 正式程式碼不留 mock 或假資料，正式邏輯要接真實資料與真實介面。測試資料只能放在程式旁邊的 `#[cfg(test)]` 區塊（單元測試）或 `tests/`（整合測試），不會進到發布的程式。
- 送出 pull request 前，先執行一次 `pnpm install`，再在專案根目錄執行 `pnpm check:all`。它會跑下面全部的檢查，CI 跑的也是同一組：
  - Rust：`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test`。
  - `web/`（JS、CSS、HTML）、Markdown、YAML、JSON：Prettier（格式）、ESLint、Stylelint、markdownlint（lint）。
  - 重複程式碼用 jscpd，死碼用 knip（JS）與 clippy 的 `dead_code` 警告（Rust）。
  - 格式問題執行 `pnpm format` 修正。lint 錯誤要修到根因，不要加 `eslint-disable` 或 `#[allow(...)]`。
  - 刻意關掉的規則與理由寫在 `eslint.config.js` 與 `stylelint.config.js`。
- commit 訊息像 `feat(2026121500): 簡短說明`（`feat`、`fix`、`style`、`docs`、`init`，後面是日期與小時）。
- 資安問題請不要開公開 issue，見 [SECURITY.md](SECURITY.md)。
