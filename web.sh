#!/usr/bin/env bash
# Build the web app into target/web, put data/kosu.bin beside it, and serve it on localhost:8000.
set -euo pipefail
cd "$(dirname "$0")"
rune=$(cargo metadata --format-version 1 | python3 -c 'import json, sys; m = json.load(sys.stdin); print(next(p["manifest_path"] for p in m["packages"] if p["name"] == "rune").removesuffix("/crates/rune/Cargo.toml"))')
"$rune/scripts/web-build.sh" kosu --out target/web --size
ln -sf ../../data/kosu.bin target/web/kosu.bin
echo "http://localhost:8000"
if command -v open >/dev/null; then (sleep 1 && open http://localhost:8000) & fi
python3 -m http.server --bind 127.0.0.1 --directory target/web 8000
