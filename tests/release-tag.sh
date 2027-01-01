#!/usr/bin/env bash
# Run the actual publish step against fake files and a local stand-in for gh.
set -euo pipefail
unset GH_TOKEN GITHUB_TOKEN
export GITHUB_REPOSITORY=offline/fixture GITHUB_REF_NAME=v1.2.3 SOURCE_COMMIT=original
mkdir -p .agent-work/tmp/fix-release-tag
work=$(mktemp -d .agent-work/tmp/fix-release-tag/test-XXXXXXXX)
awk '
  /^  publish:$/ { publish = 1 }
  publish && /^        run: \|$/ { body = 1; next }
  body && /^          / { sub(/^          /, ""); print; next }
  body { exit }
' .github/workflows/release.yml > "$work/publish.sh"
[[ -s "$work/publish.sh" ]]
cd "$work"
files=(JLink.exe JLink-1.2.3-x64-Setup.exe RELEASE-NOTES.md)
for file in "${files[@]}"; do printf 'fixture\n' > "$file"; done
sha256sum --binary "${files[@]}" | sed 's/ \*/  /' > SHA256SUMS.txt

gh() {
  case "$1" in
    api)
      if [[ "$2" != "repos/offline/fixture/commits/refs/tags/v1.2.3" ]]; then
        echo "Expected the full refs/tags/ commit lookup" >&2
        return 1
      fi
      [[ "$scenario" != missing ]] || return 1
      if [[ "$scenario" == moved ]]; then echo other; else echo original; fi
      ;;
    release)
      printf '%s\n' "$@" > "$scenario.args"
      ;;
    *) return 1 ;;
  esac
}

for scenario in valid moved missing tampered; do
  if [[ "$scenario" == tampered ]]; then echo changed >> RELEASE-NOTES.md; fi
  set +e
  ( source ./publish.sh ) > "$scenario.log" 2>&1
  result=$?
  set -e
  if [[ "$scenario" == valid ]]; then
    if [[ $result != 0 ]]; then cat "$scenario.log" >&2; exit 1; fi
    for arg in create v1.2.3 --verify-tag --prerelease --latest=false; do
      grep -Fxq -- "$arg" valid.args
    done
  else
    if [[ $result == 0 || -e "$scenario.args" ]]; then
      echo "Publish should have stopped for $scenario" >&2
      exit 1
    fi
  fi
  echo "PASS: $scenario"
done
