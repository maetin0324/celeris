#!/usr/bin/env bash
# ADR 2026-11-11-cos-skill-sync D2: release.sh bundles the CoS skills of cos-skills.txt, and
# sync-skills.sh replaces the KB's skills/<name>/ with them and commits only those paths — the pages
# curation wrote (committed, modified or staged) stay as they were. 付記 A1: a skill dir that cannot be
# removed (NFS .nfs* files) or a failed swap never leaves a skill dir empty or missing, and the work dirs
# stay out of the commit. Run by crates/celeris/tests/cos_skill_sync.rs.
set -euo pipefail
REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
T="$(mktemp -d "${TMPDIR:-/tmp}/sync-skills.XXXXXX")"
trap 'rm -rf "$T"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }
g() { git -C "$T/kb" -c user.name=t -c user.email=t@t "$@"; }

# release.sh's bundle step
( SD_LOG_FILE=/dev/null; . "$REPO/scripts/selfdeploy/lib.sh"; sd_bundle_cos_skills "$REPO" "$T/rel" ) || fail "bundle"
for name in cos-operator cos-inbox-triage; do
  diff -r "$REPO/config/skills/$name" "$T/rel/skills/$name" || fail "bundle of $name differs"
done
[ ! -e "$T/rel/skills/ui-ux-quality-gate" ] || fail "a non-CoS skill was bundled"

# a KB with an old triage skill, a stale file, and curation's pages
mkdir -p "$T/kb/skills/cos-inbox-triage" "$T/kb/skills/cos-operator" "$T/kb/skills/yomiyasu" "$T/kb/projects"
g init -q
printf -- '---\nname: cos-inbox-triage\nmetadata:\n  version: "10"\n---\n' >"$T/kb/skills/cos-inbox-triage/SKILL.md"
echo stale >"$T/kb/skills/cos-operator/stale.md"
echo keep >"$T/kb/skills/yomiyasu/SKILL.md"
echo page >"$T/kb/projects/page.md"
g add -A && g commit -qm seed
echo "curation edit" >>"$T/kb/projects/page.md"
echo new >"$T/kb/projects/new.md" && g add projects/new.md
before="$(g rev-parse HEAD)"

bash "$REPO/scripts/selfdeploy/sync-skills.sh" "$T/rel" "$T/kb" || fail "sync exit $?"
for name in cos-operator cos-inbox-triage; do
  diff -r "$REPO/config/skills/$name" "$T/kb/skills/$name" || fail "KB $name differs from the repo"
done
[ "$(g rev-list --count "$before"..HEAD)" = 1 ] || fail "expected one commit"
changed="$(g show --name-only --format= HEAD)"
printf '%s\n' "$changed" | grep -qv '^skills/cos-' && fail "the commit touched other paths: $changed"
printf '%s\n' "$changed" | grep -q '^skills/cos-operator/stale.md$' || fail "stale.md was not removed"
[ "$(cat "$T/kb/projects/page.md")" = "$(printf 'page\ncuration edit')" ] || fail "curation's page changed"
[ "$(cat "$T/kb/skills/yomiyasu/SKILL.md")" = keep ] || fail "another skill changed"
g diff --cached --name-only | grep -qx projects/new.md || fail "curation's staged page was not left staged"
[ -z "$(g status --porcelain -- skills)" ] || fail "skills/ is not clean after the sync"

# a second sync of the same release adds no commit
bash "$REPO/scripts/selfdeploy/sync-skills.sh" "$T/rel" "$T/kb" >/dev/null || fail "second sync"
[ "$(g rev-list --count "$before"..HEAD)" = 1 ] || fail "second sync committed again"

