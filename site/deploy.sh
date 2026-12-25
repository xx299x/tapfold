#!/usr/bin/env bash
# Deploy only the static build to the dedicated Pages repository.
set -euo pipefail
cd "$(dirname "$0")/.."
node site/build.mjs
repo=xx299x/tapfold-pages
work=$(mktemp -d)
trap 'rm -r "$work"' EXIT
gh repo clone "$repo" "$work" -- --depth 1
git -C "$work" switch -C main
cp -R target/site/. "$work/"
cp LICENSE "$work/"
touch "$work/.nojekyll"
git -C "$work" add -- .nojekyll LICENSE LICENSE.txt index.html style.css app.js assets/ preview/
if ! git -C "$work" diff --cached --quiet; then
  git -C "$work" commit -m "Update Tapfold website"
  git -C "$work" push origin HEAD:main
fi
