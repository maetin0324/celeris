---
title: web/api/generated などの生成物の作り直し漏れを test-affected で見つける
tasks: [01M9Y7AAMYAY1RH4132WYRNGRG]
status: done
updated: 2026-12-16
---
# web/api/generated などの生成物の作り直し漏れを test-affected で見つける

完了日: 2026-12-16

人の決定（2026-12-16T01:17:19Z、取り次ぎ seq 5640）。task 01M9XHZM5SNR（進捗 `2026-12-15-reviewer-not-judged-no-worker-rerun.md` の
提案 5）が release gate の web e2e（`parity-x: 型の再生成差分ゼロ・server/client 境界`、中身は `gen-types.mjs --check`）で落ちた件。
設計は ADR `2026-10-23-test-affected-web-typecheck.md` の「付記 2026-12-16」（G1〜G8）。

## 変更

commit（件名。基準は `git merge-base HEAD main`）:
- `web-generated-check adr: 生成物の一致と境界の静的検査を test-affected の web の段に足す決定を付記する`
- `web-generated-check fix: test-affected の web の段で生成物の一致と境界（check:static）を typecheck より前に走らせ、生成 schema だけの変更ではそれを読む crate を選ぶ`
- `web-generated-check record: …`（この進捗）

中身:
- `web/package.json` に `check:static` = `node scripts/gen-types.mjs --check && node scripts/check-boundaries.mjs`（parity-x と同じ 2 command）。
- `scripts/dev/test-affected.sh` の `run_js_package` が package.json の `check:static` を読み、install・typecheck・unit 試験より前に
  `js_step`（上限 `TEST_AFFECTED_WEB_TIMEOUT`）で走らせる。`--list` の web の行は `web: static+typecheck+unit (理由: …)`。
  変わった `docs/api/v1/*.schema.json`・`docs/protocol/*.schema.json` は、その path を書く crate を `control-ts/fixtures/` と同じ仕組みで
  対象に足す（G7。`git grep` に `--untracked` を足し、新しい試験 file も見る）。
- `web/scripts/gen-types.mjs --check` は古い file を repo 相対の path で出し、続けて作り直す command（`pnpm -C web gen:types`）と
  「作り直した `web/api/generated/` は元の schema の変更と同じ変更に含める」を出す。
- `scripts/dev/tests/test-affected-list.sh` に (i)(j) を足し、web の行の期待を新しい表示に直した。`agent-docs/guides/testing.md` を直した。
- e2e の parity-x（`web/e2e/parity/gateway.spec.ts`）と release gate の段は変えていない。

## 設計の決定（ADR 付記の要約）

- 置き場と順: test-affected.sh の web の段。command の正本は web の package.json の `check:static`。typecheck・install より前
  （古い `types.ts` では tsc が原因でなく使う側の誤りを出す。node_modules は要らない）。
- check-boundaries.mjs も入れる: 所要時間は gen-types 0.07 秒・check-boundaries 0.17 秒、`check:static` 全体で 0.30〜0.33 秒
  （下の計測）。入れると parity-x のうち browser を使わない部分が全部 release gate より前に出る。
- WU の変更範囲に `web/api/generated` が無いとき: planner の規則（`crates/task-worker/src/claude_code/prompt.rs`）が既に範囲検査に
  「`web/` の生成型」を含めるよう求めている。失敗の文も同じ変更に含めるよう示す。規則に反する計画は計画の誤りで、worker は repair を申告する。
- 段の統合の検査（上限 1800 秒）への影響: 1 秒未満。web の段を選ぶ条件は変えていない。

## 再現（受け入れ条件 3）

台本 `repro-generated-stale.sh`（run の成果物 dir に置いた。fixture に指定の版の test-affected.sh・web/package.json・2 つの script を写し、
偽の pnpm で走らせる）で、`docs/api/v1/api-v1.schema.json` の説明文だけを変えて `web/api/generated` を作り直さない状態を作った。

| 版 | 説明文だけ変えた直後 | `node web/scripts/gen-types.mjs` で作り直した後 |
|---|---|---|
| 直す前（`git merge-base HEAD main` の版） | exit 0（`web typecheck+unit` だけ） | exit 0 |
| 直した後（作業ツリー） | exit 1。`gen-types: stale web/api/generated/schema.json`、`… 作り直す: pnpm -C web gen:types …`、`web check:static が失敗した (exit 1)` | exit 0 |

