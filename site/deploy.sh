#!/usr/bin/env bash
# Publish the same static build to the mirror and Cloudflare Pages.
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

# A repository configured for CI uploads owns deployment on every push.
# Otherwise use the local Wrangler login without exporting OAuth credentials.
ci_upload=$(gh variable list --repo "$repo" --json name,value --jq 'any(.[]; .name=="CLOUDFLARE_ACCOUNT_ID" and .value!="")')
if [[ $ci_upload == false ]]; then
  npx --yes wrangler@4.177.0 pages deploy target/site \
    --project-name tapfold-key --branch main \
    --commit-hash "$(git -C "$work" rev-parse HEAD)" \
    --commit-message "$(git -C "$work" log -1 --format=%s)"
fi
