# test-affected.sh は web の型に届きうる変更で web の型検査と unit 試験を走らせる

- 日付: 2026-10-23
- 状態: 採用
- 決定者: agent（task 01M5MQ6SYDXFY1QCGN8HWENWMT の依頼に沿う）
- 関連: ADR 2026-10-20 full-tests-at-release-only（全体の試験は release gate だけ）、`scripts/dev/test-affected.sh`、
  `scripts/dev/tests/test-affected-list.sh`、`agent-docs/guides/testing.md`

## 背景

2026-10-23 の release e486d7fb が release gate の `web-pnpm-typecheck` で初めて落ちた。Rust に event kind
`required_checks_evaluated` を足した task は schema と `web/api/generated` を再生成したが、
`web/api/realtime/event-kinds.ts`・`invalidation-map.ts` に登録しなかった（`Record<EventKind, …>` の網羅で tsc が落ちる）。
task の受け入れ検査 `test-affected.sh` は「crates に差分がなく web/ だけ」のときしか web を見ず、crates の差分があると
cargo の試験だけで終わったため、WU・review を通り抜けた。

## 決定

D1. **web の検査を選ぶ条件。** 差分に次のどれかがあれば web の検査を走らせる（網羅を優先し、迷う所は含める）:
    - `web/` 配下の file
    - `docs/api/` 配下（`web/scripts/gen-types.mjs` が読む schema）
    - workspace 共通 file（Cargo.lock・ルート Cargo.toml 等。全 crate 扱いのとき）
    - `task-api` とその通常依存（dev 依存を除く。現在は task-core・task-ops・celeris-credentiald）の crate が直接変わったとき。
      schema の型と event kind はこの範囲から生まれる。逆依存として試験対象に入っただけの crate（例: dev 依存の
      task-worker の変更で task-api が対象になる）や、無関係な crate（celeris・task-dispatch・routing-eval 等）だけの変更では選ばない。
D2. **web の検査の中身は typecheck script（`tsc -b`）と unit 試験（e2e でない test script = vitest＋node --test）。**
    unit 試験も同じ条件で足す（invalidation-map.test.ts が schema と EVENT_KINDS を突き合わせ、同じ漏れを捕まえる。
    合わせて 15 秒前後）。crates の差分があっても web の検査を省かない。web を先に走らせ、落ちたら cargo の前に止まる。
    e2e・本物の browser は従来どおり release gate だけ（ADR 2026-10-20 D1）。
D3. **node_modules。** `web/node_modules/.modules.yaml` が無いか、差分に `web/pnpm-lock.yaml`・`web/package.json` が
    あるときは、先に `pnpm install --offline --frozen-lockfile`（host 共有の pnpm store から。worktree・WU で 1 秒前後）。
    store に無い版（依存を足した直後）で落ちたときだけ `--prefer-offline` で 1 回入れ直す（必要な package だけ network）。
    pnpm が PATH に無ければ `corepack pnpm@<packageManager の版>`。試験と typecheck は従来どおり pnpm を通さず
    `node_modules/.bin` を PATH に足して直に走らせ、各段（install・typecheck・unit）に watchdog
    （`TEST_AFFECTED_WEB_TIMEOUT`、既定 300 秒）を掛ける。
D4. **`--list` の出力。** 対象 crate の行の後に `web: typecheck+unit (理由: …)` を 1 行出す（理由は D1 のどれか。複数なら `; ` 区切り）。
    crate 名は `:` を含まないので区別できる。

## 試験

`scripts/dev/tests/test-affected-list.sh` の fixture（最小 cargo workspace に task-core・task-api を置く）:
(e) task-core・task-api・docs/api・web/ の変更で選ばれ、無関係な crate と task-api の dev 依存だけでは選ばれない。
(f) 偽の pnpm・tsc・vitest で、node_modules が無いと install→typecheck→unit の順、有れば install しない、
task-core だけの変更で tsc が落ちると test-affected.sh が非 0 で終わり unit・cargo へ進まない。

## 付記 2026-12-16: 生成物の一致と境界の静的検査を web の段に足す（task 01M9Y7AAMYAY1RH4132WYRNGRG）

### 背景

task 01M9XHZM5SNR は `WorkUnitBlockedReason::Infra` の説明文を変え、`docs/api/v1/api-v1.schema.json` を作り直したが、その写しの
`web/api/generated/schema.json` を作り直さなかった。型は変わらず `types.ts` は同じなので、web の段（tsc -b・unit 試験）では見えない。
写しの一致を見るのは e2e の `parity-x: 型の再生成差分ゼロ・server/client 境界` だけで、e2e は release gate だけで走る
（ADR 2026-11-16-release-gate-web-e2e）。task は worker の test-affected・review・統合を通った後、release の準備で落ちた。
同じ穴は、生成 schema（`docs/api/v1/*.schema.json`・`docs/protocol/*.schema.json`）だけを変えた変更にもあった。一致を見る crate の
試験は、その crate の code が変わらないと test-affected の対象にならない。

### 決定

