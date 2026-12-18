#!/bin/sh
# scripts/dev/test-affected.sh --list を小さな git fixture（最小 cargo workspace）で確かめる。
# 確かめること: (a) 変更 crate+逆依存 crate、(b) workspace 共通 file で全 crate + 警告、
# (c) web のみ・docs のみは crate を出さない、(d) 統合時の基準が空 diff にならない、
# (e) web の型検査の選択（ADR 2026-10-23-test-affected-web-typecheck）: task-api とその通常依存（event kind の
# task-core）・docs/api・web/ の変更で選ばれ、無関係な crate・task-api の dev 依存だけでは選ばれない、
# (f) 実行時: node_modules が無ければ pnpm install、型検査が落ちたら test-affected.sh も落ちる（cargo より先）。
# (g) TS だけの変更（ADR 2026-11-02-ts-fast-verify (5)(6)）: control-ts の検査を ts-verify.sh に委ね、cargo を起動しない
# （cargo を失敗させる偽の cargo を PATH の先頭に置く）。Host API・検証の道具・golden・Rust の変更では cargo 側
# （celeris-script と逆依存・fixture の crate）を選び、runner の cache key の入力の変更では test-ts-verify も選ぶ。
# (h) scripts/selfdeploy/ の変更（ADR 2026-12-16-selfdeploy-tests-run-from-cargo D4）: crate は足さず、path scripts/selfdeploy を
# 書く試験の binary（単独の target・束・支援 file を #[path] で取り込む target）を選ぶ。文書だけ（docs/ops/selfdeploy.md）の
# 変更では選ばない。実行では nextest の filter が binary_id(=…) になり、nextest が落ちれば test-affected.sh も落ちる
# （偽の cargo。cargo metadata だけ本物）。起こす試験が 1 つも無ければ失敗。
# (i) 生成物の作り直し漏れ（ADR 2026-10-23-test-affected-web-typecheck 付記 2026-12-16。task 01M9XHZM5SNR の再現）: fixture に本物の
# web/scripts/gen-types.mjs・check-boundaries.mjs と本物の web/package.json の check:static を写し、docs/api/v1 の schema の説明文だけを
# 変えて web/api/generated を作り直さないと test-affected.sh が非 0 で終わり、古い file の名前と作り直す command を出し、install・
# typecheck・cargo へ進まない。作り直すと exit 0 に戻る。web/api/generated・docs/api/v1・生成 script の変更（control-ts/src の TS と
# 混ぜた変更を含む）で web の段が選ばれる。web に関係しない変更で選ばれないことは (c)(e)(g) が見る。
# (j) 生成 schema（docs/protocol/*.schema.json）だけの変更で、その path を書く crate（一致を見る試験）と逆依存を選ぶ。
# cargo の試験は走らせない（--list と、web の偽 toolchain・docs のみの実行）。
# 必須の health gate（scripts/dev/check-health.sh）は fixture に最小版を置き、test-affected.sh が
# 実行時に必ず呼ぶこと（--list では呼ばないこと）を記録 file で確かめる。本物の gate は repo 自身の
# test-affected.sh 実行で走る。
set -eu

