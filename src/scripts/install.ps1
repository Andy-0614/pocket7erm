# Windows 安裝腳本：先貼上發布頁附的 SHA256，和安裝檔實際算出來的相符才會執行安裝。
# Windows installer: paste the SHA256 published with the file; the installer only runs if it matches.
#
# 用法 / Usage:
#   powershell -ExecutionPolicy Bypass -File install.ps1 -Installer .\pocket7erm_0.1.0_x64-setup.exe
#   加上 -VerifyOnly 只比對，不執行安裝檔 / add -VerifyOnly to check without running.

param(
	[Parameter(Mandatory = $true)]
	[string]$Installer,
	[switch]$VerifyOnly
)

$ErrorActionPreference = "Stop"

function Write-Both([string]$zh, [string]$en) {
	Write-Host "$zh / $en"
}

if (-not (Test-Path -LiteralPath $Installer -PathType Leaf)) {
	Write-Both "找不到安裝檔：$Installer" "Installer not found: $Installer"
	exit 2
}

$file = (Resolve-Path -LiteralPath $Installer).Path
$extension = [System.IO.Path]::GetExtension($file).ToLowerInvariant()
if ($extension -ne ".exe" -and $extension -ne ".msi") {
	Write-Both "只支援 .exe 與 .msi" "Only .exe and .msi are supported"
	exit 2
}

$actual = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
Write-Both "檔案：$file" "File: $file"
Write-Both "請貼上發布頁附的 SHA256（64 個十六進位字元）" "Paste the SHA256 published with this file (64 hex characters)"
$typed = (Read-Host "SHA256").Trim().ToLowerInvariant()

if ($typed -notmatch '^[0-9a-f]{64}$') {
	Write-Both "格式不對，不是 64 個十六進位字元。不執行安裝。" "Wrong format, not 64 hex characters. Not installing."
	exit 1
}

if ($typed -ne $actual) {
	Write-Both "SHA256 不相符，檔案可能被改過或下載不完整。不執行安裝。" "SHA256 does not match; the file may be altered or incomplete. Not installing."
	Write-Host "  貼上的 / pasted : $typed"
	Write-Host "  實際的 / actual : $actual"
	exit 1
}

Write-Both "SHA256 相符。" "SHA256 matches."
if ($VerifyOnly) {
	exit 0
}

if ($extension -eq ".msi") {
	Start-Process -FilePath "msiexec.exe" -ArgumentList @("/i", "`"$file`"") -Wait
} else {
	Start-Process -FilePath $file -Wait
}
