---
title: goal-loop repair-decider ts-decider（TS の決定器: failed の root を root_failed の問いへ、規則 7 と 9a の順）
tasks: [01M96295SEVE35Z63P2KTP70HS]
status: done
updated: 2026-12-06
---
# goal-loop repair-decider ts-decider（WorkUnit ts-decider）

完了日: 2026-12-06

## 結論
- [ADR 2026-12-06-goal-loop-controller-holder の付記「決定器の契約の修復」](../../adr/2026-12-06-goal-loop-controller-holder.md) の
  R1・R2 を `control-ts/src/domains/project_controller.ts` に実装し、試験 2 件で固定した。
- R1: 規則 9 の `failure_class === "infra"` の待ちの分岐と、その待ちの秒の定数を `POLICY` から消した。review 不合格の controller の root
  以外の failed の root（`failure_class` が `infra` の root を含む）は、取消と同じ `root_failed:<root>` の `escalateOnce`（規則 `pc/root-ended`）に進む。
  `classifyFailure` は残し、分類は問いの signal `classification` と文にだけ使う。
- R1 の受信箱の文: `root_failed` の summary に、root id・状態・分類・試行の数（`<n>/<max_root_attempts_per_outcome>`）と、再開の条件
  「人がこの問いに答える（試行が残れば次の試行の root を起票、残らなければ試行の上限の問いに進む）か、人が root <id> を reopen する」を書く。
  聞いた後の待ちの note は summary の先頭 256 字なので、理由と再開の条件を先に書いた（ULID の長さの root id で試験が確かめる）。
  再開の条件は他の `escalateOnce` と同じく `resume` にも渡した。
- R2: 規則 7（`pc/root-in-flight`）が規則 8・9 の全分岐より先に当たる順を、規則 7 の注釈に書き、試験で固定した。コードの順は変えていない。
- snapshot の形（`SnapshotDecision.outcome_id`）は変えていない（unit snapshot-shape）。

## 変更
- `control-ts/src/domains/project_controller.ts`: 待ちの分岐と定数の撤去、`root_failed` の summary と `resume`、規則 7 と規則 9 の終端の分岐の注釈。
  本文と注釈に撤去した規則の名前と定数の名前は残っていない（下の grep）。
- `control-ts/src/domains/project_controller.test.ts`: 試験 1 件を消し、2 件を足した（下）。
- commit: 「goal-loop repair-decider ts-decider: failed の root を root_failed の問いへ進め、規則 7 と 9a の順を試験で固定する」と、この記録の commit。

## 消した試験と、その理由
- 消した試験: `waits with backoff after an infrastructure failure`（`project_controller.test.ts`）。`failure_class` `infra` の failed の
  controller の root で `wait`（`next_wake_after_secs` 1800）を期待していた。
- 理由（契約の廃止）: ADR の付記 R1 で、failed の root の基盤の失敗の待ちの契約を廃止した。failed は retry を使い切った後か自動 retry の無い
  終端で、dispatcher は再試行しないので、待つ retry は来ない（付記 R1 の「根拠」）。
- 代わりの試験: `goal_loop_failed_root_asks_root_failed_once` が同じ snapshot（`failure_class` `infra` の failed の controller の root）で、
  新しい契約（`root_failed:<root>` の問いを 1 回、待ち、答えの後の次の試行か試行の上限の問い）を確かめる。

## 足した試験（守る不変条件と、既存の試験で検出できない理由）
- `goal_loop_failed_root_asks_root_failed_once`:
  - 不変条件: `failure_class` `infra` の failed の root（attempts 1 → 分類 `infra`、attempts 2 → 分類 `flaky`）で、escalate（key `root_failed:<root>`、
    規則 `pc/root-ended`、category `explicit_human`、evidence `task:<root>`、signal `classification`）を 1 回出す。summary に分類・試行の数
    `1/2`・Outcome が未達のまま・再開の条件が載る。聞いた後の 24 時間の tick 3 回は `pc/root-ended/waiting`（escalate は 1 件のまま、起票 0）で、
    待ちの note に再開の条件が載る。答えの後は試行が残れば `launch_root`（`outcome:o1:2`、`pc/root-ended/answered`）、試行の上限が 1 なら
    `pc/attempts-exhausted`（key `attempts_exhausted:o1`）。
  - 既存の試験で検出できない理由: 既存の `root_failed` の試験（`goal_loop_answered_root_failed_...`・`goal_loop_cancelled_or_failed_strategy_root_...`・
    `goal_loop_no_answered_key_returns_to_its_waiting_rule`）は cancelled と `failure_class` `other` の failed しか使わない。
  - 確かめ方（mutation）: 待ちの分岐を一時的に戻すと、54 件のうちこの試験だけが落ちた（`1 failed | 53 passed`）。
