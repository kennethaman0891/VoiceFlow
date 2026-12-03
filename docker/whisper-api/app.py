"""
VoiceFlow Whisper API — self-hosted transcription server.
Drop-in replacement for Groq's Whisper endpoint.

Usage:
    curl -X POST http://localhost:8081/transcribe          -F "file=@meeting.mp3"          -F "model=base"          -F "language=en"

Response:
    { "text": "...", "segments": [...], "language": "en" }
"""

from __future__ import annotations

import asyncio
import hmac
import os
import re
import tempfile
from pathlib import Path
from typing import Optional

from fastapi import Depends, FastAPI, Form, HTTPException, Request, UploadFile, status
from fastapi.middleware.cors import CORSMiddleware
from fastapi.security import HTTPAuthorizationCredentials, HTTPBearer
from slowapi import Limiter, _rate_limit_exceeded_handler
from slowapi.errors import RateLimitExceeded
from slowapi.util import get_remote_address
import uvicorn
import whisper

# ── Configuration ───────────────────────────────────────────────
MODEL_NAME: str = os.getenv("WHISPER_MODEL", "base")          # tiny|base|small
MODEL_DEVICE: str = os.getenv("WHISPER_DEVICE", "cpu")       # cpu|cuda
OUTPUT_DIR: Path = Path(os.getenv("WHISPER_CACHE", "/app/models"))
OUTPUT_DIR.mkdir(parents=True, exist_ok=True)
WHISPER_API_TOKEN: str = os.getenv("WHISPER_API_TOKEN", "")

# Security limits
MAX_FILE_SIZE: int = 50 * 1024 * 1024  # 50 MB
UPLOAD_CHUNK_SIZE: int = 64 * 1024     # 64 KB
VALID_MODELS: set[str] = {"tiny", "base", "small"}
ALLOWED_MIME_TYPES: set[str] = {
    "audio/wav", "audio/x-wav", "audio/wave",
    "audio/mp3", "audio/mpeg",
    "audio/mp4", "audio/x-m4a",
    "audio/flac", "audio/x-flac",
    "audio/ogg", "audio/opus",
    "audio/webm",
    "audio/aac", "audio/x-aac",
    "audio/aiff", "audio/x-aiff",
}
ALLOWED_EXTENSIONS: set[str] = {
    ".wav", ".mp3", ".m4a", ".flac", ".ogg", ".opus",
    ".webm", ".aac", ".aiff", ".aif"
}
RATE_LIMIT_DEFAULT: str = "30/minute"
RATE_LIMIT_TRANSCRIBE: str = "10/minute"

app = FastAPI(
    title="VoiceFlow Whisper API",
    description="Self-hosted OpenAI Whisper endpoint — zero telemetry, runs fully offline.",
    version="1.0.0",
)

# CORS - restrict to localhost for security
app.add_middleware(
    CORSMiddleware,
    allow_origins=["http://localhost:5173", "http://localhost:3000", "http://127.0.0.1:5173", "http://127.0.0.1:3000", "tauri://localhost"],
    allow_credentials=False,
    allow_methods=["GET", "POST"],
    allow_headers=["*"],
)

# Rate limiter
limiter = Limiter(key_func=get_remote_address, default_limits=[RATE_LIMIT_DEFAULT])
app.state.limiter = limiter
app.add_exception_handler(RateLimitExceeded, _rate_limit_exceeded_handler)

_bearer_scheme = HTTPBearer(auto_error=False)


async def verify_token(
    credentials: Optional[HTTPAuthorizationCredentials] = Depends(_bearer_scheme),
) -> None:
    """Enforce optional Bearer token auth when WHISPER_API_TOKEN is configured."""
    if not WHISPER_API_TOKEN:
        return
    if credentials is None or not hmac.compare_digest(
        credentials.credentials.encode("utf-8"),
        WHISPER_API_TOKEN.encode("utf-8"),
    ):
        raise HTTPException(
            status_code=status.HTTP_401_UNAUTHORIZED,
            detail="Invalid or missing authentication token",
            headers={"WWW-Authenticate": "Bearer"},
        )


# ── Model loading (lazy — on first request) ─────────────────────
_model: Optional[whisper.Whisper] = None
_loaded_model_name: Optional[str] = None
_model_lock: asyncio.Lock = asyncio.Lock()


