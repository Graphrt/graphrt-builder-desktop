#!/usr/bin/env bash
# Publish a DRAFT release once it is complete (scripts/release-ready.py): every Windows
# and Linux bundle with its signature, latest.json with every updater platform, macOS
# when its bundles are attached, SHA256SUMS over everything. Publishing makes it the
# latest release, so installed apps are offered the update from then on.
#
# Usage: scripts/publish-release.sh <vX.Y.Z> [--require-macos]
#   --require-macos  refuse to publish without macOS (the signed macOS job succeeded)
#
# Needs gh (GH_TOKEN with contents: write) and python3. GITHUB_REPOSITORY overrides the
# repository. A release that is already published is left alone (exit 0).
# Used by .github/workflows/release.yml (job `publish`).
set -euo pipefail

tag="${1:?tag, e.g. v0.2.1}"
shift
require_macos=()
while [ $# -gt 0 ]; do
  case "$1" in
    --require-macos) require_macos=(--require-macos) ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
  esac
  shift
done

repo_root="$(cd "$(dirname "$0")/.." && pwd)"
repository="${GITHUB_REPOSITORY:-Graphrt/graphrt-builder-desktop}"
version="${tag#v}"
work_dir="$(mktemp -d)"
trap 'rm -rf "$work_dir"' EXIT

# Drafts are not reachable through /releases/tags/<tag>, so search the list.
release="$(gh api "repos/$repository/releases?per_page=100" \
  --jq ".[] | select(.tag_name == \"$tag\") | \"\(.id) \(.draft)\"" | head -n 1)"
if [ -z "$release" ]; then
  echo "error: no release for $tag in $repository" >&2
  exit 1
fi
read -r release_id is_draft <<<"$release"
if [ "$is_draft" != "true" ]; then
  echo "Release $tag is already published; nothing to do."
  exit 0
fi

gh api --paginate "repos/$repository/releases/$release_id/assets?per_page=100" \
  --jq '.[] | "\(.id)\t\(.name)"' > "$work_dir/asset-list.tsv"
cut -f2 "$work_dir/asset-list.tsv" > "$work_dir/names.txt"
for name in latest.json SHA256SUMS; do
  asset_id="$(awk -F'\t' -v n="$name" '$2 == n { print $1 }' "$work_dir/asset-list.tsv")"
  if [ -z "$asset_id" ]; then
    echo "error: draft $tag has no $name (run scripts/finalize-release.sh first)" >&2
    exit 1
  fi
  gh api -H "Accept: application/octet-stream" "repos/$repository/releases/assets/$asset_id" > "$work_dir/$name"
done

python3 "$repo_root/scripts/release-ready.py" --version "$version" --assets-file "$work_dir/names.txt" \
  --latest-json "$work_dir/latest.json" --sha256sums "$work_dir/SHA256SUMS" ${require_macos[@]+"${require_macos[@]}"}

# tag_name is sent on purpose: GitHub renames the tag of a draft to "untagged-..." when a
# draft is updated without it.
gh api -X PATCH "repos/$repository/releases/$release_id" \
  -f tag_name="$tag" -F draft=false -f make_latest=true --silent
echo "Published $tag: https://github.com/$repository/releases/tag/$tag"
