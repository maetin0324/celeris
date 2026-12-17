#!/usr/bin/env bash
# 変更 crate とその逆依存 crate だけの試験を走らせる（ADR 2026-10-20 full-tests-at-release-only）。
# 全体の試験（test-parallel.sh・web e2e・本物 browser/userns 試験）は release gate だけ。
#   bash scripts/dev/test-affected.sh          nextest を対象 crate に走らせ、doc test を全 crate に走らせる
#                                              （build は --workspace の features。下の「cargo の呼び方」）
#   bash scripts/dev/test-affected.sh --list   対象 crate 名を 1 行ずつ出し、web の検査が対象なら
#                                              `web: static+typecheck+unit (理由: …)`・`control-ts: typecheck+test (理由: …)`
#                                              の行を足す（何も走らせない）
# 基準は ${CELERIS_WU_BASE:-$(git merge-base HEAD main)}。差分は基準との git diff と未追跡 file。
# Cargo.lock・ルート Cargo.toml・.config/nextest.toml・rust-toolchain の変更は全 crate 扱い（stderr に警告）。
# web の静的検査（check:static script = 生成物 web/api/generated の一致と server/client 境界。e2e の parity-x と同じ 2 command）・
# 型検査（typecheck script = tsc -b）・unit 試験（e2e でない test script）は、この順で web の型に届きうる変更で走る
# （ADR 2026-10-23-test-affected-web-typecheck と付記 2026-12-16）: web/（生成物と生成 script を含む）・docs/api/（生成型の元の
# schema）・workspace 共通 file・task-api とその通常依存の crate（schema の型と event kind の元）。e2e・browser は release gate だけ。
# 生成 schema（docs/api/v1/*.schema.json・docs/protocol/*.schema.json）の変更は、その path を書く crate（一致を見る試験）も足す。
# control-ts の型検査と試験は control-ts/ と docs/api/script-host/（生成型の元の schema）の変更で走る。
# TS だけの変更（中立の agent-docs/・docs/ を除く変更がすべて control-ts/src/ の業務 TS）は、control-ts の検査を
# scripts/dev/ts-verify.sh に委ね、cargo を起動しない（ADR 2026-11-02-ts-fast-verify (5)(6)）。判定はこの script が
# 変わった path を自分で見て決め、ts-verify の記録の class が ts-only であることも確かめる。
# それ以外の control-ts/・docs/api/script-host/ の変更（Host API・検証の道具・golden）は従来の control-ts の検査に加え
# celeris-script とその逆依存の cargo の試験を走らせる。control-ts/fixtures/ の変更は fixture を書く・読む crate も足す。
# さらに `bash scripts/dev/ts-verify.sh --grade` で候補の作業ツリーを本物の runner で 10 段採点し、非 0 ならこの script も
# 非 0 で終わる（ADR 2026-11-02-ts-fast-verify 付記 grade-gate。--list では `control-ts: ts-verify-grade (理由: …)` の行）。
# runner の cache key の入力（crates/script-runtime/・crates/task-core/・Cargo.lock・ルート Cargo.toml・
# host-v1.schema.json）か検証の道具（scripts/dev/ts-verify*・script-runner-cache.sh・test-ts-verify.sh・この script）が
# 変われば scripts/dev/test-ts-verify.sh も走らせる（runner を作り直して TS の段を通す）。
# node_modules が無い・lockfile が変わったときは先に `pnpm install --offline --frozen-lockfile`。
# 対象 crate に celeris か celeris-script が入るときは、cargo の前に control-ts の source から使い捨ての dir（$TMPDIR）へ
# bundle を作り（build-bundle.mjs）、CELERIS_SCRIPT_BUNDLE_DIR と CELERIS_SCRIPT_REQUIRE_BUNDLE=1 を渡す。task の根の
# control-ts/dist は読まず、書き換えもしない（境界 ADR 2026-11-02-ts-control-layer-boundary 付記 S5-9）。作れないときは
# 理由を 1 行出して渡さない。ただし control-ts/・docs/api/script-host/・crates/script-runtime/・script の試験と support・
# daemon の script 層の変更では作れないことを失敗にする。bundle を読む試験の SKIP は CELERIS_SCRIPT_SKIP_LOG の file で
# 数えて `script bundle SKIP: N 件` を出し、bundle を作れていて N > 0 なら非 0 で終わる。
# cargo の呼び方（ADR 2026-11-10-test-target-bundles D6）: `cargo nextest run --workspace -E 'package(=<crate>) | …'` と
# `cargo test --doc --workspace`。build は release gate（test-parallel.sh）と同じ --workspace の features で行い、走らせる
# nextest の試験は対象 crate に filter で絞る。`-p` の組で build すると Cargo（resolver 2）は組の中だけで features を統合し、
# 組ごとに共有 crate の別の版を作り直す。agent-docs/progress/2026-11-10-health-v2-r5/rebuild-check.sh がこの呼び方を確かめる。
# scripts/selfdeploy/ の変更（ADR 2026-12-16-selfdeploy-tests-run-from-cargo D4）: crate の code は変わらないので crate は足さず、
# crates/*/tests/ で path scripts/selfdeploy を書く試験の binary（`cargo metadata` の test target で決める。束の dir の file は
# その束、複数の binary が取り込む支援 file はその package の全試験 binary）を nextest の filter に `binary_id(=…)` で足す。
# 1 つも見つからなければ失敗にする。--list では `selfdeploy: <binary id …> (理由: …)` の行。
# 何も対象が無ければ（docs だけ等）何もせず exit 0。
set -euo pipefail

