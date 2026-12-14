# pocket7erm design / 設計

## English

**One line:** a quiet dark terminal app. The terminal is the main thing and fills the window; everything else stays out of the way.

- **Layout:** top bar (menu button, logo), user tabs, stage (terminal or empty state), bottom bar (user and folder). The left sidebar pushes the main area instead of covering it. It holds the Forwarding, Remote and Start-at-login switches (each with a one-line description), then Language and Config file rows that expand in place, one at a time. Clicking a tab opens its terminal. Reference: the YouTube Music sidebar (no saved file). Window 900x620, minimum 640x440.
- **Colors (Tokyo Night):** background `#1a1b26`, surface `#24283b`, line `#3b4261`, text `#c0caf5`, muted `#8089b3`, accent blue `#7aa2f7` (primary button only), green `#9ece6a` (forwarding on), red `#f7768e` (errors only), terminal `#16161e`.
- **Fonts:** Noto Sans TC for UI, JetBrains Mono for ports, paths, and the terminal.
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
- **配色（Tokyo Night）：** 背景 `#1a1b26`、表面 `#24283b`、分隔線 `#3b4261`、文字 `#c0caf5`、次要文字 `#8089b3`、強調藍 `#7aa2f7`（只用在主要按鈕）、綠 `#9ece6a`（轉發中）、紅 `#f7768e`（只用在錯誤）、終端機 `#16161e`。
- **字型：** 介面用 Noto Sans TC，端口、路徑與終端機用 JetBrains Mono。
- **間距：** 4 px 的倍數。圓角 10 px。可點區域至少 44 px。
- **圖示：** Lucide，內嵌 SVG，圖示本身 `aria-hidden`，按鈕加標籤。
- **狀態：** 按下縮到 0.96。開關用文字顯示開與關，不只靠顏色。焦點是 2 px 藍色外框。動效尊重 `prefers-reduced-motion`。
- **語系：** 繁體中文與英文，所有文字來自 `web/app.js` 的 `I18N` 表。
- **手機與區網連線已移除。** 視窗只做桌面。

### Figma

免費方案，只留一個設計。因為這個 repo 是公開的，檔案連結不存在這裡。本機匯出放 `docs/figma/`（尚未存檔）。
