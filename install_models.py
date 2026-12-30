"""One-time, optional setup. Run with Python 3.12."""
import hashlib
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import urllib.request
import venv

root = Path.home() / ".microsip-notes" / "models"
root.mkdir(mode=0o700, parents=True, exist_ok=True)
venv.create(root / "env", with_pip=True)
python = root / "env" / ("Scripts/python.exe" if sys.platform == "win32" else "bin/python")
subprocess.run([python, "-m", "pip", "install", "sherpa-onnx==2.0.4", "onnxruntime==1.32.0",
                "tokenizers==0.22.2", "numpy==2.6.0"], check=True)

def fetch(url, name, digest):
    dest = root / name
    print("Checking", name)
    if dest.exists() and hashlib.file_digest(dest.open("rb"), "sha256").hexdigest() == digest:
        return
    part = dest.with_suffix(".part")
    with urllib.request.urlopen(url, timeout=120) as response, part.open("wb") as out:
        shutil.copyfileobj(response, out)
    with part.open("rb") as data:
        if hashlib.file_digest(data, "sha256").hexdigest() != digest:
            raise ValueError(f"Checksum mismatch for {name}")
    part.replace(dest)

hf = "https://huggingface.co/Xenova/paraphrase-multilingual-MiniLM-L12-v2/resolve/2c4055b12046f11709e9df2c122e59ffbdc2f900/"
gh = "https://github.com/k2-fsa/sherpa-onnx/releases/download/"
fetch(hf+"tokenizer.json", "tokenizer.json", "b60b6b43406a48bf3638526314f3d232d97058bc93472ff2de930d43686fa441")
fetch(hf+"onnx/model_quantized.onnx", "model_quantized.onnx", "66fc00f5f29afcaff34092e1bdd20008ca3918265a82fb9695a551e510cc4ebc")
fetch(gh+"speaker-recongition-models/3dspeaker_speech_eres2net_base_sv_zh-cn_3dspeaker_16k.onnx",
      "speaker.onnx", "f1ee61be04000b50392a63442e5dd9feaea7e81dddd494d3647cf1c3d88a1498")
fetch(gh+"speaker-segmentation-models/sherpa-onnx-pyannote-segmentation-3-0.tar.bz2",
      "seg.tar.bz2", "24615ee884c897d9d2ba09bb4d30da6bb1b15e685065962db5b02e76e4996488")
with tarfile.open(root / "seg.tar.bz2") as archive:
    with (root / "segment.part").open("wb") as out:
        shutil.copyfileobj(archive.extractfile("sherpa-onnx-pyannote-segmentation-3-0/model.onnx"), out)
(root / "segment.part").replace(root / "segment.onnx")
print("Local models ready")
