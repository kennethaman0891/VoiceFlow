#!/usr/bin/env bash
# ============================================================
# VoiceFlow — Setup Script (macOS / Linux)
# Creates .env, installs dependencies, downloads Whisper model
# ============================================================
set -euo pipefail

echo "=============================================="
echo "  VoiceFlow — One-time Setup"
echo "=============================================="

# 1. Create .env from .env.example if it doesn't exist
if [ ! -f .env ]; then
  echo ""
  echo "[1/3] Creating .env file..."
  cp .env.example .env
  echo "  ✅ Created .env — add your GROQ_API_KEY (or leave blank for offline mode)"
else
  echo ""
  echo "[1/3] .env already exists — skipping"
fi

# 2. Install npm dependencies
echo ""
echo "[2/3] Installing npm dependencies..."
cd tauri-app
npm install
echo "  ✅ npm install complete"

# 3. Download Whisper model if not present
echo ""
echo "[3/3] Checking Whisper model..."
EXPECTED_SHA256="60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe"
verify_sha256() {
  local file="$1"
  local actual
  if command -v sha256sum >/dev/null 2>&1; then
    actual="$(sha256sum "$file" | awk '{print $1}')"
  else
    actual="$(shasum -a 256 "$file" | awk '{print $1}')"
  fi
  if [ "$actual" != "$EXPECTED_SHA256" ]; then
    echo "  ❌ Checksum mismatch for $file (expected $EXPECTED_SHA256, got $actual)" >&2
    rm -f "$file"
    exit 1
  fi
}

if [ -f src-tauri/models/ggml-base.bin ]; then
  verify_sha256 src-tauri/models/ggml-base.bin
  echo "  ✅ Model already downloaded and verified"
else
  echo "  ⏳ Downloading ggml-base.bin (141MB)..."
  mkdir -p src-tauri/models
  curl -fL -o src-tauri/models/ggml-base.bin \
    https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin
  verify_sha256 src-tauri/models/ggml-base.bin
  echo "  ✅ Model downloaded and verified"
fi

echo ""
echo "=============================================="
echo "  Setup complete!"
echo "  Run:  npm run tauri dev   (development)"
echo "        npm run tauri build (production)"
echo "=============================================="
