# pocket7erm design / 設計

## English

**One line:** a quiet dark terminal app. The terminal is the main thing and fills the window; everything else stays out of the way.

- **Layout:** top bar (menu button, logo), user tabs, stage (terminal or empty state), bottom bar (user and folder). The left sidebar pushes the main area instead of covering it. It holds the Forwarding, Remote and Start-at-login switches (each with a one-line description), then Language and Config file rows that expand in place, one at a time. Clicking a tab opens its terminal. Reference: the YouTube Music sidebar (no saved file). Window 900x620, minimum 640x440.
- **Colors (soft plum, pastel):** background `#251f2d`, surface `#2f2738`, line `#4a3f55`, text `#f4e9ee`, muted `#b9a8c2`, accent pink `#ffb3c6` (primary button and focus only), mint `#b5ead7` (forwarding on), peach `#ffd8a8` (idle), rose `#ff9aa2` (errors only), terminal `#1d1824`. The shell's own syntax highlighting (PowerShell PSReadLine) uses the same pastel set: pink commands, lavender parameters, mint strings.
- **Fonts:** jf open 粉圓 (rounded, SIL OFL) for UI text and Traditional Chinese, Annotation Mono (handwriting-style monospace, SIL OFL) for ports, paths, and the terminal. Both ship inside the app under `web/vendor/fonts/` with their licenses. Chosen from three previews; sources: github.com/qwerasd205/AnnotationMono and github.com/justfont/open-huninn-font.
- **Spacing:** multiples of 4 px. Radius 10 px. Tap targets at least 44 px.
- **Icons:** Lucide, inline SVG, `aria-hidden` with a label on the button.
- **States:** pressed scales to 0.96. Switches show on/off text, not only color. Focus uses a 2 px blue outline. Motion respects `prefers-reduced-motion`.
- **Language:** zh-TW and English, all text from the `I18N` table in `web/app.js`.
- **Phone and LAN access were removed.** The window is desktop only.

### Figma

One Figma design on a free plan (keep one design only). The file link is not stored here because this repository is public. Local export goes to `docs/figma/` (not saved yet).

## 繁體中文

**一句話：** 安靜的深色終端機 App。終端機是主角，佔滿視窗，其他東西都不搶位置。

- **版面：** 頂端列（選單鈕、logo）、使用者分頁、舞台（終端機或空狀態）、底部列（使用者與資料夾）。左側邊欄用推的，不蓋住主畫面；裡面有轉發、遠端、開機自動啟動三個開關（各有一行說明），再來是語言與設定檔兩列，就地展開，一次一個。點分頁就開該使用者的終端機。參考：YouTube Music 側邊欄（沒存檔）。視窗 900x620，最小 640x440。
- **配色（柔和梅子、粉彩）：** 背景 `#251f2d`、表面 `#2f2738`、分隔線 `#4a3f55`、文字 `#f4e9ee`、次要文字 `#b9a8c2`、強調粉 `#ffb3c6`（只用在主要按鈕與焦點）、薄荷 `#b5ead7`（轉發中）、蜜桃 `#ffd8a8`（閒置）、玫瑰 `#ff9aa2`（只用在錯誤）、終端機 `#1d1824`。shell 自己的語法上色（PowerShell PSReadLine）用同一組粉彩：指令粉紅、參數薰衣草紫、字串薄荷綠。
- **字型：** 介面文字與繁體中文用 jf open 粉圓（圓體，SIL OFL），端口、路徑與終端機用 Annotation Mono（手寫風等寬，SIL OFL）。兩個字體連同授權檔放在 `web/vendor/fonts/`，隨程式一起發布。從三組預覽中選出；來源：github.com/qwerasd205/AnnotationMono 與 github.com/justfont/open-huninn-font。
- **間距：** 4 px 的倍數。圓角 10 px。可點區域至少 44 px。
- **圖示：** Lucide，內嵌 SVG，圖示本身 `aria-hidden`，按鈕加標籤。
- **狀態：** 按下縮到 0.96。開關用文字顯示開與關，不只靠顏色。焦點是 2 px 粉色外框。動效尊重 `prefers-reduced-motion`。
- **語系：** 繁體中文與英文，所有文字來自 `web/app.js` 的 `I18N` 表。
- **手機與區網連線已移除。** 視窗只做桌面。

### Figma

免費方案，只留一個設計。因為這個 repo 是公開的，檔案連結不存在這裡。本機匯出放 `docs/figma/`（尚未存檔）。
