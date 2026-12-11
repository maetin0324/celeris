---
task: 01M9E8CT4T25MBRKH0XPH7MZWT
unit: fix-adopt
status: done
completed: 2026-12-10
---
# WU fix-adopt: 採用・replan・tree_adopt の止めを store の書き込みの transaction（CoS の監査を含む）の中で判定する

基準は `$CELERIS_WU_BASE`（この WU の base。fix-port・fix-credential・fix-repair・repro-race の成果を含む）。ADR-0079 付記
（2026-12-10）1.・2.・3. の表の 11・16 を直す。口の型（`task_core::store::Judge`・`JudgeContext`・`work_units_apply_judged_tx`）は
fix-port のものをそのまま使い、`hold.rs`・`judged.rs`・store の `work_units.rs`・`decisions.rs`・`task-api/src/cos/` は変えていない。
task_ops の公開の関数（`adopt_plan`・`adopt_plan_with_children`・`replan`・`adopt_human_plan`・`tree_adopt::adopt`）の signature と、
task-dispatch・celerisctl の呼び出し元は変えていない。

## 直し方と理由

設計 review の指摘は「止めを組む呼び出しが `write_tx` の前にある」こと。外で読んだ決定の行・unit の行で止めを組むと、読みと書きの
間に別の thread（API・credential・tick）が決定を出す・unit を書くと、古い状態で書く（付記 2026-12-10 の「契機」の 3 つの結果）。
直した後は、外の読みは候補選び（gate が止める key・昇格の候補）にだけ使い、止めの行と遷移は store の writer が書き込みの
IMMEDIATE transaction の中で口に通して組む。

| 経路 | 直す前 | 直した後 |
|---|---|---|
| 初回の採用（planner の `adopt_plan_with_children`、人・CoS の `prepare_human_plan_adoption` → `execution_plan_adopt_tree(_tx)`） | `tree_plan::adoption_holds` が `write_tx` の前に止めの行を組み、行を置き換えて `after_events` に止めの遷移を入れる | `adoption_holds` は決定の要求・取り下げの event と口の材料（`tree_plan::PlanHolds`: gate が止める key）だけを返す。`execution_plan_adopt_tree_tx` が版を積んだ後に、行と `after_events` を `work_units_apply_judged_tx` で口（`PlanHolds::judge`）に通して書く |
| replan（`plan_replan` → `execution_plan_replan(_tx)`。人・planner・celerisctl・CoS の `put_plan_audited`） | `tree_plan::replan_holds` が外で止めの行を組み、「replan vN」の遷移の行き先を書き換え、行を置き換える | `replan_holds` は event と口の材料だけ。`execution_plan_replan_tx` が版の置き換えの後に、行と event の列（`extra_events` → 版 → `after_events`）を口に通して書く |
| 後からの採用（`prepare_adopt` → `tree_adopt_apply(_tx)`。task-api の `tree_adopt_op` も同じ） | `hold::hold_promotions` が外で読んだ決定・行で昇格と止めを組む。`expect_unit_status` の CAS は結ぶ unit しか見ない | `prepare_adopt` は `dependency_promotions` で昇格の候補（行と `pending` → `ready` の遷移）を選ぶだけ。`tree_adopt_apply_tx` は候補を transaction の中で読んだ今の行に替えて口（`tree_adopt::Promotions::judge`）に通す |
| task-api の CoS の監査の経路（`execution_plan_adopt_op`・`put_plan_audited`・`tree_adopt_op`） | 外で組んだ止めの行を監査の transaction に渡す | 監査の `audit.apply` の transaction の中で同じ `*_tx` に口を渡す（`PreparedHumanPlanAdoption.holds`・`ReplanWrite.holds`・`PreparedAdoption.promotions`）。`task-api/src/cos/` は変えていない |

### 口の中身

