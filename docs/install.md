# 安裝 pocket7erm

安裝檔一律先驗證 SHA256，相符才會執行。不要直接雙擊安裝檔。

## 使用者：安裝

1. 從發布頁下載安裝檔，同一頁會附這個檔案的 SHA256（64 個十六進位字元）。
2. 用下面的腳本安裝。腳本會要求貼上 SHA256，和檔案實際算出來的不同就停止，不執行安裝檔。

Windows（`.exe`、`.msi`）：

```powershell
powershell -ExecutionPolicy Bypass -File scripts/install.ps1 -Installer .\pocket7erm_0.1.0_x64-setup.exe
```

macOS 與 Linux（`.dmg`、`.AppImage`、`.deb`）：

```bash
./scripts/install.sh ./pocket7erm_0.1.0_amd64.AppImage
```

兩支腳本都能加 `-VerifyOnly`（macOS 與 Linux 是 `--verify-only`），只比對不安裝。

SHA256 要從和下載檔案不同的地方確認，例如發布頁的文字或發布者另外告知。只要檔案和雜湊來自同一個被竄改的位置，比對就沒有意義。

## 發布者：產生 SHA256

打包完成後，對每個安裝檔算一次，把結果貼在發布頁檔案旁邊。

```powershell
Get-FileHash .\pocket7erm_0.1.0_x64-setup.exe -Algorithm SHA256
```

```bash
sha256sum pocket7erm_0.1.0_amd64.AppImage
```

macOS 用 `shasum -a 256 <檔案>`。