async def get_model(model_name: str = MODEL_NAME) -> whisper.Whisper:
    """Load or reload the Whisper model safely without blocking the event loop."""
    global _model, _loaded_model_name
    async with _model_lock:
        if _model is None or _loaded_model_name != model_name:
            print(f"[whisper-api] Loading model '{model_name}' on {MODEL_DEVICE} ...")
            _model = await asyncio.to_thread(
                whisper.load_model,
                model_name,
                device=MODEL_DEVICE,
                download_root=str(OUTPUT_DIR),
            )
            _loaded_model_name = model_name
            print("[whisper-api] Model ready.")
        return _model

# ── Validation helpers ──────────────────────────────────────────

def validate_file(file: UploadFile) -> None:
    """Validate uploaded file filename, extension, and Content-Type."""
    # Check filename
    if not file.filename:
        raise HTTPException(status_code=400, detail="No filename provided")

    # Check extension
    ext = Path(file.filename).suffix.lower()
    if ext not in ALLOWED_EXTENSIONS:
        raise HTTPException(
            status_code=400,
            detail=f"File extension '{ext}' not allowed. Allowed: {', '.join(sorted(ALLOWED_EXTENSIONS))}"
        )

    # Check MIME type (from content-type header)
    content_type = (file.content_type or "").split(";")[0].strip().lower()
    if not content_type or content_type not in ALLOWED_MIME_TYPES:
        raise HTTPException(
            status_code=400,
            detail=f"MIME type '{content_type}' not allowed. Allowed: {', '.join(sorted(ALLOWED_MIME_TYPES))}"
        )


def validate_audio_magic_bytes(header: bytes) -> None:
    """Verify audio container magic bytes before passing data to ffmpeg."""
    if len(header) < 4:
        raise HTTPException(status_code=400, detail="Invalid or truncated audio file")

    is_wav = header.startswith(b"RIFF") and len(header) >= 12 and header[8:12] == b"WAVE"
    is_mp3 = header.startswith(b"ID3") or (header[0] == 0xFF and (header[1] & 0xE0) == 0xE0)
    is_flac = header.startswith(b"fLaC")
    is_ogg = header.startswith(b"OggS")
    is_mp4 = len(header) >= 12 and header[4:8] == b"ftyp"
    is_webm_mkv = header.startswith(b"\x1a\x45\xdf\xa3")
    is_aiff = header.startswith(b"FORM") and len(header) >= 12 and header[8:12] in (b"AIFF", b"AIFC")

    if not (is_wav or is_mp3 or is_flac or is_ogg or is_mp4 or is_webm_mkv or is_aiff):
        raise HTTPException(status_code=400, detail="Invalid or unrecognized audio file format")


def validate_model_name(model: str) -> None:
    """Restrict model selection to models that fit within container memory."""
    if model not in VALID_MODELS:
        raise HTTPException(status_code=400, detail=f"Invalid model. Choose from: {', '.join(sorted(VALID_MODELS))}")

def validate_language(language: Optional[str]) -> None:
    """Accept a short BCP-47-ish code and nothing that could be a path or prompt."""
    if language is None:
        return
    if not isinstance(language, str) or not re.fullmatch(r"[A-Za-z]{2,3}(-[A-Za-z0-9]{2,8})?", language):
        raise HTTPException(status_code=400, detail="Invalid language code")


def validate_chunk_length(chunk_length: float) -> None:
    if not isinstance(chunk_length, (int, float)) or not 1.0 <= float(chunk_length) <= 30.0:
        raise HTTPException(status_code=400, detail="Chunk length must be between 1 and 30 seconds")


def sanitize_filename(filename: str) -> str:
    """Sanitize filename to prevent path traversal."""
    # Keep only the basename
    name = Path(filename).name
    # Remove any non-alphanumeric chars except . _ -
    name = re.sub(r'[^a-zA-Z0-9._-]', '_', name)
    # Limit length
    if len(name) > 255:
        name = name[:255]
    return name