here="$(cd "$(dirname "$0")/../../.." && pwd)"
work="$(mktemp -d "${TMPDIR:-/tmp}/test-affected-list.XXXXXX")"
mark="$(mktemp -d "${TMPDIR:-/tmp}/test-affected-mark.XXXXXX")/health"
trap 'rm -rf "$work" "$(dirname "$mark")"' EXIT
export HEALTH_MARK="$mark"
cd "$work"
git init -q -b main .
git config user.email t@example.com
git config user.name t
d=docs
api="$d/api"  # 生成型の元の schema の置き場（doc-links の検査が実在の path と見なさないよう変数で組む）
mkdir -p crates/a/src crates/b/src crates/c/src crates/task-core/src crates/task-api/src crates/script-runtime/src web "$d"/api "$d"
printf '[workspace]\nmembers = ["crates/a", "crates/b", "crates/c", "crates/task-core", "crates/task-api", "crates/script-runtime"]\nresolver = "2"\n' >Cargo.toml
mk() { # dir [dep] [package name]
  printf '[package]\nname = "%s"\nversion = "0.1.0"\nedition = "2021"\n\n[dependencies]\n' "${3:-$1}" >"crates/$1/Cargo.toml"
  [ -z "${2:-}" ] || printf '%s = { path = "../%s" }\n' "$2" "$2" >>"crates/$1/Cargo.toml"
  echo "" >"crates/$1/src/lib.rs"
}
mk a
mk b a
mk c
mk task-core
mk task-api task-core
mk script-runtime "" celeris-script
# fixture を読む crate（a の試験が control-ts/fixtures/ を参照する）。
mkdir -p crates/a/tests control-ts/src/domains control-ts/fixtures/x control-ts/scripts
printf '// reads control-ts/fixtures/x/cases.jsonl\n' >crates/a/tests/fx.rs
# (h) の試験: a の単独の target、c の束（main.rs と同じ dir の file）、b の支援 file（#[path] で取り込む target だけが選ばれる）。
sd=scripts/selfdeploy
mkdir -p crates/c/tests/suite crates/b/tests/support "$sd" docs/ops
printf '// runs %s/tests/x.sh\n' "$sd" >crates/a/tests/sd.rs
printf 'mod m;\n' >crates/c/tests/suite/main.rs
printf '// runs %s/tests/y.sh\n' "$sd" >crates/c/tests/suite/m.rs
printf '// joins %s/tests\n' "$sd" >crates/b/tests/support/run.rs
printf '#[path = "support/run.rs"]\nmod run;\n' >crates/b/tests/uses.rs
printf '// does not run selfdeploy\n' >crates/b/tests/other.rs
printf '#!/bin/sh\n' >"$sd"/promote.sh
echo x >docs/ops/selfdeploy.md
# 実行（h）が source する helper（host の枠と一時 dir）。
mkdir -p scripts/dev/lib
cp "$here/scripts/dev/lib/check-slot.sh" "$here/scripts/dev/lib/test-tmp-lifecycle.sh" scripts/dev/lib/
# 実行（h）で test-affected.sh が呼ぶ pattern kill の lint（scripts/ の *.sh の変更で cwd 相対に呼ぶ）。本物を写す。
cp "$here/scripts/dev/check-no-pattern-kill.sh" scripts/dev/
echo '{}' >control-ts/fixtures/x/cases.jsonl
echo 'export const x = 1;' >control-ts/src/domains/x.ts
echo 'export {};' >control-ts/src/host.d.ts
echo '' >control-ts/scripts/compare.mjs
echo '{"scripts":{"typecheck":"tsc --noEmit","test":"vitest run"},"packageManager":"pnpm@1.0.0"}' >control-ts/package.json
mkdir -p "$api"/script-host
echo '{}' >"$api"/script-host/host-v1.schema.json
# c は task-api の dev 依存（schema の型には入らない）。
printf '\n[dev-dependencies]\nc = { path = "../c" }\n' >>crates/task-api/Cargo.toml
# web の静的検査（check:static）は本物の package.json の script と本物の 2 つの script を使う（e2e の parity-x と同じ 2 command）。
static="$(python3 -I -c 'import json,sys;print(json.load(open(sys.argv[1]))["scripts"]["check:static"])' "$here/web/package.json")"
case "$static" in *"gen-types.mjs --check"*check-boundaries.mjs*) ;; *) echo "FAIL: web check:static must run the parity-x commands: $static" >&2; exit 1 ;; esac
python3 -I -c 'import json,sys;json.dump({"scripts":{"check:static":sys.argv[1],"typecheck":"tsc -b","test":"vitest run"},"packageManager":"pnpm@1.0.0"},open("web/package.json","w"))' "$static"
mkdir -p web/scripts web/api/generated "$api"/v1 "$d"/protocol
cp "$here/web/scripts/gen-types.mjs" "$here/web/scripts/check-boundaries.mjs" web/scripts/
printf '{\n  "$defs": {\n    "WorkUnitBlockedReason": {\n      "description": "infra failure",\n      "type": "string",\n      "enum": ["infra"]\n    }\n  }\n}\n' >"$api"/v1/api-v1.schema.json
node web/scripts/gen-types.mjs
# (j) の生成 schema と、それを読む試験（c の試験。逆依存は c を dev 依存に持つ task-api）。
echo '{}' >"$d"/protocol/p.schema.json
echo x >"$d"/protocol/p.md
printf '// compares %s\n' "$d/protocol/p.schema.json" >crates/c/tests/schema.rs
echo '{}' >"$api"/schema.json
printf 'node_modules\nerr\n' >.gitignore
echo x >"$d"/x.md
mkdir -p scripts/dev
# fixture 用の最小 health gate: 呼ばれた記録を残す。
printf '#!/usr/bin/env bash\nset -eu\necho called >>"$HEALTH_MARK"\n' >scripts/dev/check-health.sh
# fixture 用の偽の ts-verify.sh: 呼ばれた記録を残し、--record の file に TSV_CLASS の class を書く。
cat >scripts/dev/ts-verify.sh <<'SH'
#!/bin/sh
echo "ts-verify $1" >>"$TSV_CALLS"
printf '{"class":"%s","exit":0,"stages":[{},{}]}' "${TSV_CLASS:-}" >"$2"
exit "${TSV_RC:-0}"
SH
export TSV_CALLS="$(dirname "$mark")/tsv"
git add -A
git commit -q -m base
base="$(git rev-parse HEAD)"