同じ確認は試験 `scripts/dev/tests/test-affected-list.sh` の (i) に残した（直した後の版だけを試す）。(i) は次も確かめる:
`types.ts` は古くならない（説明文は型に出ない）、静的検査が落ちると install・typecheck・cargo へ進まない、写しだけの手編集と
生成 script の変更でも web の段が選ばれる、control-ts/src の TS と混ぜても TS だけの経路に入らない。
(j) は生成 schema だけの変更でそれを読む crate と逆依存が選ばれ、文書だけでは選ばれないことを確かめる。
web に関係しない変更（無関係な crate・docs だけ・TS だけ）で web の段が選ばれないことは既存の (c)(e)(g) が見る。

## repo の生成物の表（受け入れ条件 5）

「test-affected」の欄は、その生成物か元を変えたときに一致の検査が走るか。

| 生成物 | 元 | 作り直す command | 一致を見る検査 | test-affected で走るか | 穴の扱い |
|---|---|---|---|---|---|
| `web/api/generated/types.ts`・`schema.json` | `docs/api/v1/api-v1.schema.json` | `pnpm -C web gen:types` | `web/scripts/gen-types.mjs --check`（e2e parity-x と、今回 web の `check:static`） | 直す前は走らなかった（`types.ts` の型の差だけ tsc -b で間接に見えた）。今は `web/`・`docs/api/`・task-api と通常依存の crate の変更で走る | 直した（この task の本題） |
| `docs/api/v1/api-v1.schema.json` | task-api の `ApiV1Schema`（task-api・task-core・task-ops などの型） | `UPDATE_SCHEMA=1 cargo test -p task-api` | task-api `schema.rs` の `committed_schema_matches_generated` | 元の crate の変更では走る。schema だけの変更（手編集・main の取り込みの後の作り直し）では走らなかった。今は task-api・task-ops を選ぶ | 直した（G7） |
| `docs/api/v1/event.schema.json` | task-core の `EventRow` | `UPDATE_SCHEMA=1 cargo test -p task-core` | task-core `store::tests::event_row_schema_matches_committed` | 同上。今は task-core を選ぶ | 直した（G7） |
| `docs/protocol/` の 7 つ（checkpoint・decision・execution-plan・execution-plan-delta・plan-output・project-plan・project-plan-delta） | task-core の型 | `UPDATE_SCHEMA=1 cargo test -p task-core` | task-core の `assert_committed_schema` を使う試験 | 同上。今は task-core を選ぶ | 直した（G7） |
| `docs/protocol/worker-protocol.schema.json` | task-worker の protocol | `UPDATE_SCHEMA=1 cargo test -p task-worker` | task-worker `protocol::tests` | 同上。今は task-worker を選ぶ | 直した（G7） |
| `docs/api/script-host/host-v1.schema.json` | celeris-script の DTO | `cargo run -q -p celeris-script --bin script-schema > docs/api/script-host/host-v1.schema.json` | `crates/script-runtime/tests/dto.rs` | 走る（`docs/api/script-host/` の変更で celeris-script を足す。crate の変更はその crate） | 穴なし |
| `control-ts/src/host.d.ts` | `docs/api/script-host/host-v1.schema.json` | `pnpm -C control-ts gen:types` | `control-ts/scripts/gen-host-types.test.mjs`（unit 試験の中で `--check`） | 走る（`control-ts/`・`docs/api/script-host/` の変更で control-ts typecheck+test。`host.d.ts` は TS だけの経路の外） | 穴なし |
| `web/routeTree.gen.ts` | `web/routes/` | vite の TanStack Router plugin（`pnpm -C web build`・`dev`） | 一致そのものを見る検査は無い。tsc -b が route の path の型を、`web/test/routes.test.ts` が `/login` と `__root` を見る | web の段で tsc -b と unit 試験は走る。一致は release gate でも見ない（build がその場で作り直す） | 提案 2 |
| `web/pnpm-lock.yaml`・`control-ts/pnpm-lock.yaml` | 各 `package.json` | `pnpm install` | `pnpm install --frozen-lockfile` | 走る（lockfile・package.json の変更で install する。D3） | 穴なし |
| `Cargo.lock` | 各 `Cargo.toml` | cargo | cargo の build | 走る（全 crate 扱い） | 穴なし |
| 生成物の衝突の自動解決（`[delivery.auto_resolve.generated]`） | — | 既定の再生成 command は `UPDATE_SCHEMA=1 cargo test -p task-core -p task-worker -p task-api` | — | — | 提案 1（`web/api/generated/` が生成物の分類に入らず、再生成 command も gen-types を呼ばない） |

