"""Unit tests for VoiceFlow Whisper API (docker/whisper-api/app.py)."""

from __future__ import annotations

import asyncio
import importlib.util
import os
import sys
import tempfile
import types
import unittest
from pathlib import Path
from unittest.mock import MagicMock, patch


def _install_stubs_if_missing() -> None:
    """Provide minimal stubs for optional third-party deps when running outside Docker."""
    if importlib.util.find_spec("fastapi") is None:
        fastapi_mod = types.ModuleType("fastapi")

        class HTTPException(Exception):
            def __init__(self, status_code: int, detail: str = "", headers: dict | None = None):
                super().__init__(detail)
                self.status_code = status_code
                self.detail = detail
                self.headers = headers or {}

        class FastAPI:
            def __init__(self, **kwargs):
                self.state = types.SimpleNamespace()

            def add_middleware(self, *args, **kwargs):
                pass

            def add_exception_handler(self, *args, **kwargs):
                pass

            def get(self, *args, **kwargs):
                return lambda fn: fn

            def post(self, *args, **kwargs):
                return lambda fn: fn

        fastapi_mod.FastAPI = FastAPI
        fastapi_mod.HTTPException = HTTPException
        fastapi_mod.UploadFile = object
        fastapi_mod.Request = object
        fastapi_mod.Form = lambda default=None: default
        fastapi_mod.Depends = lambda dep=None: dep
        fastapi_mod.status = types.SimpleNamespace(HTTP_401_UNAUTHORIZED=401)
        sys.modules["fastapi"] = fastapi_mod

        cors_mod = types.ModuleType("fastapi.middleware.cors")
        cors_mod.CORSMiddleware = object
        sys.modules["fastapi.middleware"] = types.ModuleType("fastapi.middleware")
        sys.modules["fastapi.middleware.cors"] = cors_mod

        sec_mod = types.ModuleType("fastapi.security")

        class HTTPAuthorizationCredentials:
            def __init__(self, scheme: str = "Bearer", credentials: str = ""):
                self.scheme = scheme
                self.credentials = credentials

        class HTTPBearer:
            def __init__(self, auto_error: bool = True):
                self.auto_error = auto_error

        sec_mod.HTTPAuthorizationCredentials = HTTPAuthorizationCredentials
        sec_mod.HTTPBearer = HTTPBearer
        sys.modules["fastapi.security"] = sec_mod

    if importlib.util.find_spec("slowapi") is None:
        for mod_name in ("slowapi", "slowapi.errors", "slowapi.util"):
            m = types.ModuleType(mod_name)
            m.__path__ = []
            sys.modules[mod_name] = m
        class _Limiter:
            def __init__(self, **kwargs):
                pass

            def limit(self, *args, **kwargs):
                return lambda fn: fn

        sys.modules["slowapi"].Limiter = _Limiter
        sys.modules["slowapi"]._rate_limit_exceeded_handler = lambda *a, **k: None
        sys.modules["slowapi.errors"].RateLimitExceeded = Exception
        sys.modules["slowapi.util"].get_remote_address = lambda r: "127.0.0.1"

    for mod_name in ("uvicorn", "whisper"):
        if importlib.util.find_spec(mod_name) is None and mod_name not in sys.modules:
            m = types.ModuleType(mod_name)
            if mod_name == "whisper":
                m.Whisper = object
                m.load_model = lambda *a, **k: MagicMock()
            sys.modules[mod_name] = m


_TEMP_CACHE = tempfile.mkdtemp(prefix="whisper_test_cache_")
os.environ.setdefault("WHISPER_CACHE", _TEMP_CACHE)
_install_stubs_if_missing()

APP_PATH = Path(__file__).resolve().parent / "app.py"
SPEC = importlib.util.spec_from_file_location("whisper_api_app", APP_PATH)
assert SPEC and SPEC.loader
app_mod = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(app_mod)


class _FakeUploadFile:
    def __init__(self, filename: str | None, content_type: str | None, chunks: list[bytes]):
        self.filename = filename
        self.content_type = content_type
        self._chunks = list(chunks)
        self.reads = 0

    async def read(self, size: int = -1) -> bytes:
        self.reads += 1
        if not self._chunks:
            return b""
        return self._chunks.pop(0)


