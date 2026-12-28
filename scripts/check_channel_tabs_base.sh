#!/usr/bin/env bash
set -euo pipefail

retry() {
    local attempt output
    for attempt in 1 2 3; do
        if output=$("$@"); then
            if [[ -n "$output" ]]; then
                printf '%s\n' "$output"
            fi
            return 0
        fi
        if (( attempt < 3 )); then
            sleep "$attempt"
        fi
    done
    return 1
}

tag=$(retry gh api repos/Nanda070/phoecord/releases/latest --jq .tag_name)
if [[ ! "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    printf '::error::Unexpected upstream PhoeCord release tag %s.\n' "$tag"
    exit 1
fi

retry git fetch --no-tags https://github.com/Nanda070/phoecord.git "refs/tags/$tag"
release=$(git rev-parse 'FETCH_HEAD^{commit}')
if ! git merge-base --is-ancestor "$release" HEAD; then
    printf '::error::Update this branch to upstream PhoeCord %s (%s) before packaging.\n' "$tag" "$release"
    exit 1
fi

printf 'Based on upstream PhoeCord %s (%s).\n' "$tag" "$release"
