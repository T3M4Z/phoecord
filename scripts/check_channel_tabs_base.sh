#!/usr/bin/env bash
set -euo pipefail

version=1.6.28
release=38fe0931f63bb1234258343a84d57676e59c8da6

if ! git merge-base --is-ancestor "$release" HEAD; then
    printf '::error::The branch must include upstream PhoeCord v%s (%s). Check out the full branch history before packaging.\n' "$version" "$release"
    exit 1
fi

workspace_version=$(awk '
    { sub(/\r$/, "") }
    /^\[/ { workspace = ($0 == "[workspace.package]") }
    workspace && /^version = "/ { split($0, fields, "\""); print fields[2]; exit }
' Cargo.toml)
if [[ "$workspace_version" != "$version" ]]; then
    printf '::error::Expected workspace version %s for the pinned ChannelTabs build, found %s.\n' "$version" "${workspace_version:-<missing>}"
    exit 1
fi

printf 'Based on upstream PhoeCord v%s (%s).\n' "$version" "$release"
