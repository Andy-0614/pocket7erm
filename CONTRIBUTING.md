# Contributing / 參與貢獻

[English](#english) · [繁體中文](#繁體中文)

## English

Thanks for helping. This is a small personal project, so please keep changes focused.

- Open an issue first for anything bigger than a small fix, so we agree on the direction.
- Remote access is for your own phone only. A sharing feature is out of scope.
- The app listens only on `127.0.0.1`. Please do not add any other way to reach it from the network.
- Every user-visible text needs both English and Traditional Chinese.
- Comments are bilingual, English first, then Traditional Chinese.
- Keep logic in `src/src/core/` and display in `src/src/ui/`. Core must not depend on Tauri.
- Before sending a pull request, run in the `src` folder: `cargo test` and `cargo clippy --all-targets -- -D warnings`.
- Commit messages look like `feat(2026121500): short description` (`feat`, `fix`, `style`, `docs`, `init`, then the date and hour).
- Security problems: do not open a public issue, see [SECURITY.md](SECURITY.md).

## 繁體中文

謝謝你的幫忙。這是個人的小專案，請讓每次修改保持專注。

- 比小修正大的改動，請先開 issue 討論方向。
- 遠端只給自己的手機用，不做分享給別人的功能。
- 程式只聽 `127.0.0.1`，請不要加任何其他從網路連進來的方式。
- 每段使用者看得到的文字，都要有英文與繁體中文。
- 註解雙語，英文在前、繁體中文在後。
- 邏輯放 `src/src/core/`，顯示放 `src/src/ui/`。core 不能依賴 Tauri。
- 送出 pull request 前，在 `src` 資料夾執行 `cargo test` 與 `cargo clippy --all-targets -- -D warnings`。
- commit 訊息像 `feat(2026121500): 簡短說明`（`feat`、`fix`、`style`、`docs`、`init`，後面是日期與小時）。
- 資安問題請不要開公開 issue，見 [SECURITY.md](SECURITY.md)。
