#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")"

# A normal Cargo git dependency would fetch every language model.
rev=c2e03f26442ab2e4b9e14c3919a85eede2f86d84
if [ ! -d tinyasr/.git ]; then
    git init -q tinyasr
    git -C tinyasr remote add origin https://github.com/dkaraush/tinyasr.git
fi
if ! git -C tinyasr cat-file -e "$rev" 2>/dev/null; then
    git -C tinyasr fetch --depth 1 --filter=blob:none origin "$rev"
fi
git -C tinyasr checkout "$rev" -- Cargo.toml src LICENSE models/fa.tzf.gz models/silero_vad.onnx.gz
for model in tinyasr/models/{fa.tzf,silero_vad.onnx}; do
    gzip -dc "$model.gz" > "$model"
done
