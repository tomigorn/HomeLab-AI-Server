#!/bin/sh
set -e
mkdir -p /work/user /work/input /work/output
exec python main.py --listen 0.0.0.0 --port 8188 --disable-auto-launch --offline --disable-all-custom-nodes --disable-metadata --disable-assets --database-url sqlite:///:memory: --models-directory /models --output-directory /work/output --input-directory /work/input --temp-directory /work --user-directory /work/user --preview-method none --disable-dynamic-vram "$@"
