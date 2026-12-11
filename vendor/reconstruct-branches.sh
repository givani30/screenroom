#!/usr/bin/env bash
# Rebuild the vendor/<fork> orphan branches from pristine upstream sources.
#
# Each vendor/<fork> branch is: one pristine upstream snapshot commit (tagged
# vendor-base/<crate>/<version>) followed by one commit per carried patch.
# The branch tip must always be byte-identical to the vendor/<fork> directory
# checked out on the main branch. The branches are derived state — this script
# (plus the pinned upstream sources) reproduces them from scratch.
#
# Prerequisites:
#   - cargo registry cache containing the pinned .crate versions (verified
#     against the crates.io checksum by cargo), or edit the sources below.
#   - a clone of itsbalamurali/gpui-mobile for the gpui-mobile base.
#
# Usage: ./reconstruct-branches.sh [path/to/gpui-mobile-clone]
set -euo pipefail
REPO=$(git rev-parse --show-toplevel)
cd "$REPO"
GM_UPSTREAM=${1:-/tmp/gpui-mobile-upstream}
REG=$(ls -d ~/.cargo/registry/src/index.crates.io-*/ | head -1)

# Fork config: dir | base tag | pristine source function | replay commits (old->new)
declare -A BASE_TAG=(
  [gpui-pre-wgpu]="vendor-base/gpui-pre-wgpu/0.3.12"
  [gpui-mobile]="vendor-base/gpui-mobile/5f6afdb"
  [accesskit-android]="vendor-base/accesskit-android/0.7.5"
)
declare -A COMMITS=(
  [gpui-pre-wgpu]="b6bbced 6570b0e a96196f 8b5b2e3 e35cea5 07c4ab6 e001cf9 ea37213 a2f81bb 566d5f3 d8d64da aa91189"
  [gpui-mobile]="741a69a a96196f 60ec5a5 dbb518f ea37213 ed625c4 566d5f3 81eed65 b819701"
  [accesskit-android]="653a54c"
)

pristine_gpui-pre-wgpu() {  # $1 = target dir
  rsync -a --exclude .cargo-ok "${REG}gpui-pre-wgpu-0.3.12"/ "$1"/
}
pristine_gpui-mobile() {    # $1 = target dir (crate subtree of upstream rev)
  (cd "$GM_UPSTREAM" && git archive 5f6afdb570ac2d14f239c8b1e81e483392e9afdd \
     Cargo.toml LICENSE-APACHE README.md src) | tar -x -C "$1"
}
pristine_accesskit-android() {
  rsync -a --exclude .cargo-ok "${REG}accesskit_android-0.7.5"/ "$1"/
}
declare -A BASE_MSG=(
  [gpui-pre-wgpu]="gpui-pre-wgpu 0.3.12 pristine upstream

Byte-identical copy of the crates.io package gpui-pre-wgpu 0.3.12
(registry copy, cargo-checksum-verified), i.e. zed@d2a4fb6's gpui_wgpu
crate as published by the gpui-pre snapshot project.
Vendoring patches follow, one commit per patch."
  [gpui-mobile]="gpui-mobile pristine upstream 5f6afdb

Crate subtree (Cargo.toml, LICENSE-APACHE, README.md, src/) of
itsbalamurali/gpui-mobile at 5f6afdb570ac2d14f239c8b1e81e483392e9afdd,
as the vendored README records. Vendoring patches follow, one commit
per patch."
  [accesskit-android]="accesskit_android 0.7.5 pristine upstream

Byte-identical copy of the crates.io package accesskit_android 0.7.5
(registry copy, cargo-checksum-verified), published by the AccessKit
project with the Delegate Java source precompiled to classes.dex.
Vendoring patches follow, one commit per patch."
)

for FORK in gpui-pre-wgpu gpui-mobile accesskit-android; do
  WT=/tmp/wt-$FORK
  rm -rf "$WT" /tmp/snap-$FORK
  git worktree prune
  git branch -D "vendor/$FORK" 2>/dev/null || true
  git worktree add --orphan -b "vendor/$FORK" "$WT"
  "pristine_$FORK" "$WT"
  cd "$WT"
  git add -A
  GIT_AUTHOR_DATE="2026-12-06T00:00:00+01:00" GIT_COMMITTER_DATE="2026-12-06T00:00:00+01:00" \
    git commit -q -m "${BASE_MSG[$FORK]}"
  git tag -f "${BASE_TAG[$FORK]}"
  cd "$REPO"
  for C in ${COMMITS[$FORK]}; do
    SUBJ=$(git log -1 --format=%s "$C")
    DATE=$(git log -1 --format=%aD "$C")
    rm -rf /tmp/snap-$FORK && mkdir -p /tmp/snap-$FORK
    git archive "$C" "vendor/$FORK" | tar -x --strip-components=2 -C /tmp/snap-$FORK
    rsync -a --delete --exclude .git /tmp/snap-$FORK/ "$WT"/
    cd "$WT"
    git add -A
    GIT_AUTHOR_DATE="$DATE" GIT_COMMITTER_DATE="$DATE" \
      git commit -q -m "$FORK: $SUBJ (screenroom $C)

Replay of the change screenroom@$C made to vendor/$FORK."
    cd "$REPO"
  done
  if git diff --quiet "refs/heads/vendor/$FORK" "HEAD:vendor/$FORK"; then
    echo "OK  vendor/$FORK tip == HEAD:vendor/$FORK"
  else
    echo "FAIL vendor/$FORK tip != HEAD:vendor/$FORK"; exit 1
  fi
done