async def stream_upload_to_tempfile(file: UploadFile) -> str:
    """Stream upload in chunks, enforce MAX_FILE_SIZE and audio magic bytes, return temp path."""
    safe_suffix = Path(sanitize_filename(file.filename or "")).suffix
    if safe_suffix not in ALLOWED_EXTENSIONS:
        safe_suffix = ".wav"

    tmp = tempfile.NamedTemporaryFile(suffix=safe_suffix, delete=False)
    total_size = 0
    header_checked = False
    try:
        while True:
            chunk = await file.read(UPLOAD_CHUNK_SIZE)
            if not chunk:
                break
            total_size += len(chunk)
            if total_size > MAX_FILE_SIZE:
                raise HTTPException(
                    status_code=413,
                    detail=f"File too large. Maximum size: {MAX_FILE_SIZE // (1024*1024)} MB",
                )
            if not header_checked:
                validate_audio_magic_bytes(chunk[:64])
                header_checked = True
            tmp.write(chunk)

        if total_size == 0:
            raise HTTPException(status_code=400, detail="Empty file")

        tmp.close()
        return tmp.name
    except Exception:
        tmp.close()
        try:
            os.unlink(tmp.name)
        except OSError:
            pass
        raise


def format_segments(result: dict) -> list[dict]:
    """Normalize Whisper segments for JSON responses."""
    return [
        {
            "start": round(s["start"], 2),
            "end": round(s["end"], 2),
            "text": s["text"].strip(),
        }
        for s in result.get("segments", [])
    ]


# ── Endpoints ───────────────────────────────────────────────────

@app.get("/health")
async def health() -> dict[str, str]:
    status_str = "loaded" if _model is not None else "loading"
    return {"status": status_str, "model": _loaded_model_name or MODEL_NAME, "device": MODEL_DEVICE}


@app.post("/transcribe")
@limiter.limit(RATE_LIMIT_TRANSCRIBE)
async def transcribe(
    request: Request,
    file: UploadFile,
    model: str = Form("base"),
    language: Optional[str] = Form(None),
    task: str = Form("transcribe"),
    temperature: float = Form(0.0),
    _: None = Depends(verify_token),
):
    """Transcribe an audio file. Returns text + optional segments."""
    validate_file(file)
    validate_model_name(model)

    if task not in ("transcribe", "translate"):
        raise HTTPException(status_code=400, detail="Task must be 'transcribe' or 'translate'")

    if not 0.0 <= temperature <= 1.0:
        raise HTTPException(status_code=400, detail="Temperature must be between 0.0 and 1.0")

    validate_language(language)

    tmp_path = await stream_upload_to_tempfile(file)
    try:
        whisp = await get_model(model)
        result = await asyncio.to_thread(
            whisp.transcribe,
            tmp_path,
            language=language,
            task=task,
            temperature=temperature,
            word_timestamps=(task == "translate"),
        )

        return {
            "text": result["text"].strip(),
            "language": result.get("language", language or "auto"),
            "segments": format_segments(result),
            "duration_seconds": round(result.get("duration", 0), 2),
        }
    finally:
        try:
            os.unlink(tmp_path)
        except OSError:
            pass


@app.post("/transcribe-streaming")
@limiter.limit(RATE_LIMIT_TRANSCRIBE)
async def transcribe_streaming(
    request: Request,
    file: UploadFile,
    model: str = Form("base"),
    language: Optional[str] = Form(None),
    chunk_length: float = Form(30.0),
    _: None = Depends(verify_token),
):
    """Streaming-style transcription — returns segments as they become available."""
    validate_file(file)
    validate_model_name(model)
    validate_language(language)
    validate_chunk_length(chunk_length)

    tmp_path = await stream_upload_to_tempfile(file)
    try:
        whisp = await get_model(model)
        result = await asyncio.to_thread(
            whisp.transcribe,
            tmp_path,
            language=language,
            task="transcribe",
            condition_on_previous_text=False,
        )

        return {
            "text": result["text"].strip(),
            "segments": format_segments(result),
        }
    finally:
        try:
            os.unlink(tmp_path)
        except OSError:
            pass

if __name__ == "__main__":
    # Direct runs stay on loopback. The container command listens on 0.0.0.0
    # and docker-compose publishes that port only on 127.0.0.1.
    uvicorn.run("app:app", host="127.0.0.1", port=8080, log_level="info")
