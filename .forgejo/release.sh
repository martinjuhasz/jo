#!/bin/sh
# Tags a patch version if dependency updates were merged since the last release. Run by workflows/release.yml.
# RELEASE_DRY=1 stops before the push and skips the check of the pipeline.
set -eu

name=jo
# What ends up in the image. Changes elsewhere need no release.
shipped="src web Cargo.toml Cargo.lock Dockerfile"

last=$(git describe --tags --abbrev=0 --match 'v*')
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)
if [ "v$version" != "$last" ]; then
  echo "Cargo.toml says $version, the last tag is $last: somebody is preparing a release."
  exit 0
fi

# shellcheck disable=SC2086
if git diff --quiet "$last" HEAD -- $shipped; then
  echo "Nothing to release since $last."
  exit 0
fi

# shellcheck disable=SC2086
people=$(git log --format='%an: %s' "$last..HEAD" -- $shipped | grep -v '^Renovate Bot: ' || true)
if [ -n "$people" ] && [ "${GITHUB_EVENT_NAME:-}" != workflow_dispatch ]; then
  echo "Changes by people are waiting for a manual release, the dependency updates wait with them:"
  echo "$people"
  exit 0
fi

if [ -z "${RELEASE_DRY:-}" ]; then
  state=$(curl -fsS -H "Authorization: token $TOKEN" \
    "$GITHUB_SERVER_URL/api/v1/repos/$GITHUB_REPOSITORY/commits/$(git rev-parse HEAD)/status" | jq -r .state)
  case "$state" in
    success) ;;
    pending | "") echo "The pipeline of main has not finished, next try tomorrow."; exit 0 ;;
    *) echo "The pipeline of main is not green ($state)." >&2; exit 1 ;;
  esac
fi

next="${version%.*}.$((${version##*.} + 1))"
sed -i "1,/^version = /s/^version = \"$version\"\$/version = \"$next\"/" Cargo.toml
sed -i "/^name = \"$name\"\$/{n;s/^version = \"$version\"\$/version = \"$next\"/}" Cargo.lock
# Without the number of the pull request: on GitHub it would link to something else.
# shellcheck disable=SC2086
notes=$(git log --reverse --format='- %s' "$last..HEAD" -- $shipped | sed 's/ (#[0-9]*)$//')
{
  printf '# Changelog\n\n## %s\n\n%s\n\n' "$next" "$notes"
  tail -n +3 CHANGELOG.md
} > CHANGELOG.new
mv CHANGELOG.new CHANGELOG.md

grep -qx "version = \"$next\"" Cargo.toml
grep -A1 "^name = \"$name\"\$" Cargo.lock | grep -qx "version = \"$next\""
git diff
[ -z "${RELEASE_DRY:-}" ] || exit 0

git config user.name forgejo-actions
git config user.email noreply@forgejo.org
git commit -qam "v$next: dependency updates"
git tag "v$next"
git push --atomic origin HEAD:main "v$next"
echo "Released v$next."