G1. **検査の中身。** web の `package.json` に script `check:static` を置く。中身は parity-x と同じ 2 command
    `node scripts/gen-types.mjs --check && node scripts/check-boundaries.mjs`。
    `check-boundaries.mjs` も入れる。理由: 所要時間は 2 つ合わせて 0.3 秒未満（gen-types 0.07 秒・check-boundaries 0.17 秒、
    2026-12-16 の home-dev で計測）で、node_modules も要らない。入れれば parity-x のうち browser を使わない部分が全部 release gate より前に出る。
G2. **置き場と順。** `test-affected.sh` の `run_js_package` は、package の `package.json` に `check:static` があれば
    install・typecheck・unit 試験より前に走らせる（`typecheck`・`test` と同じく package.json から読み、`js_step` の上限を掛ける）。
    command の正本は生成物の持ち主の web に置き、手元でも `pnpm -C web check:static` で同じ検査ができる。test-affected.sh は
    package ごとの分岐を持たない。typecheck より前に置く理由: `types.ts` が古いと tsc は使う側の型の誤りを出し、原因（生成物が古い）を
    示さない。先に古い file の名前を出し、落ちたら install・typecheck・unit・cargo へ進まない。
    control-ts は `check:static` を置かない（`host.d.ts` の一致は unit 試験の `scripts/gen-host-types.test.mjs` が既に見ている）。
G3. **落ちたときの文。** `gen-types.mjs --check` は古い file を repo 相対の path で 1 行ずつ出し、続けて作り直す command
    （`pnpm -C web gen:types`。同じ物は `node web/scripts/gen-types.mjs`）と、作り直した file を元の schema の変更と同じ変更に含めることを出す。
    test-affected.sh は `web check:static が失敗した (exit N)` を出して止まる。
G4. **`--list` の表示。** web の行は `web: static+typecheck+unit (理由: …)` にする（D4 の `web: typecheck+unit` を置き換える）。
    選ぶ条件（D1）は変えない。`web/api/generated/`・`docs/api/`（元の schema）・`web/scripts/`（生成 script）はすべて D1 の
    `web/`・`docs/api/` に入る。TS だけの変更で ts-verify.sh に委ねて先に抜ける経路（ADR 2026-11-02-ts-fast-verify）は
    `control-ts/src/` だけの変更に限られ、`web/`・`docs/api/` の file が 1 つでもあれば通らない。
G5. **WU の変更範囲に `web/api/generated` が無いとき。** planner の規則（`crates/task-worker/src/claude_code/prompt.rs`）は既に、
    範囲検査の allowed regex に「その変更が作り直す生成物（`docs/protocol/`・`docs/api/v1/` の schema と `web/` の生成型）」を
    含めるよう求めている。`web/api/generated/` は `docs/api/v1/api-v1.schema.json` を作り直すと必ず変わる生成物なので、この規則の範囲に入る。
    G3 の文も「元の schema と同じ変更に含める」と示す。worker は作り直した file を同じ変更に含める。範囲検査が規則に反して
    `web/` を許さない計画は計画の誤りとして扱い、worker は範囲の外に回避策を置かず repair を申告する。prompt の文は変えない（今の文で足りる）。
G6. **段の統合の検査の所要時間。** `check:static` は node を 2 回起こすだけで 1 秒未満。web の段は今と同じ条件でしか走らないので、
    統合の検査（上限 1800 秒）と WU の検査の所要時間はほぼ変わらない。上限は他の web の段と同じ `TEST_AFFECTED_WEB_TIMEOUT`（既定 300 秒）。
G7. **生成 schema だけの変更。** 変わった file が `docs/api/v1/*.schema.json`・`docs/protocol/*.schema.json`
    （`task_dispatch::auto_resolve::generated::DEFAULT_GLOBS` と同じ範囲）なら、その path を書く crate（`crates/*/{src,examples,tests}`）を
    `control-ts/fixtures/` と同じ仕組みで対象に足す（逆依存も含む）。2026-12-16 の時点では `api-v1.schema.json` → task-api・task-ops、
    `event.schema.json` と `docs/protocol/` の 7 つ → task-core、`worker-protocol.schema.json` → task-worker。これで手で直した schema の
    一致試験（`UPDATE_SCHEMA=1` で作り直すもの）も test-affected で走る。task-core が入ると全 crate に近い範囲になるが、
    schema だけを変える変更はまれで、release gate で 40 分後に落ちるよりよい。
G8. **残すもの。** e2e の parity-x は最後の砦として残す。e2e の残りは test-affected に入れない。release gate の段は変えない。

### 試験

`scripts/dev/tests/test-affected-list.sh` の (i): fixture に本物の `web/scripts/gen-types.mjs`・`check-boundaries.mjs` と
本物の `web/package.json` の `check:static` を写し、`docs/api/v1/api-v1.schema.json` の説明文だけを変えると test-affected.sh が非 0 で
終わり、`web/api/generated/schema.json` と `pnpm -C web gen:types` を出し、typecheck・cargo へ進まないこと、作り直すと exit 0 に戻ることを
確かめる。`web/api/generated/`・`docs/api/v1/`・`web/scripts/gen-types.mjs` の変更（control-ts/src の TS と混ぜた変更を含む）で
`web: static+typecheck+unit` が選ばれ、無関係な crate・docs・TS だけの変更では選ばれないことを `--list` で、
生成 schema の変更でその path を書く crate が選ばれることを (j) で確かめる。
