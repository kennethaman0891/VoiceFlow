# ============================================================
# VoiceFlow — Setup Script (Windows PowerShell)
# Creates .env, installs dependencies, downloads Whisper model
# ============================================================
$ErrorActionPreference = "Stop"

Write-Host "==============================================" -ForegroundColor Cyan
Write-Host "  VoiceFlow - One-time Setup (Windows)" -ForegroundColor Cyan
$ErrorActionPreference = "Stop"

Write-Host "==============================================" -ForegroundColor Cyan

# 1. Create .env from .env.example if it doesn't exist
if (-not (Test-Path .env)) {
    Write-Host ""
    Write-Host "[1/3] Creating .env file..." -ForegroundColor Yellow
    Copy-Item .env.example .env
    Write-Host "  OK: Created .env - add your GROQ_API_KEY (or leave blank for offline mode)" -ForegroundColor Green
} else {
    Write-Host ""
    Write-Host "[1/3] .env already exists - skipping" -ForegroundColor Green
}

# 2. Install npm dependencies
Write-Host ""
Write-Host "[2/3] Installing npm dependencies..." -ForegroundColor Yellow
Set-Location tauri-app
npm install
Write-Host "  OK: npm install complete" -ForegroundColor Green

# 3. Download Whisper model if not present
Write-Host ""
Write-Host "[3/3] Checking Whisper model..." -ForegroundColor Yellow
$ExpectedSha256 = "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe"
$ModelPath = "src-tauri\models\ggml-base.bin"
if (Test-Path $ModelPath) {
    $ActualHash = (Get-FileHash -Path $ModelPath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($ActualHash -ne $ExpectedSha256) {
        Remove-Item -Force $ModelPath
        throw "Checksum mismatch for $ModelPath (expected $ExpectedSha256, got $ActualHash)"
    }
    Write-Host "  OK: Model already downloaded and verified" -ForegroundColor Green
} else {
    Write-Host "  Downloading ggml-base.bin (141MB)..." -ForegroundColor Yellow
    New-Item -ItemType Directory -Force -Path src-tauri\models | Out-Null
    Invoke-WebRequest -Uri "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin" -OutFile $ModelPath
    $ActualHash = (Get-FileHash -Path $ModelPath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($ActualHash -ne $ExpectedSha256) {
        Remove-Item -Force $ModelPath
        throw "Checksum mismatch for $ModelPath (expected $ExpectedSha256, got $ActualHash)"
    }
    Write-Host "  OK: Model downloaded and verified" -ForegroundColor Green
}

Write-Host ""
$ErrorActionPreference = "Stop"

Write-Host "==============================================" -ForegroundColor Cyan
Write-Host "  Setup complete!" -ForegroundColor Cyan
Write-Host "  Run:  npm run tauri dev    (development)" -ForegroundColor White
Write-Host "        npm run tauri build  (production)" -ForegroundColor White
$ErrorActionPreference = "Stop"

Write-Host "==============================================" -ForegroundColor Cyan
