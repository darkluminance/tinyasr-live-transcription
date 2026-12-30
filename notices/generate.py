"""Rebuild bundle.txt after fetching the Windows crates and checking out audio.cpp."""
import json
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
AUDIO = Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "audio.cpp"
EXTERNAL = AUDIO / "external"
groups = defaultdict(list)


def read(path):
    text = path.read_text(encoding="utf-8-sig").strip()
    return "\n".join(line.rstrip() for line in text.splitlines())


def add(name, content):
    groups[content].append(name)


add("Soundline", read(ROOT / "LICENSE"))
add("TinyASR weights", read(HERE / "gpl.txt"))
add("Silero VAD", read(HERE / "silero.txt"))
add("audio.cpp", read(AUDIO / "LICENSE"))
for component in ["cJSON", "ggml", "libyaml", "sentencepiece", "utf8proc", "lz4", "cpp-httplib",
                  "sentencepiece/third_party/absl", "sentencepiece/third_party/darts_clone",
                  "sentencepiece/third_party/esaxx", "sentencepiece/third_party/protobuf-lite"]:
    path = EXTERNAL / component
    add(component, read(next(p for p in path.iterdir() if p.name.lower().startswith("license"))))
add("ggml llamafile", read(EXTERNAL / "ggml/src/ggml-cpu/llamafile/sgemm.cpp").split("\n\n")[0])
mit = read(ROOT / "LICENSE").split("\n\n", 2)[2]
add("ggml YaRN", "Copyright (c) 2023 Jeffrey Quesnelle and Bowen Peng.\n\n" + mit)

packages = json.loads(subprocess.check_output([
    "cargo", "metadata", "--format-version", "1", "--manifest-path", str(ROOT / "native/Cargo.toml"),
    "--filter-platform", "x86_64-pc-windows-msvc", "--locked", "--offline"
]))["packages"]
for package in sorted(packages, key=lambda p: p["id"]):
    if not package["source"]:
        continue
    name = package["name"]
    label = f"{name} {package['version']} ({package['license']})"
    folder = Path(package["manifest_path"]).parent
    files = [p for p in sorted(folder.iterdir()) if p.is_file()
             and p.name.lower().startswith(("license", "licence", "copying", "notice"))]
    if files:
        for file in files:
            add(f"{label} {file.name}", read(file))
    elif "Apache-2.0" in package["license"]:
        add(label, read(EXTERNAL / "sentencepiece/LICENSE"))
    elif name == "taffy":
        add(label, read(HERE / "taffy.txt"))
    elif name in ("convert_case", "seahash"):
        add(label, "MIT License\nAuthors (Cargo metadata): " + ", ".join(package["authors"]) + "\n\n" + mit)
    else:
        raise ValueError(f"Review missing license for {label}")

with (HERE / "bundle.txt").open("w", encoding="utf-8", newline="\n") as out:
    print(read(ROOT / "THIRD_PARTY.md"), file=out)
    for content, labels in groups.items():
        print("\n" + "=" * 72, *labels, "", content, sep="\n", file=out)
print(f"Processed {len(packages)-1} packages and {len(groups)} distinct notices.")
