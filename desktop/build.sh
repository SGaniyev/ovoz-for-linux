#!/bin/bash
# Builds dist/ovoz and installs it for the current user. With --no-install: only builds it.
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$PATH:$HOME/.cargo/bin"

for tool in git cargo cc; do
    command -v $tool > /dev/null || { echo "$tool is not installed: see README.md" >&2; exit 1; }
done

# The speech recognition library and its models.
COMMIT=70dc7786290e6481693242ab9f296b6e446576e1
MODELS="uz.tzf en-ru-uk.tzf silero_vad.onnx"
TINYASR=vendor/tinyasr
if [ ! -f "$TINYASR/models/silero_vad.onnx.gz" ]; then
    git init -q "$TINYASR"
    git -C "$TINYASR" remote | grep -q origin ||
        git -C "$TINYASR" remote add origin https://github.com/dkaraush/tinyasr.git
    git -C "$TINYASR" sparse-checkout set --no-cone '/*' '!/models/*' '!/web/' \
        $(printf '/models/%s.gz ' $MODELS)
    git -C "$TINYASR" fetch -q --depth 1 --filter=blob:none origin "$COMMIT"
    git -C "$TINYASR" checkout -q FETCH_HEAD
fi
mkdir -p Models
for m in $MODELS; do
    [ -f "Models/$m" ] || { gunzip -c "$TINYASR/models/$m.gz" > "Models/$m.part" && mv "Models/$m.part" "Models/$m"; }
done

cargo build --release

APP=dist/ovoz
mkdir -p "$APP/Models"
install -m 755 target/release/Ovoz "$APP/ovoz"
install -m 755 linux/install.sh "$APP/"
install -m 644 linux/ovoz.svg linux/70-ovoz.rules ../LICENSE "$APP/"
install -m 644 Models/* "$APP/Models/"
echo "Built: $PWD/$APP"
[ "${1:-}" = --no-install ] || "$APP/install.sh"
