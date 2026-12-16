#!/usr/bin/env bash
# scripts/selfdeploy/sync-skills.sh <release dir> <knowledge root> — ADR 2026-11-11-cos-skill-sync D2.
#
# The repo is the source of the CoS skills; the KB is where they are deployed. Each
# `<release>/skills/<name>/` (release.sh bundles the names of cos-skills.txt) replaces the KB's
# `skills/<name>/` as a whole (files the release lacks are removed). When the KB is a git work tree,
# only those paths are committed (`git commit --only`), so nothing else in the KB — pages curation
# wrote, its uncommitted changes, other skills — is touched. Exit 0 also when nothing changed.
#
# 付記 A1 (2026-12-16): a skill dir that exists is never removed or renamed away, because on NFS a file
# removed while open stays as .nfsXXXX and `rm -rf <dir>` fails with "Directory not empty"; and a swap of
# two dirs cannot be atomic, so a kill between the renames would leave the dir missing. Instead the new
# files are copied under `skills/.sync/run.<stamp>/new/` and renamed one by one over the files of
# `skills/<name>/` (each rename is atomic); files the release lacks are removed last. At any kill the dir
# holds old and new files, never nothing; running again makes it fit. Leftovers under `skills/.sync/` are
# removed at the start of the next sync; one that cannot be removed yet is not a failure. `.sync` is no
# valid skill name, so it is never listed or mounted, and the commit takes `skills/<name>` only, without
# `.nfs*`.
set -euo pipefail
[ "$#" -eq 2 ] || { echo "usage: sync-skills.sh <release dir> <knowledge root>" >&2; exit 2; }
REL="$1"
KB="$2"
SRC="$REL/skills"
# A release built before ADR 2026-11-11-cos-skill-sync (e.g. the target of a rollback) has no
# bundle: the KB is left as it is, and the claim gate (D3) holds CoS runs if its skills do not fit.
if [ ! -d "$SRC" ]; then
  echo "sync-skills: $SRC is missing (release built before the CoS skill bundle); the KB is left as it is"
  exit 0
fi
SKILLS="$KB/skills"
WORK="$SKILLS/.sync"
mkdir -p "$WORK"
# Leftovers of earlier syncs: this script's work dirs and the staging dirs of the pre-付記 script.
for old in "$WORK"/* "$SKILLS"/.*.sync-tmp; do
  [ -e "$old" ] || continue
  rm -rf "$old" 2>/dev/null && continue
  case "$old" in
    "$WORK"/*) ;;
    *) mv "$old" "$WORK/legacy.$(basename "$old").$$" ;;
  esac
  echo "sync-skills: could not remove $old yet (open files on NFS?); a later sync removes it"
done
RUN="$WORK/run.$(date -u +%Y%m%dT%H%M%SZ).$$"
mkdir -p "$RUN/new"
names=()
for dir in "$SRC"/*/; do
  name="$(basename "$dir")"
  cp -R "$dir" "$RUN/new/$name"
  names+=("$name")
done
[ "${#names[@]}" -gt 0 ] || { echo "sync-skills: no skill under $SRC" >&2; exit 1; }
paths=()
for name in "${names[@]}"; do
  if [ ! -e "$SKILLS/$name" ]; then
    mv "$RUN/new/$name" "$SKILLS/$name"
  else
    while IFS= read -r -d '' f; do
      mkdir -p "$SKILLS/$name/$(dirname "$f")"
      mv -f "$RUN/new/$name/$f" "$SKILLS/$name/$f"
    done < <(cd "$RUN/new/$name" && find . \( -type f -o -type l \) -print0)
    # Files the release lacks go last; a file that cannot be removed (.nfs*) is left, not a failure.
    while IFS= read -r -d '' f; do
      if [ ! -e "$SRC/$name/$f" ] && [ ! -L "$SRC/$name/$f" ]; then rm -f "$SKILLS/$name/$f" || true; fi
    done < <(cd "$SKILLS/$name" && find . \( -type f -o -type l \) ! -name '.nfs*' -print0)
    find "$SKILLS/$name" -mindepth 1 -depth -type d -empty -delete 2>/dev/null || true
  fi
  paths+=("skills/$name")
  echo "sync-skills: $name -> $SKILLS/$name"
done
rm -rf "$RUN" 2>/dev/null || echo "sync-skills: could not remove $RUN yet (open files on NFS?); a later sync removes it"
if ! git -C "$KB" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  echo "sync-skills: $KB is not a git work tree; copied without a commit"
  exit 0
fi
git -C "$KB" add -A -- "${paths[@]}" ":(exclude,glob)**/.nfs*"
if git -C "$KB" diff --cached --quiet -- "${paths[@]}"; then
  echo "sync-skills: the KB already had these skills; no commit"
  exit 0
fi
git -C "$KB" -c user.name="${SD_KB_GIT_NAME:-celeris selfdeploy}" -c user.email="${SD_KB_GIT_EMAIL:-selfdeploy@celeris.invalid}" \
  commit --quiet --only -m "selfdeploy: sync CoS skills from release $(basename "$REL")" -- "${paths[@]}"
echo "sync-skills: committed $(git -C "$KB" rev-parse --short HEAD)"