手で保つ一覧（生成物ではない）: `web/api/realtime/event-kinds.ts`・`invalidation-map.ts` は unit 試験 `invalidation-map.test.ts` と tsc の
`Record<EventKind, …>` の網羅が見る（D1・D2 の範囲で走る）。

## 計測

- `check:static`（web の作業ツリー、home-dev、load 約 16）: 0.30 s・0.33 s・0.33 s。内訳は `gen-types.mjs --check` 0.07 s、
  `check-boundaries.mjs` 0.17 s。
- `sh scripts/dev/tests/test-affected-list.sh` → `test-affected-list: ok`、4.6 s。

## 本番への移行

- config・DB・systemd・migration の変更は無い。
- test-affected.sh は各 task の worktree の版が走る。この変更は main に入った後に作られる・main を取り込んだ task branch・WU の検査から効く。
  release の版に依らない（daemon の再起動も要らない）。

## 提出時の HEAD の検査

最後の同期（main の eval-prep-mark record への rebase）の後、提出時の HEAD で実行した（この後の commit はこの進捗の記録だけ）。

- `bash scripts/dev/test-affected.sh` → exit 0、30 分 1 秒（load 約 40）。対象: crate は celeris・celeris-campaign・celeris-script・
  celerisctl・llm-proxy・task-dispatch（test-affected.sh の変更で celeris-script と逆依存）、`web: static+typecheck+unit`、
  `ts-verify: test-ts-verify`。要点:
  - repo-health `verdict=pass`（new=0・worsened=0）
  - web: `check:static`（`node scripts/gen-types.mjs --check && node scripts/check-boundaries.mjs`）→ install → typecheck → unit の順。
    vitest 109 files・783 tests passed、node --test 110 pass・0 fail
  - `runner-tmp-lifecycle: ok（199 checks）`、`runner-tmp-repro: ok`、`test-affected-list: ok`、`test-ts-verify: 20 passed, 0 failed`
  - nextest 4398 tests run: 4398 passed、11 skipped（743 s）。doc test は全 crate ok。script bundle SKIP 0 件
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0
- `cargo clippy --workspace -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0
- `sh scripts/dev/tests/test-affected-list.sh` → `test-affected-list: ok`
- `sh scripts/dev/check-doc-links.sh`・`sh scripts/dev/check-adr-numbers.sh`・`sh scripts/dev/progress-index.sh --check` → ok
- e2e の parity-x は残っている（`web/e2e/parity/gateway.spec.ts` の `parity-x: 型の再生成差分ゼロ・server/client 境界` は不変）。

同期の前の HEAD でも test-affected は exit 0（32 分 24 秒、nextest 4384 passed・11 skipped）、clippy 2 種も exit 0 だった。

## 未解決

- goal-loop の branch（01M985CY47M9）も `scripts/dev/test-affected.sh` を変えている。取り込むときに `--list` の web の行の表示
  （`web: static+typecheck+unit`）と `read_paths` の節が衝突しうる。

## 提案

1. 生成物の衝突の自動解決（`task_dispatch::auto_resolve`）で `web/api/generated/` を生成物に分類し、既定の再生成 command の後に
   `node web/scripts/gen-types.mjs` を走らせる。今は `docs/api/v1/api-v1.schema.json` の衝突を作り直しても、同じ所で衝突する写しが
   code の衝突として人か修復に回る。task-dispatch・celeris の config の変更なので別の task にする。
2. `web/routeTree.gen.ts` の一致を見る検査（TanStack Router の generator を node で起こして比べる）を `check:static` に足すかを決める。
   今は route を足して生成し忘れても tsc が型の誤りで落とすことが多いが、一致そのものは release gate でも見ていない。
