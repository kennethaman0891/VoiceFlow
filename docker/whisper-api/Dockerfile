# ============================================================
# VoiceFlow — Whisper API: lightweight STT fallback server
#
# Provides a local /transcribe endpoint powered by
# openai/whisper (Python) as a self-hosted alternative to Groq.
#
#   curl -X POST http://localhost:8081/transcribe #        -F "file=@audio.wav" #        -F "model=base"
#
#   Models available: tiny | base | small | medium | large-v3
#
# Build:
#   docker build -f docker/whisper-api/Dockerfile -t voiceflow/whisper-api .
#
# Run:
#   docker run -d -p 8081:8080 #     -v voiceflow-whisper-cache:/app/models #     --name voiceflow-whisper-api #     voiceflow/whisper-api
# ============================================================

FROM python:3.11.11-slim AS builder

# Build dependencies for compiling Python packages
RUN apt-get update && apt-get install -y --no-install-recommends \
    gcc \
    && rm -rf /var/lib/apt/lists/*

RUN python -m venv /opt/venv
ENV PATH="/opt/venv/bin:${PATH}"

# FastAPI + uvicorn for the HTTP layer; openai-whisper for STT
RUN pip install --no-cache-dir \
    fastapi==0.115.6 \
    uvicorn[standard]==0.32.1 \
    openai-whisper==20240930 \
    soundfile==0.12.1 \
    aiofiles==24.1.0 \
    slowapi==0.1.9

FROM python:3.11.11-slim

# Runtime deps for audio processing (no gcc in runtime image)
RUN apt-get update && apt-get install -y --no-install-recommends \
    ffmpeg \
    libsndfile1 \
    && rm -rf /var/lib/apt/lists/*

# Create non-root user
RUN groupadd -r appuser && useradd -r -g appuser -d /app -s /sbin/nologin appuser

WORKDIR /app

COPY --from=builder /opt/venv /opt/venv
ENV PATH="/opt/venv/bin:${PATH}"

# Copy application
COPY docker/whisper-api/app.py /app/app.py

# Create models directory and set ownership
RUN mkdir -p /app/models && chown -R appuser:appuser /app

# Switch to non-root user before pre-downloading model
USER appuser

# Pre-download the 'base' model on build so first request is instant
RUN python -c "import whisper; whisper.load_model('base', download_root='/app/models')" \
    || echo "Note: model download skipped (no GPU/network in build)"

EXPOSE 8080

HEALTHCHECK --interval=30s --timeout=10s --retries=3   CMD python -c "import urllib.request; urllib.request.urlopen('http://localhost:8080/health')"   || exit 1

CMD ["uvicorn", "app:app", "--host", "0.0.0.0", "--port", "8080"]
