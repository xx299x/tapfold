#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p target
make_icon() {
  ffmpeg -loglevel error -y -i "$1" -vf 'scale=256:256:flags=lanczos,format=rgba' -frames:v 1 "$2"
}
make_icon packaging/tapfold.svg assets/tapfold.png
sed -e '/<circle /d' -e '/<\/svg>/i\  <circle cx="193" cy="61" r="41" fill="#ec945b"/><path d="M177 40h11v42h-11zm21 0h11v42h-11z" fill="#102d36"/>' packaging/tapfold.svg >target/paused.svg
make_icon target/paused.svg assets/paused.png
ffmpeg -loglevel error -y -i assets/tapfold.png -vf scale=128:128 -frames:v 1 -c:v bmp -pix_fmt bgra packaging/tapfold.ico