- `goal_loop_root_in_flight_precedes_no_grader`:
  - 不変条件: o1 の root が done・合格・取り込み済みで grader の行が無く、o2 の root が running の snapshot で `continue`（`pc/root-in-flight`、
    `watch_root_ids` = o2 の root）。o2 の root が done・合格・未取り込みでも `pc/root-in-flight`。o2 の root が done・合格・取り込み済みになると
    `pc/no-grader`（key `no_grader:o1:R1`、evidence `task:R1`）。
  - 既存の試験で検出できない理由: 9a は進行中の root の無い snapshot でしか、規則 7 は grader の無い done の root の無い snapshot でしか
    確かめていない。
  - 確かめ方（mutation）: 規則 7 を「grader の無い done・合格・取り込み済みの root があれば飛ばす」（9a を先にするのと同じ結果）に一時的に
    変えると、54 件のうちこの試験だけが落ちた（`1 failed | 53 passed`）。
- 2 つの mutation はどちらも commit せず、`git checkout` で戻した。

## 受け入れ条件ごとの証拠（提出時の HEAD で実行）
- 条件 0（待ちの分岐と定数が消え、failed の root は `root_failed:<root>` の問いになる）:
  `grep -q 'goal_loop_failed_root_asks_root_failed_once' ... && grep -q 'goal_loop_root_in_flight_precedes_no_grader' ... && ! grep -n '<規則名>\|<定数名>' control-ts/src/domains/project_controller.ts`
  （unit の check と同じ command）: exit 0。試験 `goal_loop_failed_root_asks_root_failed_once` が問いを確かめる。
- 条件 1（2 件の試験が通る）: `corepack pnpm@12.6.0 -C control-ts install --offline --frozen-lockfile && ... typecheck && ... test`: exit 0、
  vitest 6 file・167 件 pass、node --test 47 件 pass。`vitest run src/domains/project_controller.test.ts --reporter=verbose` で 2 件の ✓ と 54 件 pass。
- 条件 2（消した試験の理由）: 上の「消した試験と、その理由」。

## 検査（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `bash scripts/dev/test-affected.sh`: exit 0。「TS だけの変更（control-ts/src の業務 TS）。cargo は走らせない」で ts-verify.sh に委ねた。
  repo-health verdict=pass（new 0・worsened 0）。ts-verify の golden は project_controller 19/19・lane_rules 19683/19683・route_priority 2026/2026・
  execution_gate 2337/2337・cos_digest 22/22 と 2114/2114 が一致、safety・integration の suite が通った。
- `bash scripts/dev/test-ts-verify.sh`: exit 0（20 passed, 0 failed）。
- `cargo nextest run -p celeris-script --test script_host_runner`: exit 0（13 件 pass）。fixture `infra_failed_never_launches`（allowed は
  wait・escalate・replan、起票しない）は escalate で通る。
- `cargo clippy --workspace -- -D warnings`: exit 0。`cargo fmt --all -- --check`: exit 0。
- `sh "$CELERIS_WU_SCOPE_PATHS"`: 変更 path は `control-ts/src/domains/project_controller.ts`・`project_controller.test.ts` とこの記録だけ。

## 後続の unit への申し送り
- snapshot-shape（同じ段の鎖の次。範囲に `crates/celeris/tests/` を含む）: `crates/celeris/tests/project_controller_e2e.rs` の
  `project_controller_core_s7_infra_failure_waits` は、廃止した待ちの契約（`wait`・`next_wake_after_secs` 1800）を確かめる試験で、
  この unit の TS では落ちる。この unit の範囲（`control-ts/` とこの記録の dir）の外なので直していない。ADR の付記 R1 の「撤去」の
  とおり、同じ段の統合（integrate-core）の前に、failed の root で `root_failed` の escalate になる期待値に置き換える必要がある。
  - 観測: control-ts の source から bundle を作り（`build-bundle.mjs`）、`CELERIS_SCRIPT_BUNDLE_DIR=<bundle> CELERIS_SCRIPT_REQUIRE_BUNDLE=1
    cargo nextest run -p celeris --test project_controller_e2e --no-fail-fast` を走らせた: exit 100、13 件のうち 12 件 pass、この 1 件が
    `project_controller_e2e.rs:778` で `left: "escalate"`・`right: "wait"` で落ちた。
  - 置き換えの期待値（この unit の TS の出力）: action `escalate`、`question_key` `root_failed:<root1>`、規則 `pc/root-ended`、root 1 件、
    CoS 入力 0。試験名の `waits` と doc comment の「`wait`（backoff）」も変える。
  - test-affected は TS だけの変更では cargo を走らせないので、この unit の test-affected はこの失敗を出さない。
- effects-e2e: TS の問いの summary は「途中目標 <o> の root <id> が <status> で終わった（分類 <cls>、試行 <n>/<max>）。Outcome <o> は未達のまま。
  再開の条件: …」。受信箱の行に理由と再開の条件が載ることは、この文を写す Rust の効果の側で確かめる。

## 未解決
- 上の `project_controller_core_s7_infra_failure_waits` の置き換え（担当: unit snapshot-shape）。

## 提案
- なし。

## 後の訂正（unit repair-2）
- 上の「R1 の受信箱の文」の再開の条件の後半「か、人が root <id> を reopen する」は repair-2 で消した。今の文は「人がこの問いに答える
  （許可・却下。答えの後、試行が残れば次の試行の root を起票、残らなければ試行の上限の問いに進む）」。理由は [repair-2.md](repair-2.md)。
  上の行は ts-decider の unit の時点の記録のまま残した。