- `tree_plan::PlanHolds::judge`（採用と replan）:
  - replan の遷移（理由 `replan v<n>`）の `from` を、transaction の中で読んだ節点の events の最後の遷移の行き先（書く時点の状態）に
    付け替える。行き先と同じなら遷移を落とし、遷移が無いのに状態が違えば版の event の前に足す。外で読んだ古い行の状態で遷移を
    書かない（解放は最後の止めの遷移の `from` で戻り先を決めるので、`from` が古いと戻り先が変わる。付記 2026-12-09 5.）。
  - `pending`・`ready` の行が gate の key（`leaf_too_large`・`limit`）か決定の待ち（`hold::held_at_plan_adoption`。transaction の中で
    読んだ節点の決定の行に、この書き込みの `DecisionWithdrawn` を当てたもの）に当たれば `blocked(decision)` にし、止めの遷移
    （`hold::hold_row`）を列の最後に積む。止める行の「replan vN」の遷移は行き先を `pending` にする（`ready` を記録しない。
    基準の `replan_holds` と同じ）。kind task・integrate の unit は決定の待ちでは止めない（基準の `plan_decision_writes` と同じ）。
  - /3 でない・木が無効な計画（`PlanHolds::default()`、`enabled = false`）は止めない（基準と同じ）。`from` の付け替えだけを行う。
- `tree_adopt::Promotions::judge`（後からの採用）: 候補の今の行が `pending` なら `ready` に上げる。決定の待ちがあれば（`hold::held_by_decisions`。
  `hold::hold_promotions` と同じ規則。integrate・task の unit は止めない）遷移を `pending` → `blocked(decision)` の止めに替える。読みの後に
  別の writer が動かした候補（`pending` でない）は書き換えず、昇格の遷移を落とす。

### 規則の意味を変えない根拠

- 止める行の選び方（`pending`・`ready`、kind、gate の key、`held_at_plan_adoption`・`held_by_decisions`）と止めの遷移の形（`hold_row`、
  理由 `decision`、replan の `pending` への付け替え）は基準の `plan_hold_writes`・`replan_holds`・`hold_promotions` と同じ関数・同じ条件。
- 変わったのは、(1) 判定の材料を transaction の中で読むこと、(2) 止めの遷移を版の後の event の最後にまとめて積むこと（基準は
  `leaf_too_large`・`limit` の止めを各決定の要求の直後に積んでいた。replay は遷移の順で行を作るので同じ行になる。試験で確認）、
  (3) 書く時点の状態に合わせた replan の遷移の `from`。
- `leaf_too_large`・`limit` の判定（gate の結果と木の数え上げ、決定の要求を出すか）は基準と同じく外の読みで決める。止めの行は口が組む。

### store の行（repo health）

口の引数で store module の本体の行が 16886 → 16897 になり、`size.responsibility-growth` が worsened 1 件で落ちた。同じ挙動のまま
次の 3 か所を `SqliteStore::write_tx`（IMMEDIATE で開き、`Ok` で commit、`Err` で rollback）に寄せ、`tree_adopt_apply_tx` の行の
組み立てを短くして 16886 に戻した: `tree_child_create`、`execution_plans_replace`（plans.rs）、`repair_apply`（repair.rs）。
`return Ok(false)` の経路は何も書いていないので、commit しても基準と同じ。非 transaction の wrapper
（`execution_plan_adopt_tree`・`tree_adopt_apply`・`execution_plan_replan`）は残した（範囲の外の `store/mod.rs`・`replay.rs` の説明が
名前で指している）。

### 試験の呼び出しの直し

- `crates/task-core/src/store/tests.rs` の `execution_plan_replan` の 2 か所と、`crates/task-dispatch/src/dispatcher/tests/stage_reopen.rs` の
  1 か所は store を直接呼ぶ。口は行と event をそのまま返す（`&|_, row, events| (row, events)`）。期待値は変えていない。