list_only=0
case "${1:-}" in
  --list) list_only=1 ;;
  "") ;;
  *) echo "usage: test-affected.sh [--list]" >&2; exit 2 ;;
esac

root="$(git rev-parse --show-toplevel)"
cd "$root"
# Required for every check, including docs-only changes; --list remains read-only.
if [ "$list_only" -eq 0 ]; then
  bash scripts/dev/check-health.sh
fi
base="${CELERIS_WU_BASE:-$(git merge-base HEAD main)}"

changed="$(mktemp "${TMPDIR:-/tmp}/test-affected.XXXXXX")"
trap 'rm -f "$changed" "$changed.status"' EXIT
# rename は両側の path（--no-renames で削除と追加に分ける）。1 行 = "<status>\t<path>"。
{
  git diff --name-status --no-renames "$base" --
  git ls-files --others --exclude-standard | sed 's/^/A\t/'
} | sort -u -k2 >"$changed.status"
cut -f2- "$changed.status" | sort -u >"$changed"

# TS だけの変更か（ADR 2026-11-02-ts-fast-verify (1) の ts-only の path。ts-verify.sh の分類とは別にここで見る）。
ts_only=1
ts_seen=0
while IFS="$(printf '\t')" read -r st f; do
  case "$f" in
    agent-docs/*) ;;
    docs/api/*) ts_only=0 ;;
    docs/*) ;;
    control-ts/src/testing/*|control-ts/src/host.d.ts) ts_only=0 ;;
    control-ts/src/*.test.ts) if [ "$st" = D ]; then ts_only=0; else ts_seen=1; fi ;;
    control-ts/src/*.ts) ts_seen=1 ;;
    *) ts_only=0 ;;
  esac
done <"$changed.status"
[ "$ts_seen" -eq 1 ] || ts_only=0

if [ "$ts_only" -eq 1 ]; then
  ts_reason="TS だけの変更（control-ts/src の業務 TS）。cargo は走らせない"
  if [ "$list_only" -eq 1 ]; then
    printf 'control-ts: ts-verify (理由: %s)\n' "$ts_reason"
    exit 0
  fi
  echo "test-affected: control-ts の検査を scripts/dev/ts-verify.sh に委ねる（理由: $ts_reason）" >&2
  rec="$changed.ts-verify.json"
  trap 'rm -f "$changed" "$changed.status" "$rec"' EXIT
  bash scripts/dev/ts-verify.sh --record "$rec"
  # ts-verify が ts-only と判断して段を走らせたこと（「従来の経路へ」で何もせず抜けていないこと）を確かめる。
  python3 -I -c '
import json, sys
r = json.load(open(sys.argv[1]))
if r.get("class") != "ts-only" or r.get("exit") != 0 or len(r.get("stages", [])) < 2:
    sys.exit("test-affected: ts-verify の記録が ts-only の検証の通過を示さない: class=%s exit=%s" % (r.get("class"), r.get("exit")))
' "$rec"
  exit 0
fi

all=0
web_dir=0
docs_api=0
control_ts_reason=""
# 変わった path から足す crate（Host API・検証の道具・golden の変更。名前は workspace に在るものだけ使う）。
extra_crates=""
fixtures=0
# 試験が読む path（その path を書く crate を足す）。control-ts の fixture と生成 schema。
read_paths=""
selfdeploy=0
tsv_reason=""
# bundle を読む試験に届く変更（bundle を作れないことを失敗にする）。
bundle_need=""
while IFS= read -r f; do
  case "$f" in
    Cargo.lock|Cargo.toml|.config/nextest.toml|rust-toolchain|rust-toolchain.toml|tests/support/*) all=1 ;;
    web/*) web_dir=1 ;;
    docs/api/*) docs_api=1 ;;
  esac
  case "$f" in
    control-ts/*) control_ts_reason="control-ts/ の変更"; extra_crates="celeris-script" ;;
    docs/api/script-host/*) [ -n "$control_ts_reason" ] || control_ts_reason="docs/api/script-host/ の変更（生成型の元の schema）"
                            extra_crates="celeris-script" ;;
  esac
  case "$f" in control-ts/fixtures/*) fixtures=1 ;; esac
  # 生成 schema（auto_resolve の DEFAULT_GLOBS と同じ範囲）。一致を見る試験はその path を書く crate にある（付記 2026-12-16 G7）。
  case "$f" in docs/api/v1/*.schema.json|docs/protocol/*.schema.json) read_paths="$read_paths $f" ;; esac
  case "$f" in scripts/selfdeploy/*) selfdeploy=1 ;; esac
  case "$f" in
    control-ts/*|docs/api/script-host/*|crates/script-runtime/*|crates/celeris/tests/script_*|crates/celeris/tests/support/*|crates/celeris/src/daemon/script_*|scripts/dev/test-affected.sh)
      bundle_need="$f" ;;
  esac
  case "$f" in
    scripts/dev/ts-verify*|scripts/dev/script-runner-cache.sh|scripts/dev/test-ts-verify.sh|scripts/dev/test-affected.sh)
      tsv_reason="検証の道具の変更"; extra_crates="celeris-script" ;;
    crates/script-runtime/*|crates/task-core/*|Cargo.lock|Cargo.toml|docs/api/script-host/host-v1.schema.json|control-ts/fixtures/cos_digest/pass_traces.jsonl)
      [ -n "$tsv_reason" ] || tsv_reason="runner の cache key の入力の変更" ;;
  esac
done <"$changed"
[ "$fixtures" -eq 0 ] || read_paths="control-ts/fixtures/ $read_paths"
for p in $read_paths; do
  # p を書く・読む crate（crates/*/{src,examples,tests} で path p を参照する crate）の dir 名。
  fx="$(git grep -l --untracked -F "$p" -- ':(glob)crates/*/src/**' ':(glob)crates/*/examples/**' ':(glob)crates/*/tests/**' |
    cut -d/ -f2 | sort -u || true)"
  for d in $fx; do
    n="$(sed -n 's/^name *= *"\([^"]*\)".*/\1/p' "crates/$d/Cargo.toml" | head -1)"
    extra_crates="$extra_crates ${n:-$d}"
  done
done
# scripts/selfdeploy を起こす・読む試験の file（D4）。下の cargo metadata の python が試験の binary に直す。
selfdeploy_files=""
if [ "$selfdeploy" -eq 1 ]; then
  selfdeploy_files="$(git grep -l --untracked -F 'scripts/selfdeploy' -- ':(glob)crates/*/tests/**/*.rs' || true)"
fi

if [ "$all" -eq 1 ]; then
  echo "test-affected: workspace 共通 file が変わったため全 crate を対象にする" >&2
fi

# web の生成型（web/api/generated）の元の schema を書く crate。これとその通常依存（dev 依存は除く）の変更は
# web の型（Event["type"] の網羅・API の欄）を変えうる。
web_api_roots="task-api"

# 変更 file → crate（manifest dir の最長一致）→ 逆依存閉包。workspace 内の依存（dev 含む）だけを辿る。
# 出力: 対象 crate を 1 行ずつ。web の型の元になる crate が直接変わったら最後に `@api <crate…>` の 1 行。
# scripts/selfdeploy の試験の file（第 5 引数）があれば、その binary id を `@selfdeploy <id…>` の 1 行で出す。
picked="$(cargo metadata --format-version 1 --no-deps | python3 -I -c '
import json, os, sys
meta = json.load(sys.stdin)
all_crates = sys.argv[1] == "1"
api_roots = sys.argv[3].split()
root = meta["workspace_root"].rstrip("/") + "/"
pk = [p for p in meta["packages"] if p["id"] in set(meta["workspace_members"])]
names = {p["name"] for p in pk}
dirs = {}
for p in pk:
    d = p["manifest_path"].rsplit("/", 1)[0] + "/"
    dirs[p["name"]] = d[len(root):] if d.startswith(root) else d
rdeps = {n: set() for n in names}
normal = {n: set() for n in names}
for p in pk:
    for d in p["dependencies"]:
        if d["name"] in names:
            rdeps[d["name"]].add(p["name"])
            if d.get("kind") in (None, "build"):
                normal[p["name"]].add(d["name"])
direct = set()
for f in open(sys.argv[2]).read().split("\n"):
    if not f:
        continue
    best = None
    for n, d in dirs.items():
        if (f + "/").startswith(d) or f.startswith(d):
            if best is None or len(d) > len(dirs[best]):
                best = n
    if best:
        direct.add(best)
direct |= {n for n in sys.argv[4].split() if n in names}
hit = set(names) if all_crates else set(direct)
todo = list(hit)
while todo:
    n = todo.pop()
    for r in rdeps[n]:
        if r not in hit:
            hit.add(r)
            todo.append(r)
api_src = {r for r in api_roots if r in names}
todo = list(api_src)
while todo:
    n = todo.pop()
    for d in normal[n]:
        if d not in api_src:
            api_src.add(d)
            todo.append(d)
out = sorted(hit)
api_hit = sorted(direct & api_src)
if api_hit:
    out.append("@api " + " ".join(api_hit))
# 試験の file → 試験の binary id（<package>::<test target>）。target の src_path がその file か、束の main.rs と同じ dir に
# ある file ならその target。どれでもない支援 file は、その file 名を書く（#[path]・mod で取り込む）試験の file の binary
# （他の package の試験も含む）。それも無ければその package の全試験。
targets = [(p["name"], t) for p in pk for t in p["targets"] if "test" in t["kind"]]
def owners(path):
    return {n + "::" + t["name"] for n, t in targets
            if t["src_path"] == path or (t["src_path"].endswith("/main.rs") and path.startswith(t["src_path"][: -len("main.rs")]))}
test_files = [os.path.join(d, f) for n in names for d, _, fs in os.walk(root + dirs[n] + "tests") for f in fs if f.endswith(".rs")]
sd_bins = set()
for f in sys.argv[5].split():
    path = root + f
    hit = owners(path)
    if not hit:
        base = os.path.basename(path)
        for other in test_files:
            if other != path and base in open(other, encoding="utf-8", errors="replace").read():
                hit |= owners(other)
    if not hit:
        hit = {n + "::" + t["name"] for n, t in targets if path.startswith(root + dirs[n] + "tests/")}
    sd_bins |= hit
if sd_bins:
    out.append("@selfdeploy " + " ".join(sorted(sd_bins)))
print("\n".join(out))
' "$all" "$changed" "$web_api_roots" "$extra_crates" "$selfdeploy_files")"
crates="$(printf '%s\n' "$picked" | grep -v '^@' || true)"
api_hit="$(printf '%s\n' "$picked" | sed -n 's/^@api //p')"
selfdeploy_bins="$(printf '%s\n' "$picked" | sed -n 's/^@selfdeploy //p')"
if [ "$selfdeploy" -eq 1 ] && [ -z "$selfdeploy_bins" ]; then
  echo "test-affected: scripts/selfdeploy/ が変わったが、それを起こす試験（crates/*/tests/ で path scripts/selfdeploy を書く file）が無い" >&2
  exit 1
fi
selfdeploy_reason=""
[ -z "$selfdeploy_bins" ] || selfdeploy_reason="scripts/selfdeploy/ の変更。それを起こす・読む試験の binary"

# ts-only でない control-ts/・docs/api/script-host/ の変更（ts-only はこの前で ts-verify.sh に委ねて抜けている）。
# control-ts の試験・compare.mjs は候補が書き換えうるので、候補の tree を Rust の runner と cache の golden で採点する。
grade_reason=""
[ -z "$control_ts_reason" ] ||
  grade_reason="TS だけでない $(printf '%s' "$control_ts_reason" | sed 's/ の変更.*$//') の変更。候補の作業ツリーを本物の runner で採点する"

web_reason=""
add_reason() { web_reason="${web_reason:+$web_reason; }$1"; }
[ "$web_dir" -eq 0 ] || add_reason "web/ の変更"
[ "$docs_api" -eq 0 ] || add_reason "docs/api/ の変更（生成型の元の schema）"
[ -z "$api_hit" ] || add_reason "web の型の元になる crate の変更: $api_hit"
[ "$all" -eq 0 ] || add_reason "workspace 共通 file の変更"

if [ "$list_only" -eq 1 ]; then
  [ -z "$crates" ] || printf '%s\n' "$crates"
  [ -z "$web_reason" ] || printf 'web: static+typecheck+unit (理由: %s)\n' "$web_reason"
  [ -z "$control_ts_reason" ] || printf 'control-ts: typecheck+test (理由: %s)\n' "$control_ts_reason"
  [ -z "$grade_reason" ] || printf 'control-ts: ts-verify-grade (理由: %s)\n' "$grade_reason"
  [ -z "$tsv_reason" ] || printf 'ts-verify: test-ts-verify (理由: %s)\n' "$tsv_reason"
  [ -z "$selfdeploy_reason" ] || printf 'selfdeploy: %s (理由: %s)\n' "$selfdeploy_bins" "$selfdeploy_reason"
  exit 0
fi

# JS package の 1 段（install・typecheck・unit）を自分の session で走らせ、上限を超えたら止まっている process の木を
# stderr に出して失敗させる（check の timeout より先に、理由に証拠が残るように）。
# 試験は pnpm を通さず web/node_modules/.bin を PATH に足して直に走らせる（pnpm run と同じ解決）。
# daemon の決定的 check で corepack＋pnpm 経由の実行が 600 秒＋1200 秒止まり、同じ HEAD の手元では
# 10 秒で通った（原因未特定。task 01M5JAYKJ5W80FD5954CXHDNEX）。
js_step() { # package label cmd
  local pkg="$1" label="$2" cmd="$3" pid dog rc
  echo "test-affected: $pkg $label ($cmd、上限 ${web_timeout} 秒)" >&2
  # bash の background は group leader でないので setsid は fork せず pid＝session id。
  setsid sh -c "$cmd" </dev/null &
  pid=$!
  (
    sleep "$web_timeout" </dev/null >/dev/null 2>&1
    echo "test-affected: $pkg $label が ${web_timeout} 秒で終わらない。止まっている process:" >&2
    ps -o pid,ppid,etime,stat,wchan:24,args --forest -s "$pid" | cut -c1-200 >&2 || true
    kill -TERM -- "-$pid" 2>/dev/null || true
  ) &
  dog=$!
  set +e
  wait "$pid"
  rc=$?
  set -e
  pkill -P "$dog" 2>/dev/null || true
  kill "$dog" 2>/dev/null || true
  wait "$dog" 2>/dev/null || true
  [ "$rc" -eq 0 ] || echo "test-affected: $pkg $label が失敗した (exit $rc)" >&2
  return "$rc"
}

# package（cwd）の pnpm。PATH に無ければ package.json の packageManager の版を corepack で使う。
pnpm_cmd() {
  if command -v pnpm >/dev/null 2>&1; then
    echo pnpm
  else
    echo "corepack pnpm@$(python3 -I -c 'import json;print(json.load(open("package.json"))["packageManager"].split("@",1)[1])')"
  fi
}

run_js_package() { # dir（web か control-ts）
  local pkg="$1" static typecheck test pm
  static="$(python3 -I -c 'import json,sys;print(json.load(open(sys.argv[1])).get("scripts",{}).get("check:static",""))' "$pkg/package.json")"
  typecheck="$(python3 -I -c 'import json,sys;print(json.load(open(sys.argv[1])).get("scripts",{}).get("typecheck",""))' "$pkg/package.json")"
  test="$(python3 -I -c 'import json,sys;print(json.load(open(sys.argv[1])).get("scripts",{}).get("test",""))' "$pkg/package.json")"
  case "$test" in
    *e2e*|*playwright*) echo "test-affected: $pkg の test script が e2e のため unit 試験は走らせない: $test" >&2; test="" ;;
  esac
  web_timeout="${TEST_AFFECTED_WEB_TIMEOUT:-300}"
  (
    cd "$pkg"
    # 静的検査（生成物の一致・境界。node だけで動き node_modules は要らない）を最初に走らせる。古い生成物では tsc が
    # 原因でなく使う側の型の誤りを出すので、先に古い file の名前と作り直す command を出して止まる（付記 2026-12-16 G2）。
    [ -z "$static" ] || js_step "$pkg" check:static "$static"
    # worktree（WU を含む）には node_modules が無い。依存は pnpm の store（host 共有）から offline で入れる。
    # store に無い版（依存を足した直後）だけ network を許して入れ直す。lockfile 固定は release gate と同じ。
    if [ ! -f node_modules/.modules.yaml ] || grep -qx "$pkg/\(pnpm-lock.yaml\|package.json\)" "$changed"; then
      pm="$(pnpm_cmd)"
      js_step "$pkg" install "$pm install --offline --frozen-lockfile" ||
        js_step "$pkg" install "$pm install --prefer-offline --frozen-lockfile"
    fi
    export PATH="$PWD/node_modules/.bin:$PATH"
    if [ -n "$typecheck" ]; then
      js_step "$pkg" typecheck "$typecheck"
    else
      echo "test-affected: $pkg/package.json に typecheck script がない" >&2
      exit 1
    fi
    [ -z "$test" ] || js_step "$pkg" "unit 試験" "$test"
  )
}

# control-ts の source から out（使い捨ての dir）に bundle を作る（ts-verify.sh の bundle 段と同じ build-bundle.mjs）。
# 作れなければ理由を stdout に 1 行出して非 0。node_modules が無ければ offline で入れる。
build_script_bundle() { # out
  local out="$1" log
  log="$(mktemp "${TMPDIR:-/tmp}/test-affected-bundle.XXXXXX")"
  if ! command -v node >/dev/null 2>&1; then
    echo "node が無い"
    rm -f "$log"
    return 1
  fi
  if [ ! -f control-ts/node_modules/.modules.yaml ]; then
    if ! (cd control-ts && $(pnpm_cmd) install --offline --frozen-lockfile) >"$log" 2>&1; then
      echo "control-ts の pnpm install --offline が失敗した: $(tail -1 "$log")"
      rm -f "$log"
      return 1
    fi
  fi
  if ! TEST_AFFECTED_BUILD="$root/control-ts/scripts/build-bundle.mjs" TEST_AFFECTED_OUT="$out" \
    node --input-type=module -e '
      const { buildBundle } = await import(process.env.TEST_AFFECTED_BUILD);
      await buildBundle({ outDir: process.env.TEST_AFFECTED_OUT });
    ' >"$log" 2>&1; then
    echo "build-bundle.mjs が失敗した: $(tail -1 "$log")"
    rm -f "$log"
    return 1
  fi
  rm -f "$log"
}

ran=0
if [ -n "$web_reason" ]; then
  echo "test-affected: web static+typecheck+unit を走らせる（理由: $web_reason）" >&2
  run_js_package web
  ran=1
fi

if [ -n "$control_ts_reason" ]; then
  echo "test-affected: control-ts typecheck+test を走らせる（理由: $control_ts_reason）" >&2
  run_js_package control-ts
  ran=1
fi

if [ -n "$grade_reason" ]; then
  echo "test-affected: bash scripts/dev/ts-verify.sh --grade を走らせる（理由: $grade_reason）" >&2
  grec="$changed.grade.json"
  trap 'rm -f "$changed" "$changed.status" "$grec"' EXIT
  if ! bash scripts/dev/ts-verify.sh --grade --record "$grec"; then
    echo "test-affected: ts-verify.sh --grade が失敗した" >&2
    exit 1
  fi
  # 採点した（ts-only・host-api）なら 10 段すべてが exit 0 であること。rust は ts-verify が従来の経路へ回す。
  python3 -I -c '
import json, sys
r = json.load(open(sys.argv[1]))
want = "classify runner-cache install typecheck bundle unit golden safety integration activate".split()
if r.get("exit") != 0:
    sys.exit("test-affected: ts-verify --grade の記録の exit が 0 でない: %s" % r.get("exit"))
if r.get("class") in ("ts-only", "host-api") and [s.get("name") for s in r.get("stages", []) if s.get("exit") == 0] != want:
    sys.exit("test-affected: ts-verify --grade の記録が 10 段の通過を示さない: class=%s" % r.get("class"))
' "$grec"
  rm -f "$grec"
  ran=1
fi

# 本番 compare の集計・preflight の道具（境界 ADR 付記 P1-E）。cargo を使わない。
if grep -q -E '^scripts/dev/(script-compare\.py|tests/script-compare\.sh)$' "$changed"; then
  echo "test-affected: bash scripts/dev/tests/script-compare.sh を走らせる（理由: 集計の道具の変更）" >&2
  bash scripts/dev/tests/script-compare.sh
  ran=1
fi

# Project Controller の限定導入の道具（P4-G）の判定・差分の単体試験。daemon も cargo も使わない。
if grep -q -E '^scripts/dev/pc-rollout/' "$changed"; then
  echo "test-affected: python3 -I scripts/dev/pc-rollout/test_pc_rollout.py を走らせる（理由: 限定導入の道具の変更）" >&2
  python3 -I scripts/dev/pc-rollout/test_pc_rollout.py
  ran=1
fi

# 実 daemon の soak の道具（P4-F・N2）の門・集計・推移の単体試験。daemon も cargo も使わない。
if grep -q -E '^scripts/dev/daemon-soak/' "$changed"; then
  echo "test-affected: python3 -I -m unittest discover -s scripts/dev/daemon-soak を走らせる（理由: soak の道具の変更）" >&2
  python3 -I -m unittest discover -s scripts/dev/daemon-soak -p 'test_*.py'
  ran=1
fi

# 試験の後片付けと長時間の計測の pattern kill（pkill の -P 以外・killall）の lint（agent-docs/guides/testing.md）。
# git と awk だけ。lint とその自己試験が変われば自己試験（$TMPDIR の一時 repo）も走らせる。
if grep -q -E '^(scripts|crates|web)/.*\.(sh|py)$' "$changed"; then
  echo "test-affected: sh scripts/dev/check-no-pattern-kill.sh を走らせる（理由: scripts/・crates/・web/ の *.sh・*.py の変更）" >&2
  sh scripts/dev/check-no-pattern-kill.sh
  if grep -q -E '^scripts/dev/(test-)?check-no-pattern-kill\.sh$' "$changed"; then
    sh scripts/dev/test-check-no-pattern-kill.sh
  fi
  ran=1
fi

# 長時間 pilot の driver・測定の契約の判定（N1。ADR 2026-11-06-phase5-n1-pilot-measurement-contract）の単体試験。
# daemon も cargo も使わない（実 daemon の経路は scripts/dev/test-long-horizon-pilot.sh。実 daemon と cargo の build が要る
# long-horizon-pilot/test-pilot-drain.sh もそこで走る）。
# 一時 daemon の手順（pilot_daemon.py）は 2 つの driver（long-horizon-pilot と parent-eval-blind の対照 pilot）が
# 共有するので、どちらの driver の変更でも helper と両 driver の試験を走らせる。
if grep -q -E '^scripts/dev/(long-horizon-pilot|parent-eval-blind)/' "$changed"; then
  echo "test-affected: long-horizon-pilot の単体試験を走らせる（理由: pilot の driver・判定の変更）" >&2
  for t in test_driver_usage.py test_pilot_gate.py test_pilot_budget.py test_pilot_effect.py test_pilot_daemon.py test_pilot_drain.py test_pilot_route.py; do
    python3 -I -W ignore::ResourceWarning "scripts/dev/long-horizon-pilot/$t"
  done
  for t in test_driver.py test_pilot_compare.py test_pilot_score.py test_research.py; do
    python3 -I -W ignore::ResourceWarning "scripts/dev/parent-eval-blind/$t"
  done
  sh scripts/dev/long-horizon-pilot/test-git-seed.sh
  sh scripts/dev/long-horizon-pilot/test-stub-reviewer.sh
  ran=1
fi

# 実 LLM の pilot の launcher の拒否の順（承認の門が --llm-config・--cos-route の検査と cargo build より先）。daemon も
# cargo build も起こさず数秒で終わる。launcher の順の回帰は以前は test-long-horizon-pilot.sh（一時 daemon・約 1050 秒。
# test-affected も release gate も走らせない）でしか見つからなかった。
if grep -q -E '^scripts/dev/(long-horizon-pilot-llm\.sh|long-horizon-pilot/)' "$changed"; then
  echo "test-affected: bash scripts/dev/long-horizon-pilot/test-launcher-refusals.sh を走らせる（理由: 実 LLM の pilot の launcher の変更）" >&2
  bash scripts/dev/long-horizon-pilot/test-launcher-refusals.sh
  ran=1
fi

# launcher の事前の確認（ADR 2026-12-07-goal-loop-real-llm-loop 付記 pivot-fix8 D4）: 本物の daemon の LLM 0 の worker の run が
# daemon と同じ build の celerisctl で strategy check を流せないとき、試行を起こさずに終わる。launcher と同じ cargo build（4 つの
# bin）と一時 daemon を使い、10 秒ほどで終わる（build が済んでいれば）。test-launcher-refusals.sh は build より前の拒否だけを見る。
if grep -q -E '^scripts/dev/(long-horizon-pilot-llm\.sh|long-horizon-pilot/(worker_env_probe|test_worker_env_probe|pilot_daemon|stub_harness)\.py)$' "$changed"; then
  echo "test-affected: python3 -I scripts/dev/long-horizon-pilot/test_worker_env_probe.py を走らせる（理由: launcher の事前の確認の変更）" >&2
  python3 -I -W ignore::ResourceWarning scripts/dev/long-horizon-pilot/test_worker_env_probe.py
  ran=1
fi

# 試験 runner の一時領域の寿命管理（ADR 2026-11-06-test-runner-tmp-lifecycle）の回帰試験。偽 cargo と小さな git fixture だけを使い、
# 実 cargo・全体試験は走らせない。試験は fixture の中でこの script の写しを動かすので、CELERIS_RUNNER_TMP_TEST を立てて
# 再入（この検査の中でこの検査をもう一度走らせること）を防ぐ。
if [ -z "${CELERIS_RUNNER_TMP_TEST:-}" ] &&
  grep -q -E '^scripts/dev/(lib/test-tmp-lifecycle\.sh|test-affected\.sh|test-parallel\.sh|tests/test-runner-tmp-(lifecycle|repro)\.sh|testdata/runner-tmp-repro/.*)$' "$changed"; then
  echo "test-affected: bash scripts/dev/tests/test-runner-tmp-lifecycle.sh と test-runner-tmp-repro.sh を走らせる（理由: 試験 runner の一時領域の変更）" >&2
  CELERIS_RUNNER_TMP_TEST=1 bash scripts/dev/tests/test-runner-tmp-lifecycle.sh
  CELERIS_RUNNER_TMP_TEST=1 bash scripts/dev/tests/test-runner-tmp-repro.sh
  ran=1
fi

# test-affected.sh の選び方の試験（小さな git fixture と偽の cargo。実 cargo の試験は走らせない）。CELERIS_RUNNER_TMP_TEST は
# 上と同じく、fixture の中でこの script の写しを動かす試験からの再入を防ぐ。
if [ -z "${CELERIS_RUNNER_TMP_TEST:-}" ] &&
  grep -q -E '^scripts/dev/(test-affected\.sh|tests/test-affected-list\.sh)$' "$changed"; then
  echo "test-affected: sh scripts/dev/tests/test-affected-list.sh を走らせる（理由: 試験の選び方の変更）" >&2
  sh scripts/dev/tests/test-affected-list.sh
  ran=1
fi

if [ -n "$tsv_reason" ]; then
  # runner を作り直し（cargo を使う）、$TMPDIR の写しで ts-only の経路と意図的な破壊の検出を確かめる。
  echo "test-affected: bash scripts/dev/test-ts-verify.sh を走らせる（理由: $tsv_reason）" >&2
  bash scripts/dev/test-ts-verify.sh
  ran=1
fi

if [ -n "$crates$selfdeploy_bins" ]; then
  # 対象 crate だけを選ぶ nextest の filter（build の features は --workspace。上の「cargo の呼び方」）。
  # scripts/selfdeploy の試験の binary は crate と別に足す（D4）。
  filter=""
  [ -z "$crates" ] ||
  while IFS= read -r c; do filter="${filter:+$filter | }package(=$c)"; done <<<"$crates"
  for b in $selfdeploy_bins; do filter="${filter:+$filter | }binary_id(=$b)"; done
  [ -z "$crates" ] || echo "test-affected: crates: $(echo "$crates" | tr '\n' ' ')" >&2
  [ -z "$selfdeploy_bins" ] || echo "test-affected: selfdeploy の試験: $selfdeploy_bins（理由: $selfdeploy_reason）" >&2
  # 試験の一時 dir は共通 helper（lib/test-tmp-lifecycle.sh、ADR 2026-11-06-test-runner-tmp-lifecycle）が短い path の
  # root（scratch か /tmp）に作る。Unix socket の sun_path は短く、深い TMPDIR の下では credentiald・browser の IPC 試験が
  # socket を bind できない。cargo は setsid の別 session で起こし、TERM・INT・HUP は転送して子の終了後に消す（128+N で終わる）。
  # SIGKILL で残った dir は次の起動時に回収される。`changed` file は $TMPDIR の外の元の場所に置いたままで、ここで消す。
  # shellcheck source=lib/test-tmp-lifecycle.sh
  . "$root/scripts/dev/lib/test-tmp-lifecycle.sh"
  ttl_install_traps
  trap 'tr_rc=$?; set +e; rm -f "$changed" "$changed.status"; (exit "$tr_rc"); ttl_finish' EXIT
  ttl_init test-affected || { echo "test-affected: cannot create the test temporary directory" >&2; exit 2; }
  tmproot="$TTL_DIR"
  bundle_built=0
  skip_log=""
  if printf '%s\n' "$crates" | grep -qx 'celeris\|celeris-script'; then
    skip_log="$tmproot/script-skip.log"
    : >"$skip_log"
    export CELERIS_SCRIPT_SKIP_LOG="$skip_log"
    unset CELERIS_SCRIPT_BUNDLE_DIR
    bundle_out="$tmproot/script-bundle"
    if why="$(build_script_bundle "$bundle_out")"; then
      bundle_built=1
      export CELERIS_SCRIPT_BUNDLE_DIR="$bundle_out" CELERIS_SCRIPT_REQUIRE_BUNDLE=1
      echo "test-affected: control-ts の source から bundle を作った（$bundle_out）。bundle を読む試験はこれを使い、SKIP を失敗にする" >&2
    elif [ -n "$bundle_need" ]; then
      echo "test-affected: bundle を作れない（$why）。bundle を読む試験に届く変更（$bundle_need）があるので失敗にする" >&2
      exit 1
    else
      echo "test-affected: bundle を作れない（$why）。CELERIS_SCRIPT_BUNDLE_DIR を渡さない" >&2
    fi
  fi
  # ADR 2026-11-12-host-check-slots D3: host 共通の枠を取ってから nextest を始め、並列度を枠に合わせる。
  # 並列度は NEXTEST_TEST_THREADS（nextest の --test-threads の env）で渡し、nextest の行は上の「cargo の呼び方」の
  # とおりに保つ（rebuild-check.sh がこの行を照合する）。
  # shellcheck source=lib/check-slot.sh
  . "$root/scripts/dev/lib/check-slot.sh"
  check_slot_acquire "test-affected $(git rev-parse --abbrev-ref HEAD 2>/dev/null || echo HEAD)" || exit 2
  export NEXTEST_TEST_THREADS="$CHECK_SLOT_TEST_THREADS"
  # nextest・doc test には枠の lock の fd を継がせない（lib/check-slot.sh の冒頭）。close は group の間だけ効き、shell は
  # lock を持ち続ける。group の中の 2 行は「cargo の呼び方」のまま（字下げも rebuild-check.sh の照合に合わせる）。
  {
  ttl_run cargo nextest run --workspace -E "$filter"
  ttl_run cargo test --doc --workspace
  } {CHECK_SLOT_FD}>&-
  if [ -n "$skip_log" ]; then
    skips="$(grep -c . "$skip_log" || true)"
    echo "test-affected: script bundle SKIP: ${skips} 件" >&2
    if [ "$skips" -gt 0 ]; then
      sed 's/^/test-affected:   SKIP /' "$skip_log" >&2
      if [ "$bundle_built" -eq 1 ]; then
        echo "test-affected: 作った bundle で SKIP した試験がある" >&2
        exit 1
      fi
    fi
  fi
  ran=1
fi

[ "$ran" -eq 1 ] || echo "test-affected: 試験対象の変更なし（docs のみ等）" >&2
exit 0