# promote/rollback find the KB from `[knowledge] root` of the config; an unreadable config fails
# (exit 4 of promote.sh) instead of syncing a guessed default KB.
mkdir -p "$T/cfg"
printf '[knowledge]\nroot = "kb-here"\n' >"$T/cfg/rel.toml"
printf '[cos]\nenabled = true\n' >"$T/cfg/nokey.toml"
printf '[knowledge\nroot = "x"\n' >"$T/cfg/bad.toml"
root_of() ( unset SD_KNOWLEDGE_ROOT; SD_LOG_FILE=/dev/null; . "$REPO/scripts/selfdeploy/lib.sh"; SD_CONFIG="$1"; sd_knowledge_root )
[ "$(root_of "$T/cfg/rel.toml")" = "$T/cfg/kb-here" ] || fail "relative [knowledge] root"
[ "$(HOME="$T/home" root_of "$T/cfg/nokey.toml")" = "$T/home/.local/share/celeris/knowledge" ] || fail "default root"
if root_of "$T/cfg/bad.toml" >/dev/null 2>&1; then fail "an unreadable config resolved a KB root"; fi
head="$(g rev-parse HEAD)"
if ( unset SD_KNOWLEDGE_ROOT; SD_LOG_FILE=/dev/null; . "$REPO/scripts/selfdeploy/lib.sh"; SD_CONFIG="$T/cfg/bad.toml"; sd_sync_cos_skills "$T/rel" ); then
  fail "sd_sync_cos_skills succeeded with an unreadable config"
fi
[ "$(g rev-parse HEAD)" = "$head" ] || fail "the KB changed although the config was unreadable"

# ADR 2026-11-11-cos-skill-sync 付記 A1: an NFS client keeps a file that was removed while open as
# .nfsXXXX, so `rm -rf <skill dir>` fails with "Directory not empty" (2026-12-15). The fake rm on PATH
# keeps every .nfs* file the same way. The sync must still put the new skill in place and commit, and
# the leftovers must stay out of the commit until a later sync can remove them.
FAKE="$T/fake-nfs"
mkdir -p "$FAKE"
cat >"$FAKE/rm" <<'SH'
#!/usr/bin/env bash
# rm as on NFS with silly-renamed files: .nfs* cannot be removed, so the dirs holding them stay.
rc=0
for p in "$@"; do
  case "$p" in -*) continue ;; esac
  [ -e "$p" ] || [ -L "$p" ] || continue
  find "$p" -depth ! -type d ! -name '.nfs*' -delete
  find "$p" -depth -type d -empty -delete
  if [ -e "$p" ]; then echo "rm: cannot remove '$p': Directory not empty" >&2; rc=1; fi
done
exit "$rc"
SH
chmod +x "$FAKE/rm"
echo old >"$T/kb/skills/cos-operator/old.md"
g add -A skills && g commit -qm "an older cos-operator"
: >"$T/kb/skills/cos-operator/.nfs0000000000000001"
before="$(g rev-parse HEAD)"
if ! out="$(PATH="$FAKE:$PATH" bash "$REPO/scripts/selfdeploy/sync-skills.sh" "$T/rel" "$T/kb" 2>&1)"; then
  fail "sync exited non-zero while the old dir could not be removed (cos-operator holds: $(ls -A "$T/kb/skills/cos-operator" | tr '\n' ' '))
$out"
fi
for name in cos-operator cos-inbox-triage; do
  diff -r "$REPO/config/skills/$name" "$T/kb/skills/$name" || fail "KB $name differs from the release after the NFS sync"
