"""Run with python -m unittest test_live on Windows."""
import http.client
import os
from pathlib import Path
import threading
import unittest
import wave

import live


class WebTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.server = live.ThreadingHTTPServer((live.HOST, 0), live.Handler)
        cls.thread = threading.Thread(target=cls.server.serve_forever, daemon=True)
        cls.thread.start()

    @classmethod
    def tearDownClass(cls):
        cls.server.shutdown()
        cls.server.server_close()
        cls.thread.join()

    def request(self, method, path, body=None, origin=live.URL):
        conn = http.client.HTTPConnection(*self.server.server_address, timeout=40)
        try:
            conn.request(method, path, body, {
                "Host": f"{live.HOST}:{live.PORT}",
                "Content-Type": "application/octet-stream",
                "Origin": origin,
            })
            response = conn.getresponse()
            return response.status, response.read()
        finally:
            conn.close()

    def test_files(self):
        for path in ("/", "/mic.js", "/style.css", "/app.js"):
            self.assertEqual(self.request("GET", path)[0], 200)
        self.assertEqual(self.request("GET", "/live.py")[0], 404)

    def test_invalid_audio(self):
        self.assertEqual(self.request("POST", "/asr", b"1")[0], 400)
        self.assertEqual(self.request("POST", "/asr", b"12", "https://example.org")[0], 403)

    def test_silence(self):
        self.assertEqual(self.request("POST", "/asr", bytes(32000)), (200, b'{"text": ""}'))

    @unittest.skipUnless(os.getenv("SOUNDLINE_TEST_WAV"), "Optional LibriSpeech fixture")
    def test_speech(self):
        with wave.open(str(Path(os.environ["SOUNDLINE_TEST_WAV"])), "rb") as wav:
            pcm = wav.readframes(wav.getnframes())
        status, body = self.request("POST", "/asr", pcm)
        self.assertEqual(status, 200)
        self.assertIn(b"Concord returned to its place amidst the tents.", body)


if __name__ == "__main__":
    unittest.main()
