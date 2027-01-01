"""Local TinyASR microphone bridge. Run with python live.py."""
import json
import os
import subprocess
import sys
import webbrowser
import tempfile
import threading
import time
import wave
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import unquote

ROOT = Path(__file__).resolve().parent
AUDIO = ROOT / "runtime"
CLI = AUDIO / "audiocpp_cli.exe"
MODEL = AUDIO / "tinyasr-en-ru-uk-q4_0.gguf"
HOST = "127.0.0.1"
PORT = 8765
URL = f"http://{HOST}:{PORT}"
LOCK = threading.Lock()


def parse_hotwords(header):
    if len(header) > 6000:
        raise ValueError("Hotword list too large")
    words = json.loads(unquote(header, errors="strict"))
    if not isinstance(words, list) or len(words) > 64:
        raise ValueError("Expected up to 64 hotwords")
    for word in words:
        if (not isinstance(word, str) or not word.strip() or len(word) > 64
                or any(ord(c) < 32 or 127 <= ord(c) <= 159 for c in word)):
            raise ValueError("Invalid hotword")
        word.encode("utf-8")  # Reject unpaired JSON surrogates.
    return list(dict.fromkeys(word.strip() for word in words))


def transcribe(pcm, hotwords=()):
    with LOCK, tempfile.TemporaryDirectory() as folder:
        env = os.environ.copy()
        env.pop("SOUNDLINE_HOTWORDS", None)
        if hotwords:
            vocabulary = Path(folder) / "hotwords.txt"
            vocabulary.write_text("\n".join(hotwords), encoding="utf-8", newline="\n")
            env["SOUNDLINE_HOTWORDS"] = str(vocabulary)
        path = Path(folder) / "speech.wav"
        with wave.open(str(path), "wb") as wav:
            wav.setparams((1, 2, 16000, 0, "NONE", ""))
            wav.writeframes(pcm)
        result = subprocess.run(
            [CLI, "--task", "asr", "--family", "tinyasr", "--model", MODEL.name,
             "--backend", "cpu", "--threads", "4", "--audio", path, "--language", "en"],
            cwd=AUDIO, env=env, capture_output=True, timeout=30, encoding="utf-8", errors="replace",
            creationflags=subprocess.CREATE_NO_WINDOW)
        if result.returncode:
            print(result.stderr[-500:])
            raise RuntimeError("TinyASR failed")
        for line in result.stdout.splitlines():
            if line.startswith("text_output="):
                return line.partition("=")[2].strip()
        if "speech_segments=[]" in result.stdout:
            return ""
        raise RuntimeError("Unexpected CLI output")


class Handler(BaseHTTPRequestHandler):
    def reply(self, body, mime="application/json", status=200, duration=None):
        self.send_response(status)
        self.send_header("Content-Type", mime + "; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        if duration is not None:
            self.send_header("Server-Timing", f"asr;dur={duration:.1f}")
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        files = {"/": ("index.html", "text/html"), "/app.js": ("app.js", "text/javascript"),
                 "/mic.js": ("mic.js", "text/javascript"), "/style.css": ("style.css", "text/css")}
        if self.headers.get("Host") != f"{HOST}:{PORT}":
            return self.send_error(403)
        if self.path not in files:
            return self.send_error(404)
        name, mime = files[self.path]
        self.reply((ROOT / "web" / name).read_bytes(), mime)

    def do_POST(self):
        if (self.path != "/asr" or self.headers.get("Origin") != URL
                or self.headers.get("Content-Type") != "application/octet-stream"):
            return self.send_error(403)
        try:
            size = int(self.headers.get("Content-Length", "0"))
            hotwords = parse_hotwords(self.headers.get("X-Hotwords", "[]"))
        except (ValueError, RecursionError):
            size = 0
        if not 0 < size <= 32000 * 14 or size % 2:
            return self.send_error(400)
        try:
            pcm = self.rfile.read(size)
            start = time.perf_counter()
            text = transcribe(pcm, hotwords)
            duration = (time.perf_counter() - start) * 1000
        except (OSError, RuntimeError, subprocess.TimeoutExpired) as error:
            print(error)
            return self.send_error(500)
        self.reply(json.dumps({"text": text}).encode(), duration=duration)


if __name__ == "__main__":
    for file in (CLI, MODEL):
        if not file.is_file():
            raise SystemExit(f"Missing {file}")
    try:
        server = ThreadingHTTPServer((HOST, PORT), Handler)
    except OSError as error:
        raise SystemExit(f"Cannot listen on {URL}. Close any existing server and retry. {error}")
    with server:
        if "--open" in sys.argv:
            webbrowser.open(URL)
        print(f"Open {URL} in Chrome or Edge. Press Ctrl+C to stop.", flush=True)
        try:
            server.serve_forever()
        except KeyboardInterrupt:
            pass