class WhisperApiTests(unittest.IsolatedAsyncioTestCase):
    def test_validate_file_requires_valid_extension_and_mime(self) -> None:
        app_mod.validate_file(_FakeUploadFile("clip.wav", "audio/wav", []))
        app_mod.validate_file(_FakeUploadFile("clip.mp3", "audio/mpeg; charset=binary", []))

        with self.assertRaises(app_mod.HTTPException) as ctx:
            app_mod.validate_file(_FakeUploadFile("clip.wav", "", []))
        self.assertEqual(ctx.exception.status_code, 400)

        with self.assertRaises(app_mod.HTTPException) as ctx:
            app_mod.validate_file(_FakeUploadFile("clip.wav", "application/octet-stream", []))
        self.assertEqual(ctx.exception.status_code, 400)

        with self.assertRaises(app_mod.HTTPException) as ctx:
            app_mod.validate_file(_FakeUploadFile("clip.exe", "audio/wav", []))
        self.assertEqual(ctx.exception.status_code, 400)

    def test_validate_audio_magic_bytes(self) -> None:
        valid_headers = [
            b"RIFF\x24\x00\x00\x00WAVEfmt ",
            b"ID3\x03\x00\x00\x00\x00\x00\x00",
            b"\xff\xfb\x90\x00",
            b"fLaC\x00\x00\x00\x22",
            b"OggS\x00\x02\x00\x00",
            b"\x00\x00\x00\x20ftypM4A ",
            b"\x1a\x45\xdf\xa3\x9f\x42\x86\x81",
        ]
        for hdr in valid_headers:
            app_mod.validate_audio_magic_bytes(hdr)

        for bad in (b"MZ\x90\x00\x03\x00", b"<html><body>no</body></html>", b""):
            with self.assertRaises(app_mod.HTTPException) as ctx:
                app_mod.validate_audio_magic_bytes(bad)
            self.assertEqual(ctx.exception.status_code, 400)

    def test_validate_model_name_restricts_oom_models(self) -> None:
        for ok in ("tiny", "base", "small"):
            app_mod.validate_model_name(ok)
        for bad in ("medium", "large-v3", "large-v2", "large-v1"):
            with self.assertRaises(app_mod.HTTPException) as ctx:
                app_mod.validate_model_name(bad)
            self.assertEqual(ctx.exception.status_code, 400)

    async def test_stream_upload_aborts_early_on_oversize(self) -> None:
        wav_hdr = b"RIFF\x24\x00\x00\x00WAVEfmt " + b"\x00" * 100
        # 3 chunks, second chunk pushes total over patched MAX_FILE_SIZE
        fake = _FakeUploadFile("big.wav", "audio/wav", [wav_hdr, b"a" * 200, b"b" * 200])
        with patch.object(app_mod, "MAX_FILE_SIZE", 150):
            with self.assertRaises(app_mod.HTTPException) as ctx:
                await app_mod.stream_upload_to_tempfile(fake)
        self.assertEqual(ctx.exception.status_code, 413)
        self.assertEqual(fake.reads, 2)

    async def test_stream_upload_valid_wav_and_empty_file(self) -> None:
        empty = _FakeUploadFile("empty.wav", "audio/wav", [])
        with self.assertRaises(app_mod.HTTPException) as ctx:
            await app_mod.stream_upload_to_tempfile(empty)
        self.assertEqual(ctx.exception.status_code, 400)

        wav_hdr = b"RIFF\x24\x00\x00\x00WAVEfmt "
        good = _FakeUploadFile("ok.wav", "audio/wav", [wav_hdr])
        path = await app_mod.stream_upload_to_tempfile(good)
        try:
            self.assertTrue(os.path.exists(path))
        finally:
            os.unlink(path)

    async def test_verify_token(self) -> None:
        creds_cls = app_mod.HTTPAuthorizationCredentials
        with patch.object(app_mod, "WHISPER_API_TOKEN", ""):
            await app_mod.verify_token(None)

        with patch.object(app_mod, "WHISPER_API_TOKEN", "top-secret"):
            await app_mod.verify_token(creds_cls(scheme="Bearer", credentials="top-secret"))
            with self.assertRaises(app_mod.HTTPException) as ctx:
                await app_mod.verify_token(None)
            self.assertEqual(ctx.exception.status_code, 401)
            with self.assertRaises(app_mod.HTTPException) as ctx2:
                await app_mod.verify_token(creds_cls(scheme="Bearer", credentials="wrong"))
            self.assertEqual(ctx2.exception.status_code, 401)

    async def test_get_model_passes_download_root_and_serializes(self) -> None:
        mock_model = MagicMock()
        app_mod._model = None
        app_mod._loaded_model_name = None
        with patch.object(app_mod.whisper, "load_model", return_value=mock_model) as loader:
            m1, m2 = await asyncio.gather(app_mod.get_model("small"), app_mod.get_model("small"))
        self.assertIs(m1, mock_model)
        self.assertIs(m2, mock_model)
        loader.assert_called_once_with(
            "small",
            device=app_mod.MODEL_DEVICE,
            download_root=str(app_mod.OUTPUT_DIR),
        )

    async def test_transcribe_streaming_uses_valid_whisper_kwargs(self) -> None:
        mock_model = MagicMock()
        mock_model.transcribe.return_value = {
            "text": "hello world",
            "segments": [{"start": 0.0, "end": 1.234, "text": " hello world "}],
        }
        wav = _FakeUploadFile("ok.wav", "audio/wav", [b"RIFF\x24\x00\x00\x00WAVEfmt "])
        with patch.object(app_mod, "get_model", return_value=mock_model):
            resp = await app_mod.transcribe_streaming(
                request=MagicMock(),
                file=wav,
                model="base",
                language="en",
                chunk_length=15.0,
                _=None,
            )
        self.assertEqual(resp["text"], "hello world")
        self.assertEqual(resp["segments"], [{"start": 0.0, "end": 1.23, "text": "hello world"}])
        _, kwargs = mock_model.transcribe.call_args
        for bad_kwarg in ("chunk_length_s", "batch_size", "conditionally_preprocess"):
            self.assertNotIn(bad_kwarg, kwargs)


if __name__ == "__main__":
    unittest.main()
