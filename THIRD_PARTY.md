# Third-party components

Soundline's own code uses the MIT license in [LICENSE](LICENSE). The model, inference engine and dependencies retain their own terms. The [notice bundle](notices/bundle.txt) contains license texts and attributions for the Windows distribution.

## Speech model and corresponding source

- [TinyASR](https://huggingface.co/TelegramMessenger/TinyASR/tree/7a22af6ecb5b28aab96afb92be6b528b079a4d7d) from Telegram Messenger. The [pinned revision](https://huggingface.co/TelegramMessenger/TinyASR/blob/7a22af6ecb5b28aab96afb92be6b528b079a4d7d/README.md) is the basis for this distribution. The GGUF metadata specifies GPL-3.0-or-later. The embedded [Silero voice activity detector](https://github.com/snakers4/silero-vad) uses the MIT license.
- [TinyASR-GGUF](https://huggingface.co/amx-community/TinyASR-GGUF/blob/56a6230b4e486b5cd00caff028644a8051bc3992/tinyasr-en-ru-uk-q4_0.gguf) from amx-community. The [pinned GGUF card](https://huggingface.co/amx-community/TinyASR-GGUF/blob/56a6230b4e486b5cd00caff028644a8051bc3992/README.md) identifies the model license as GPL-3.0. On December 26, 2026, the community converted the original model into GGUF and repacked tensor storage. The conversion is unofficial. Soundline uses that file unchanged. Its SHA-256 is `fa6d7c140a25c94cab5e18c03753485dd247c9e77c0331978b0a4a6e646ae3ae`.

To reproduce the conversion, use the full pinned audio.cpp checkout described in the README. The converter needs `model_specs/tinyasr.json` from that checkout. Download [en-ru-uk.tzf.gz](https://huggingface.co/TelegramMessenger/TinyASR/resolve/7a22af6ecb5b28aab96afb92be6b528b079a4d7d/models/en-ru-uk.tzf.gz) and [silero_vad.onnx.gz](https://huggingface.co/TelegramMessenger/TinyASR/resolve/7a22af6ecb5b28aab96afb92be6b528b079a4d7d/models/silero_vad.onnx.gz). Decompress both files and place them in `audio.cpp/tools/gguf/` beside [tinyasr_convert.py](https://github.com/0xShug0/audio.cpp/blob/1a5ef27a9ebd4931c2317804be7e891934657364/tools/gguf/tinyasr_convert.py). Run these commands in that folder.

```sh
python -m pip install numpy gguf onnx
python tinyasr_convert.py --tzf en-ru-uk.tzf --vad silero_vad.onnx --type q4_0 --output tinyasr-en-ru-uk-q4_0.gguf
```

The pinned upstream TinyASR repository also provides the training files and floating-point checkpoint. Keep the license notices and access to the corresponding sources available when redistributing the model.

## Inference and desktop software

The separate [audio.cpp CLI](https://github.com/0xShug0/audio.cpp/tree/1a5ef27a9ebd4931c2317804be7e891934657364) is built from source under Apache-2.0. See [the engine's license notes](https://github.com/0xShug0/audio.cpp/blob/1a5ef27a9ebd4931c2317804be7e891934657364/docs/models/tinyasr.md) and [vendored dependencies](https://github.com/0xShug0/audio.cpp/tree/1a5ef27a9ebd4931c2317804be7e891934657364/external).

The Windows interface uses [GPUI](https://crates.io/crates/gpui) and captures audio via [CPAL](https://crates.io/crates/cpal). The exact Rust package versions and checksums are in [Cargo.lock](native/Cargo.lock).