fail() { echo "FAIL: $*" >&2; exit 1; }
run() { CELERIS_WU_BASE="$base" bash "$here/scripts/dev/test-affected.sh" --list 2>"$work/err"; }

# (a) a を変更 → a と逆依存 b。c は出ない。未追跡 file も数える。
echo "// x" >>crates/a/src/lib.rs
[ "$(run)" = "a
b" ] || fail "(a) changed a: got [$(run)]"
git checkout -q -- .
echo "// new" >crates/c/src/new.rs
[ "$(run)" = "c
task-api" ] || fail "(a) untracked c: got [$(run)]"
rm crates/c/src/new.rs

# (b) Cargo.lock → 全 crate + 警告
echo "# x" >Cargo.lock
[ "$(run | grep -v '^\(web\|ts-verify\): ')" = "a
b
c
celeris-script
task-api
task-core" ] || fail "(b) all: got [$(run)]"
run | grep -qx 'ts-verify: test-ts-verify (理由: runner の cache key の入力の変更)' || fail "(b) Cargo.lock must select test-ts-verify: got [$(run)]"
run | grep -q '^web: static+typecheck+unit (理由: .*workspace 共通 file' || fail "(b) all must select web typecheck: got [$(run)]"
grep -q '全 crate' "$work/err" || fail "(b) no warning"
rm Cargo.lock

# (c) web のみ → crate は無く web の検査だけ。docs のみ → 空
echo "// w" >web/a.ts
[ "$(run)" = "web: static+typecheck+unit (理由: web/ の変更)" ] || fail "(c) web only: got [$(run)]"
rm web/a.ts
echo y >>"$d"/x.md
[ -z "$(run)" ] || fail "(c) docs only not empty"
[ ! -e "$mark" ] || fail "(c) --list must not run the health gate"
CELERIS_WU_BASE="$base" bash "$here/scripts/dev/test-affected.sh" >/dev/null 2>"$work/err" || fail "(c) docs only exit: $(cat "$work/err")"
[ "$(cat "$mark" 2>/dev/null)" = "called" ] || fail "(c) health gate was not run"
# health gate が落ちたら test-affected.sh も落ちる（必須検査を飛ばさない）。
printf '#!/usr/bin/env bash\nexit 3\n' >scripts/dev/check-health.sh
if CELERIS_WU_BASE="$base" bash "$here/scripts/dev/test-affected.sh" >/dev/null 2>&1; then fail "(c) failing health gate must fail test-affected"; fi

# (d) 統合の検査（CELERIS_WU_BASE なし。Task の worktree で env 無しに流れる）: 基準は merge-base(HEAD, main)。
# commit 済みの Task ブランチの変更が空 diff にならず、main へ取り込んだ後の HEAD==main だけが空になる。
git checkout -q -- .
git checkout -q -b task
echo "// t" >>crates/a/src/lib.rs
git commit -q -am "task change"
integ() { env -u CELERIS_WU_BASE bash "$here/scripts/dev/test-affected.sh" --list 2>"$work/err"; }
[ "$(integ)" = "a
b" ] || fail "(d) integration base must not be an empty diff: got [$(integ)]"
# 基準を HEAD にした呼び出し（過去の退行: base が HEAD 自身）は空になる。基準の既定がそうならないことを上で確かめた。
[ -z "$(CELERIS_WU_BASE="$(git rev-parse HEAD)" bash "$here/scripts/dev/test-affected.sh" --list 2>/dev/null)" ] || fail "(d) explicit HEAD base should be empty"

# (e) web の型検査の選択。
git checkout -q main
echo "// new event kind" >>crates/task-core/src/lib.rs
[ "$(run)" = "task-api
task-core
web: static+typecheck+unit (理由: web の型の元になる crate の変更: task-core)
ts-verify: test-ts-verify (理由: runner の cache key の入力の変更)" ] || fail "(e) task-core event kind: got [$(run)]"
git checkout -q -- .
echo "// route" >>crates/task-api/src/lib.rs
run | grep -qx 'web: static+typecheck+unit (理由: web の型の元になる crate の変更: task-api)' || fail "(e) task-api: got [$(run)]"
git checkout -q -- .
echo '{"x":1}' >"$api"/schema.json
[ "$(run)" = "web: static+typecheck+unit (理由: docs/api/ の変更（生成型の元の schema）)" ] || fail "(e) docs/api: got [$(run)]"
git checkout -q -- .
# 無関係な crate（a・b）と task-api の dev 依存（c。逆依存の task-api は試験対象になるが型は変わらない）では選ばない。
echo "// x" >>crates/a/src/lib.rs
echo "// x" >>crates/c/src/lib.rs
run | grep -q '^web:' && fail "(e) unrelated crates must not select web: got [$(run)]"
git checkout -q -- .

# (f) 実行時。偽の pnpm が node_modules に偽の tsc・vitest を置く。呼ばれた順を記録する。
fake="$(dirname "$mark")/bin"
calls="$(dirname "$mark")/calls"
mkdir -p "$fake"
cat >"$fake/pnpm" <<'SH'
#!/bin/sh
echo "pnpm $*" >>"$WEB_CALLS"
mkdir -p node_modules/.bin
: >node_modules/.modules.yaml
printf '#!/bin/sh\necho "tsc $*" >>"$WEB_CALLS"\nexit "${FAKE_TSC_RC:-0}"\n' >node_modules/.bin/tsc
printf '#!/bin/sh\necho "vitest $*" >>"$WEB_CALLS"\n' >node_modules/.bin/vitest
chmod +x node_modules/.bin/tsc node_modules/.bin/vitest
SH
chmod +x "$fake/pnpm"
export WEB_CALLS="$calls"
exec_run() { CELERIS_WU_BASE="$base" PATH="$fake:$PATH" bash "$here/scripts/dev/test-affected.sh" >/dev/null 2>"$work/err"; }
echo '{"x":1}' >"$api"/schema.json
exec_run || fail "(f) web checks must pass: $(cat "$work/err")"
[ "$(cat "$calls")" = "pnpm install --offline --frozen-lockfile
tsc -b
vitest run" ] || fail "(f) install+typecheck+unit: got [$(cat "$calls")]"
# node_modules があれば install しない。
rm "$calls"
exec_run || fail "(f) second run: $(cat "$work/err")"
[ "$(cat "$calls")" = "tsc -b
vitest run" ] || fail "(f) no reinstall: got [$(cat "$calls")]"
git checkout -q -- .
# Rust の event kind だけの変更で型の不一致 → test-affected.sh が落ちる。cargo の試験より先に止まる。
rm "$calls"
echo "// new event kind" >>crates/task-core/src/lib.rs
if FAKE_TSC_RC=2 exec_run; then fail "(f) typecheck failure must fail test-affected"; fi
[ "$(cat "$calls")" = "tsc -b" ] || fail "(f) typecheck failure must stop before unit/cargo: got [$(cat "$calls")]"
grep -q 'web typecheck が失敗した (exit 2)' "$work/err" || fail "(f) no failure message: $(cat "$work/err")"
grep -q 'crates:' "$work/err" && fail "(f) cargo must not run after typecheck failure"
git checkout -q -- .

# (g) TS だけの変更と Host API・道具・golden の変更。
# cargo を失敗させる偽の cargo。TS だけの変更の --list と実行はこれを 1 回も呼ばない。
nocargo="$(dirname "$mark")/nocargo"
mkdir -p "$nocargo"
printf '#!/bin/sh\necho "cargo $*" >>"%s/calls"\nexit 97\n' "$nocargo" >"$nocargo/cargo"
chmod +x "$nocargo/cargo"
nc_run() { CELERIS_WU_BASE="$base" PATH="$nocargo:$PATH" bash "$here/scripts/dev/test-affected.sh" "$@" 2>"$work/err"; }
echo '// harmless' >>control-ts/src/domains/x.ts
echo "// new test" >control-ts/src/domains/x.test.ts
echo y >>"$d"/x.md
[ "$(nc_run --list)" = "control-ts: ts-verify (理由: TS だけの変更（control-ts/src の業務 TS）。cargo は走らせない)" ] ||
  fail "(g) ts-only --list: got [$(nc_run --list)] $(git status --short) $(cat "$work/err")"
[ ! -e "$nocargo/calls" ] || fail "(g) ts-only --list must not run cargo: $(cat "$nocargo/calls")"
# 実行: base に置いた偽の ts-verify.sh（記録を書く）に委ね、cargo を起動しない。
TSV_CLASS=ts-only nc_run >/dev/null || fail "(g) ts-only run: $(cat "$work/err")"
[ "$(cat "$TSV_CALLS")" = "ts-verify --record" ] || fail "(g) ts-only run must call ts-verify --record: got [$(cat "$TSV_CALLS")]"
[ ! -e "$nocargo/calls" ] || fail "(g) ts-only run must not run cargo: $(cat "$nocargo/calls")"
# ts-verify が ts-only と判断しなかった（何も走らせずに抜けた）・落ちたときは test-affected.sh も落ちる。
if TSV_CLASS=rust nc_run >/dev/null; then fail "(g) a ts-verify record without ts-only must fail"; fi
if TSV_CLASS=ts-only TSV_RC=1 nc_run >/dev/null; then fail "(g) a failing ts-verify must fail test-affected"; fi
rm -f control-ts/src/domains/x.test.ts
git checkout -q -- .
# 試験の削除・host.d.ts・control-ts/scripts・package.json・schema は TS だけにならず celeris-script の cargo 側を選ぶ。
for f in control-ts/src/host.d.ts control-ts/scripts/compare.mjs control-ts/package.json "$api"/script-host/host-v1.schema.json; do
  echo '// x' >>"$f"
  out="$(run)"
  printf '%s\n' "$out" | grep -qx celeris-script || fail "(g) $f must select celeris-script: got [$out]"
  printf '%s\n' "$out" | grep -q '^control-ts: typecheck+test ' || fail "(g) $f must select control-ts typecheck+test: got [$out]"
  printf '%s\n' "$out" | grep -q '^control-ts: ts-verify ' && fail "(g) $f must not be ts-only: got [$out]"
  git checkout -q -- .
done
echo 'export {};' >control-ts/src/domains/gone.test.ts
git add control-ts/src/domains/gone.test.ts
git commit -q -m "add test"
base2="$(git rev-parse HEAD)"
git rm -q control-ts/src/domains/gone.test.ts
out="$(CELERIS_WU_BASE="$base2" bash "$here/scripts/dev/test-affected.sh" --list 2>/dev/null)"
printf '%s\n' "$out" | grep -qx celeris-script || fail "(g) deleting a test must not be ts-only: got [$out]"
git reset -q --hard "$base2"
# golden（fixture）の変更は fixture を読む crate（a と逆依存 b）も選ぶ。
echo '{"x":1}' >>control-ts/fixtures/x/cases.jsonl
[ "$(CELERIS_WU_BASE="$base2" bash "$here/scripts/dev/test-affected.sh" --list 2>/dev/null | grep -v '^control-ts: ')" = "a
b
celeris-script" ] || fail "(g) fixture: got [$(CELERIS_WU_BASE="$base2" bash "$here/scripts/dev/test-affected.sh" --list 2>&1)]"
git checkout -q -- .
# 業務 TS と Rust の混在は Rust の経路（ts-verify に委ねない）。
echo '// y' >>control-ts/src/domains/x.ts
echo '// y' >>crates/c/src/lib.rs
out="$(CELERIS_WU_BASE="$base2" bash "$here/scripts/dev/test-affected.sh" --list 2>/dev/null)"
printf '%s\n' "$out" | grep -qx c || fail "(g) mixed must select crate c: got [$out]"
printf '%s\n' "$out" | grep -q '^control-ts: ts-verify ' && fail "(g) mixed must not be ts-only: got [$out]"
git checkout -q -- .
# 検証の道具の変更は test-ts-verify と celeris-script を選ぶ。
echo '# x' >scripts/dev/test-ts-verify.sh
out="$(CELERIS_WU_BASE="$base2" bash "$here/scripts/dev/test-affected.sh" --list 2>/dev/null)"
[ "$out" = "celeris-script
ts-verify: test-ts-verify (理由: 検証の道具の変更)" ] || fail "(g) grader change: got [$out]"
rm scripts/dev/test-ts-verify.sh

# (h) scripts/selfdeploy/ の変更。
git checkout -q main
git reset -q --hard "$base"
echo '# x' >>"$sd"/promote.sh
[ "$(run)" = "selfdeploy: a::sd b::uses c::suite (理由: scripts/selfdeploy/ の変更。それを起こす・読む試験の binary)" ] ||
  fail "(h) selfdeploy change: got [$(run)] $(cat "$work/err")"
git checkout -q -- .
echo y >>docs/ops/selfdeploy.md
[ -z "$(run)" ] || fail "(h) docs-only change must select nothing: got [$(run)]"
git checkout -q -- .
# 実行: 偽の cargo（metadata だけ本物に渡す）。nextest の filter と、nextest の失敗が test-affected.sh を落とすこと。
sdbin="$(dirname "$mark")/sdbin"
mkdir -p "$sdbin" "$(dirname "$mark")/slots"
real_cargo="$(command -v cargo)"
cat >"$sdbin/cargo" <<SH
#!/bin/sh
case "\$1" in
  metadata) exec "$real_cargo" "\$@" ;;
  nextest) echo "\$*" >>"$(dirname "$mark")/sdcalls"; exit "\${FAKE_NEXTEST_RC:-0}" ;;
  test) exit 0 ;;
esac
exit 99
SH
chmod +x "$sdbin/cargo"
sd_run() { CELERIS_WU_BASE="$base" CELERIS_CHECK_SLOTS_DIR="$(dirname "$mark")/slots" PATH="$sdbin:$PATH" \
  bash "$here/scripts/dev/test-affected.sh" >/dev/null 2>"$work/err"; }
echo '# x' >>"$sd"/promote.sh
sd_run || fail "(h) selfdeploy run: $(cat "$work/err")"
[ "$(cat "$(dirname "$mark")/sdcalls")" = "nextest run --workspace -E binary_id(=a::sd) | binary_id(=b::uses) | binary_id(=c::suite)" ] ||
  fail "(h) nextest filter: got [$(cat "$(dirname "$mark")/sdcalls")]"
if FAKE_NEXTEST_RC=100 sd_run; then fail "(h) a failing selfdeploy test must fail test-affected"; fi
# 起こす試験が無い scripts/selfdeploy の変更は失敗にする（黙って何も走らせない形に戻さない）。
rm crates/a/tests/sd.rs crates/c/tests/suite/m.rs crates/b/tests/support/run.rs
if run >/dev/null; then fail "(h) a selfdeploy change without tests must fail"; fi
grep -q '起こす試験' "$work/err" || fail "(h) no reason for the missing tests: $(cat "$work/err")"
git checkout -q -- .

# (i) 生成物の作り直し漏れ。node_modules を消し、静的検査が install より前に走ることも見る。
git checkout -q main
git reset -q --hard "$base"
rm -rf web/node_modules "$calls"
sed -i 's/infra failure/infra failure (reviewer)/' "$api"/v1/api-v1.schema.json
[ "$(run)" = "web: static+typecheck+unit (理由: docs/api/ の変更（生成型の元の schema）)" ] || fail "(i) schema description: got [$(run)]"
if exec_run; then fail "(i) a stale web/api/generated must fail test-affected"; fi
grep -q 'gen-types: stale web/api/generated/schema.json' "$work/err" || fail "(i) no stale file name: $(cat "$work/err")"
grep -q 'stale web/api/generated/types.ts' "$work/err" && fail "(i) only schema.json is stale (types.ts has no descriptions): $(cat "$work/err")"
grep -q 'pnpm -C web gen:types' "$work/err" || fail "(i) no regenerate command: $(cat "$work/err")"
grep -q 'web check:static が失敗した (exit 1)' "$work/err" || fail "(i) no failure message: $(cat "$work/err")"
[ ! -e "$calls" ] || fail "(i) check:static must stop before install/typecheck/unit: got [$(cat "$calls")]"
grep -q 'crates:' "$work/err" && fail "(i) cargo must not run after check:static failure"
(cd web && node scripts/gen-types.mjs)
git diff --quiet -- web/api/generated/types.ts || fail "(i) types.ts must not change"
exec_run || fail "(i) regenerated web/api/generated must pass: $(cat "$work/err")"
[ "$(cat "$calls")" = "pnpm install --offline --frozen-lockfile
tsc -b
vitest run" ] || fail "(i) install+typecheck+unit after check:static: got [$(cat "$calls")]"
git checkout -q -- .
# 写しだけを手で変えた変更・生成 script の変更でも web の段が選ばれる。写しの手編集は check:static が落とす。
echo ' ' >>web/api/generated/schema.json
[ "$(run)" = "web: static+typecheck+unit (理由: web/ の変更)" ] || fail "(i) generated copy: got [$(run)]"
if exec_run; then fail "(i) a hand-edited web/api/generated must fail test-affected"; fi
git checkout -q -- .
echo '// x' >>web/scripts/gen-types.mjs
[ "$(run)" = "web: static+typecheck+unit (理由: web/ の変更)" ] || fail "(i) generator: got [$(run)]"
git checkout -q -- .
# control-ts/src の業務 TS と混ぜても TS だけの経路（ts-verify に委ねて抜ける）に入らず、web の段を選ぶ。
echo '// y' >>control-ts/src/domains/x.ts
echo ' ' >>web/api/generated/schema.json
out="$(run)"
printf '%s\n' "$out" | grep -qx 'web: static+typecheck+unit (理由: web/ の変更)' || fail "(i) mixed TS+generated must select web: got [$out]"
printf '%s\n' "$out" | grep -q '^control-ts: ts-verify ' && fail "(i) mixed TS+generated must not be ts-only: got [$out]"
git checkout -q -- .

# (j) 生成 schema だけの変更は、その path を書く crate（c）と逆依存（task-api）を選ぶ。文書（p.md）だけでは選ばない。
echo '{"x":1}' >"$d"/protocol/p.schema.json
[ "$(run)" = "c
task-api" ] || fail "(j) generated schema: got [$(run)]"
git checkout -q -- .
echo y >>"$d"/protocol/p.md
[ -z "$(run)" ] || fail "(j) docs-only change must select nothing: got [$(run)]"
git checkout -q -- .

echo "test-affected-list: ok"