done
[ "$(g rev-list --count "$before"..HEAD)" = 1 ] || fail "the NFS sync did not commit"
changed="$(g show --name-only --format= HEAD)"
printf '%s\n' "$changed" | grep -qx 'skills/cos-operator/old.md' || fail "old.md was not removed by the NFS sync: $changed"
printf '%s\n' "$changed" | grep -qv '^skills/cos-' && fail "the NFS sync committed other paths: $changed"
[ -z "$(g ls-files -- 'skills/.*')" ] || fail "a work dir of the sync is tracked: $(g ls-files -- 'skills/.*')"
find "$T/kb/skills/.sync" -name '.nfs*' | grep -q . || fail "the fake NFS leftovers vanished (the test did not hold them)"
# Still undeletable, plus the staging dir an earlier (pre-fix) sync left on 2026-12-15: a second sync
# succeeds, commits nothing and moves the pre-fix leftover out of the way.
mkdir -p "$T/kb/skills/.cos-operator.sync-tmp" && : >"$T/kb/skills/.cos-operator.sync-tmp/.nfs0000000000000002"
PATH="$FAKE:$PATH" bash "$REPO/scripts/selfdeploy/sync-skills.sh" "$T/rel" "$T/kb" >/dev/null 2>&1 || fail "second NFS sync"
[ "$(g rev-list --count "$before"..HEAD)" = 1 ] || fail "the second NFS sync committed"
[ ! -e "$T/kb/skills/.cos-operator.sync-tmp" ] || fail "the pre-fix .cos-operator.sync-tmp was left in skills/"
[ -z "$(g status --porcelain --untracked-files=all -- skills | grep -v '^?? skills/\.sync/')" ] || fail "skills/ is not clean: $(g status --porcelain -- skills)"
# The client closed the files: the next sync removes every leftover.
find "$T/kb/skills/.sync" -name '.nfs*' -delete
bash "$REPO/scripts/selfdeploy/sync-skills.sh" "$T/rel" "$T/kb" >/dev/null || fail "sync after the files were closed"
[ -z "$(ls -A "$T/kb/skills/.sync" 2>/dev/null)" ] || fail "leftovers stayed: $(ls -A "$T/kb/skills/.sync")"

# 付記 A1: a failure while swapping (the second rename) puts the old dir back, so the skill dir is
# never left empty or missing, and running the sync again makes the KB fit.
FAIL="$T/fake-mv"
mkdir -p "$FAIL"
cat >"$FAIL/mv" <<'SH'
#!/usr/bin/env bash
case "${@: -2:1}" in */new/cos-operator) echo "mv: injected failure" >&2; exit 1 ;; esac
exec mv "$@"
SH
sed -i "s|^exec mv |exec $(command -v mv) |" "$FAIL/mv"
chmod +x "$FAIL/mv"
echo older >>"$T/kb/skills/cos-operator/SKILL.md"
g add -A skills && g commit -qm "an older SKILL.md"
cp -R "$T/kb/skills/cos-operator" "$T/old-operator"
before="$(g rev-parse HEAD)"
if PATH="$FAIL:$PATH" bash "$REPO/scripts/selfdeploy/sync-skills.sh" "$T/rel" "$T/kb" >/dev/null 2>&1; then
  fail "the sync succeeded although the swap failed"
fi
diff -r "$T/old-operator" "$T/kb/skills/cos-operator" || fail "a failed swap did not leave the old cos-operator in place"
[ "$(g rev-parse HEAD)" = "$before" ] || fail "a failed swap committed"
bash "$REPO/scripts/selfdeploy/sync-skills.sh" "$T/rel" "$T/kb" >/dev/null || fail "sync after a failed swap"
diff -r "$REPO/config/skills/cos-operator" "$T/kb/skills/cos-operator" || fail "running again did not make the KB fit"

# 付記 A1: sd_sync_cos_skills runs the sync again after a failure (here: the first swap fails once).
echo oldest >>"$T/kb/skills/cos-operator/SKILL.md"
cat >"$FAIL/mv" <<SH
#!/usr/bin/env bash
case "\${@: -2:1}" in */new/cos-operator)
  if [ ! -e "$T/mv-failed-once" ]; then : >"$T/mv-failed-once"; echo "mv: injected failure" >&2; exit 1; fi ;;
esac
exec $(command -v mv) "\$@"
SH
chmod +x "$FAIL/mv"
( SD_KNOWLEDGE_ROOT="$T/kb"; SD_SYNC_SKILLS_RETRY_SECS=0; SD_LOG_FILE="$T/sync.log"; PATH="$FAIL:$PATH"
  . "$REPO/scripts/selfdeploy/lib.sh"; sd_sync_cos_skills "$T/rel" 2>/dev/null ) || fail "sd_sync_cos_skills did not retry: $(cat "$T/sync.log")"
[ -e "$T/mv-failed-once" ] || fail "the injected failure did not happen"
diff -r "$REPO/config/skills/cos-operator" "$T/kb/skills/cos-operator" || fail "the retried sync did not make the KB fit"
echo "sync_skills: ok"