- repro-race の 2 つの試験（`needed_before_hold_race_adoption_hold`・`_race_tree_adopt`）は本文を変えていない。hook
  （`AFTER_REPLAN_READ`・`AFTER_ADOPT_READ`・`BEFORE_ADOPT_WRITE`・`AFTER_HUMAN_ADOPTION_READ`）の位置は変えていない（どれも外の読みの後・
  `write_tx` の前）。

## 直す前の失敗の出力

repro-race の記録（`repro-race.md`）のとおり、基準の commit で 2 つとも exit 100:

```
$ cargo nextest run -p task-ops --lib -E 'test(/needed_before_hold_race_adoption_hold$/)'   # exit 100
assertion `left == right` failed: u: the transition (Blocked, Pending, "replan v2") starts from a state the previous transition (Blocked, Ready, "credential_resumed") did not leave: ...
$ cargo nextest run -p task-ops --lib -E 'test(/needed_before_hold_race_tree_adopt$/)'   # exit 100
w: x's decision v committed between prepare_adopt's read and its write holds w after the adoption: Ready None
```

## 直した後の通過の出力（提出時の HEAD の作業ツリーで実行）

- `cargo nextest run -p task-ops --lib -E 'test(/needed_before_hold_race_(adoption_hold|tree_adopt)$/)'` → exit 0、2 passed。
- 計画の check 1: `cargo nextest run -p task-ops --lib` → exit 0、673 passed。
  `cargo nextest run -p task-dispatch --lib -E '(test(/needed_before_hold_/) | test(/reask/) | test(/tree_/) | test(/adopt/)) - test(/needed_before_hold_race_(release_answer|release_withdraw|decision_hold)$/)'`
  → exit 0、170 passed。
- 計画の check 2: `cargo nextest run -p task-api --test execution --test cos_delivery_suite_a` → exit 0、80 passed。
  `cargo nextest run -p task-core` → exit 0、1554 passed（`test(/replan/) | test(/adopt/)` の 21 件を含む）。
- 参考: `cargo nextest run -p celeris -E 'test(/needed_before_hold_/) | test(/delivery_repair/)'` → exit 0、1 passed（`repair_apply` を `write_tx` に寄せた後）。
- 計画の check 3: `cargo clippy --workspace -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。
- 範囲 check（計画の `scope: true` の command）→ exit 0。
- `bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` → exit 0（verdict=pass、new 0・worsened 0。store module の本体の行 16886）。

## 2 回目の run（check 2 の不合格の確認）

- 1 回目の run の後、celeris の check 2（`cargo clippy --workspace -- -D warnings && cargo fmt --all -- --check`）が
  `exec failed: io error: No such file or directory (os error 2)` で落ちた。check 0・1・3 は通り、check 2 だけ出力の log が作られて
  いない。clippy の command は重い検査として host の検査の枠（`task_worker::check_slots`）を取ってから `sh -c` で走るので、
  失敗は cargo の出力ではなく枠の取得か spawn の段で起きた（cargo は走っていない）。成果の不具合ではない。
- 同じ cwd で同じ command を `sh -c` で流し直した → exit 0。check 0・1 の試験も流し直した → すべて exit 0
  （race の 2 件 2 passed、task-ops 673 passed、task-dispatch 170 passed、task-api 80 passed、task-core 21 passed）。
  成果のコードは 1 回目の run の commit から変えていない。

## 未解決・引き継ぎ

- `bash scripts/dev/test-affected.sh` は流していない。task-dispatch の `needed_before_hold_race_release_answer`・`_release_withdraw`・
  `_decision_hold` は fix-release・fix-decide が直すまで落ちる。統合（integrate-race）で同じ段に取り込む。
- `hold::hold_promotions` は `promotions`（dispatch gate）と `external_deps::settle_external` が使うので残る（fix-tick の範囲）。
  後からの採用はもう使わない。
- `store/mod.rs` の module doc は `execution_plan_adopt_tree`/`tree_adopt_apply` を名前で挙げる（範囲の外。名前は残っているので誤りではない）。
