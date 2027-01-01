"""Run with python -m unittest test_live on Windows."""
import http.client
import json
import os
from pathlib import Path
import threading
import unittest
from unittest.mock import patch
from urllib.parse import quote
import wave

import live

BOOST_SAMPLE = live.ROOT / "audio.cpp/assets/asr_validation/librispeech/librispeech_test_clean_6930-75918-0001.wav"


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

    def request(self, method, path, body=None, origin=live.URL, hotwords="[]"):
        conn = http.client.HTTPConnection(*self.server.server_address, timeout=40)
        try:
            conn.request(method, path, body, {
                "Host": f"{live.HOST}:{live.PORT}",
                "Content-Type": "application/octet-stream",
                "Origin": origin,
                "X-Hotwords": quote(hotwords),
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
        self.assertEqual(self.request("POST", "/asr", bytes(32000), hotwords='["Soundline"]'),
                         (200, b'{"text": ""}'))

    def test_hotword_scope(self):
        with patch.object(live, "transcribe", return_value="") as recognize:
            self.request("POST", "/asr", b"12", hotwords='["Renée", "New York", "Renée"]')
            recognize.assert_called_once_with(b"12", ["Renée", "New York"])
            self.request("POST", "/asr", b"12")
            recognize.assert_called_with(b"12", [])

    def test_invalid_hotwords(self):
        for value in ("null", "[", "[123]", '["a\\nb"]', '["' + "a"*65 + '"]',
                      '["a"' + ',"b"'*64 + ']', " "*6001):
            self.assertEqual(self.request("POST", "/asr", b"12", hotwords=value)[0], 400)

    @unittest.skipUnless(BOOST_SAMPLE.exists(), "Optional audio.cpp checkout")
    def test_hotword_recognition(self):
        with wave.open(str(BOOST_SAMPLE)) as wav:
            pcm = wav.readframes(8 * 16000)
        def recognize(words):
            status, body = self.request("POST", "/asr", pcm, hotwords=json.dumps(words))
            self.assertEqual(status, 200)
            return json.loads(body)["text"].lower().split()

        targets = {"forwarded", "plentiful"}
        self.assertTrue(targets.isdisjoint(recognize(["unrelated"])))
        self.assertTrue(targets.issubset(recognize(sorted(targets))))
        self.assertTrue(targets.isdisjoint(recognize([])))

    @unittest.skipUnless(os.getenv("SOUNDLINE_TEST_WAV"), "Optional LibriSpeech fixture")
    def test_speech(self):
        with wave.open(str(Path(os.environ["SOUNDLINE_TEST_WAV"])), "rb") as wav:
            pcm = wav.readframes(wav.getnframes())
        status, body = self.request("POST", "/asr", pcm)
        self.assertEqual(status, 200)
        self.assertIn(b"Concord returned to its place amidst the tents.", body)


if __name__ == "__main__":
    unittest.main()
