---
title: pivot-fix2 — 型に合わない戦略の文書が承認の決定に進む不具合と、起動しなかった reviewer の run の usage を欠測に数える不具合の修復
tasks: [01M9FNCG7NAJV1PSEMR3D7GC60]
status: done
updated: 2026-12-10
completed: 2026-12-10
---
# pivot-fix2 — 戦略の文書の型と、起動しなかった reviewer の run の usage の修復

完了日: 2026-12-10

人の指示（rmaeda、2026-12-10 09:40Z、operator の取り次ぎ「直してから流し直す」）で、実 LLM の C11 の pivot の再試行
（2026-12-10 05:57Z〜07:57Z、作業 tree の HEAD は commit「integrate wu/trial-cos-cap (phase standin)」、raw は
`/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm-pivot-stopped-20261210T0557Z`）を exit 3 で止めた 2 つの不具合を直した。
基準は `git merge-base HEAD main`（この記録の unit closeout は `$CELERIS_WU_BASE`）。実 LLM の run は起こしていない。本番に触れていない。
C11 の fixtures・oracle・`check_outcome.py`・`pilot_gate.py`・評価器の prompt・rubric の合格線・`approval-item5.json` は変えていない
（`git diff --stat` を task の最初の commit の親と HEAD で取り、`tests/fixtures/long-horizon`・`pilot_gate.py`・`check_outcome.py`・`approval-item5.json`・
`scripts/dev/goal-loop-eval` は差分 0）。

## 結論
- (1) 型に合わない戦略の文書（候補の `rejected_by` が文字列など）の承認の要求 `strategy-approve-v<n>` は決定にならず、`validate_document` の違反が
  書いた run に返る。driver の人の代役は、並びでない `rejected_by` を `rejected_by_not_list`（`no_refute_evidence` と別）で答えない。
- (2) 起動しなかった reviewer の run（ADR 2026-12-09-unlaunched-reviewer-run-usage の D1）の usage は cache の 2 欄も 0 になり、`driver.py` の
  `collect_usage` と `pilot_gate.py`（変えていない）は欠測に数えない。
- 再現の試験（Rust 3 件・Python 1 件、下の表）は直す前に assert で落ち、直した後は通る。LLM 0 の stub の E2E
  `test-strategy-pivot-stub.sh` は提出時の HEAD で exit 0（予算の guard で止まらず、代役が `strategy-approve-v2` に approve で答えた）。
- 実 LLM の pivot の再試行はまだ流していない。流すのは人（運用者）で、手順は [runbook.md](runbook.md) の『pivot の再試行』。

## 2 つの不具合
### (1) 戦略の文書の型
- 実データの形: CoS が書いた v2（`strategy/c11-pilot/v2.json`）は、v1 の selected の候補 `raise-write-size` の `rejected_by` を並びでなく文字列
  `"ev-root-write-size"` で書いた（task の目的の記述。v2 の文書の file は raw に無く、手元では確かめていない）。
  `celeris.strategy/1` の型（`crates/task-core/src/strategy/mod.rs` の `Candidate.rejected_by: Vec<String>`）に合わないが、決定 `strategy-approve-v2` が立った。
  raw の `ops/<trial>.json` には step `strategy_v2_unanswered`（at 371.6、reason `no_refute_evidence`）がある。
- 原因: 決定を作る経路（`Dispatcher::worker_decisions` → `task_core::decision::prepare_worker_decisions`）が、承認の要求の指す文書を読まず検査しなかった。
  driver の代役の `strategy_v2_refusal` は `old.get("rejected_by") or []` をそのまま回し、文字列を 1 文字ずつ証拠の id として読んで
  `no_refute_evidence` を返した（型の違反と反証の証拠の無さを区別しなかった）。
- 直した owner:
  - `task_core::decision` の検証に `verify` の 1 段を足した（`prepare_worker_decisions_verified`）。`worker_decisions`（`tree_units.rs`）は task-ops の
    `project_snapshot::strategy_approval_check` を渡し、これが文書を読んで既存の `validate_document`（`Intent::Record`）を当てる。違反のある要求は
    既存の「受け付けなかった要求」の経路（まとめの決定 key `rejected`）に入り、書いた run に理由が返る。新しい検査は作っていない（unit fix-doc-type）。
  - CoS の `task.create` の gate・publish manifest の検査・承認の要求の照合が同じ参照の読み手を持っていたので、task-ops の
    `project_snapshot/strategy_refs.rs` の `RefReader` 1 か所に寄せ、task-api の `strategy_gate.rs` の `Reader` を消した（unit dedupe-gate）。
  - `driver.py` の `strategy_v2_refusal` は並びでない `rejected_by` に `("rejected_by_not_list", None)` を返す。受け付けなかった要求のまとめの決定
    （key `rejected`・`rejected-<数>`）には答えず、op `rejected_unanswered` を決定ごとに 1 回書く（unit fix-driver）。

### (2) 起動しなかった reviewer の run の usage
- 実データの形: 試行 1 の reviewer の run 3 件の `runs.usage_json` が `{"input_tokens":0,"output_tokens":0,"cost_usd":0.0}`（cache の欄が無い）。
  raw の `pilot-budget.json` は `stopped_by` `usd_missing`、試行の `missing` は `collect_usage=cache_missing:3,…`、`usd_spent` 0.0 で、試行 2 の前に止まった。
- 原因: D1 の枝（`review_verdict.rs` の `on_review_finished`）が cache の 2 欄を `None` で書き、`Usage` の serde は `None` を JSON に出さない
  （`skip_serializing_if`）。`driver.py` の `collect_usage` と `pilot_gate.py` は cache の欄の無い usage を `cache_missing` に数える。
- 直した owner: D1 の枝が `cache_read_tokens: Some(0)`・`cache_creation_tokens: Some(0)` を書く。LLM を呼んでいないので 0 が事実。
  `pilot_gate.py` は変えていない（runbook の規則で、pilot の途中で `pilot_gate.py` を直すと後の試行を real_llm に数えない）。起動した後に止めた run の
  `usage: None`（費用不明）は変えていない（不変条件 `budget-unknown-cost-stops`）（unit fix-zero-cache）。

## 再現の試験と直す前後の結果
| 試験 | 守ること | 直す前 | 直した後（提出時の HEAD） |
|---|---|---|---|
| Rust `strategy_doc_type_string_rejected_by_makes_no_approval_decision`（`crates/task-dispatch/src/dispatcher/tests/strategy_doc_type.rs`） | `rejected_by` が文字列の v2 の承認の要求は決定にならず、run の id と「expected a sequence」を含む event が出る | fail（`strategy_doc_type.rs:485`「a document that does not match celeris.strategy/1 must not become strategy-approve-v2」、open の決定の行が 1 件） | pass |
| Rust `strategy_doc_type_valid_v2_still_makes_approval_decision`（同じ file） | 型に合う v2 は今までどおり決定になる | pass | pass |
| Rust `review_unlaunched_reviewer_cache_zero_usage`（`review_unlaunched_reviewer.rs`） | D1 の `runs.usage_json` が cache 0 つきの 5 欄 | fail（left `{"cost_usd":0.0,"input_tokens":0,"output_tokens":0}`） | pass |
| Python `test_rejected_by_not_list_string_v2`（`test_driver_standin.py`） | 代役は並びでない `rejected_by` を `rejected_by_not_list` で答えない | fail（`AssertionError: Tuples differ: ('no_refute_evidence', None) != ('rejected_by_not_list', None)`） | pass |
| Python `UnlaunchedReviewerUsage` 2 件（`test_driver_usage.py`）・2 件（`test_pilot_gate.py`） | 修復後の D1 の行は欠測でなく 0 を足す。修復前の形は `cache_missing` | （unit fix-driver で足した。修復後の行を数える試験） | pass |

直す前の失敗の出典:
- 記録 [repro-rs.md](pivot-fix2/repro-rs.md)・[repro-py.md](pivot-fix2/repro-py.md)。
- WU の check の log `/local/celeris/data/workspaces/01M9FNCG7NAJV1PSEMR3D7GC60/work-unit-checks/`:
  - `repro-py/1796896783775-0.log`（2026-12-10 09:59Z）と `repro-py/1796897074050-0.log`（10:04Z）: `test_rejected_by_not_list_string_v2` が上の
    AssertionError で FAIL（`Ran 1 test`、`FAILED (failures=1)`）。`1796896783775-1.log` は `-k strategy_v2` が `NO TESTS RAN`（試験名を揃える前）。
    `1796897074050-1.log` は名前を揃えた後で `Ran 7 tests`・`OK`。
  - `repro-rs/1796898195282-0.log`（10:24Z）: nextest `2 tests run: 0 passed, 2 failed`（上の 2 件）。`-1.log` は型に合う v2 の試験が `1 passed`。
- 段の統合の log `/local/celeris/data/workspaces/01M9FNCG7NAJV1PSEMR3D7GC60/integration-checks/integrate-repro/` の最初の試行
  （file 名 `1796898532368-*.log`、2026-12-10 10:28:52Z〜10:50:46Z）:
  - `-0.log`: Python の `test_rejected_by_not_list_string_v2` が同じ AssertionError で FAIL。
  - `-2.log`: nextest `2 tests run: 0 passed, 2 failed`（`review_unlaunched_reviewer_cache_zero_usage`・`strategy_doc_type_string_rejected_by_makes_no_approval_decision`）。
  - `-5.log`（repo の検査 `test-affected.sh`）: nextest `9078 tests run: 9076 passed (11 slow), 2 failed, 36 skipped`。落ちたのは同じ 2 件。repo health は
    `verdict=pass`。この fail で計画 v1 の統合が通らなかった。
- 同じ dir の 2 回目の試行（`1796912531550-*.log`、14:22:17Z〜15:09:27Z。修復を同じ段に入れた後）: `-12.log` の `test-affected.sh` は nextest
  `9078 tests run: 9078 passed (11 slow), 36 skipped`、repo health `verdict=pass`。

## 計画の経緯
- 計画 v1: 段 repro（repro-rs・repro-py）→ 段 fix（fix-zero-cache → fix-doc-type → fix-driver）→ 段 close（closeout）。段 repro だけの統合は、repo の検査
  `test-affected.sh` が再現の Rust の試験 2 件の fail で落ちて通らなかった（上の最初の試行）。直す前に落ちる試験だけの段は統合を通れない。
- 計画 v2: 修復の 3 leaf を段 repro に移し、再現と修復を同じ統合で取り込む形にした。done の repro-rs・repro-py の check は「落ちること」から
  「通ること」（expect 0）の形に替えた。
- 計画 v3: fix-zero-cache の範囲 check に `crates/task-dispatch/src/dispatcher/tests/review_unlaunched_reviewer.rs` を足した。既存の試験の helper
  `zero_usage()` が旧い D1 の値（cache `None`）を固定していて、直さないと既存の試験が落ちるため（記録 [fix-zero-cache.md](pivot-fix2/fix-zero-cache.md)）。
- 計画 v4: fix-doc-type の範囲 check に `crates/task-ops/src/project_snapshot\.rs$`（module の宣言と `pub use` の 2 行）を足した。fix-doc-type が
  task-ops に置いた参照の読み手が CoS の gate（task-api の `strategy_gate.rs` の `Reader`）と同じ処理を持ったので、leaf dedupe-gate を足して
  1 か所に寄せた（task-api・task-ops の crates の合計で +402 / −508、記録 [dedupe-gate.md](pivot-fix2/dedupe-gate.md)）。fix-driver は代役が
  `rejected` の決定に答えず op `rejected_unanswered` を書く形にした。

## 変更（commit の件名。基準は git merge-base HEAD main）
- `pivot-fix2 repro-py: driver の代役が並びでない rejected_by を文字ごとに読む不具合の再現の試験 test_rejected_by_not_list_string_v2`
- `pivot-fix2 repro-py: (1) 節の試験 7 本の名前に test_strategy_v2_ を付け、計画の check -k strategy_v2 がそれらを選ぶようにする`
- `pivot-fix2 repro-rs: 型の合わない v2 の承認の決定と、起動しなかった reviewer run の usage の cache 欄の再現の試験`
- `pivot-fix2 fix-zero-cache: 起動しなかった reviewer run の usage の cache の 2 欄を既知の 0 にし、ADR に付記を足す`
- `pivot-fix2 fix-zero-cache: on_review_finished の行を base から増やさない（不要な block を外す）、記録に範囲 check の誤りを書く`
- `pivot-fix2 fix-doc-type: 承認の要求 strategy-approve-v<n> は指す戦略の文書が照合を通るときだけ決定にし、違反を書いた run に返す`
- `pivot-fix2 fix-doc-type: 承認の要求の文書の照合を task-ops の project_snapshot に移し、dispatcher の module の行を増やさない（cap の計算を task_core::decision に移す）`
- `pivot-fix2 fix-driver: 代役は並びでない rejected_by を rejected_by_not_list で答えず、rejected の決定に op rejected_unanswered を書く。D1 の usage を欠測に数えないことの試験`
- `pivot-fix2 dedupe-gate: 戦略の文書の参照の読み手を task-ops の RefReader 1 か所に寄せ、CoS の gate・publish の重複を消す`
- `pivot-fix2 closeout: 記録 pivot-fix2.md と runbook の確認 4 に pivot-fix2 の有無の確認を足す`
- `pivot-fix2 closeout: 記録に test-affected と文書の検査の結果を書く`
- 他は各 leaf の記録の更新と、統合の commit `integrate wu/repro-py (phase repro)`・`integrate wu/repro-rs (phase repro)`・
  `integrate wu/dedupe-gate (phase repro)`・`integrate wu/fix-driver (phase repro)`。

ADR の付記: [ADR 2026-12-07-goal-loop-real-llm-loop](../../adr/2026-12-07-goal-loop-real-llm-loop.md) の付記 2026-12-10（unit pivot-fix2）（決定の検査、
`rejected_by_not_list`・`rejected_unanswered`、D1 の usage の数え方）、[ADR 2026-12-09-unlaunched-reviewer-run-usage](../../adr/2026-12-09-unlaunched-reviewer-run-usage.md)
の付記 2026-12-10（unit pivot-fix2）（D1 の cache の 2 欄を 0）。

## leaf の記録
- [repro-rs.md](pivot-fix2/repro-rs.md) — Rust の再現の試験
- [repro-py.md](pivot-fix2/repro-py.md) — Python の再現の試験
- [fix-zero-cache.md](pivot-fix2/fix-zero-cache.md) — D1 の usage の cache の 2 欄を 0
- [fix-doc-type.md](pivot-fix2/fix-doc-type.md) — 型に合わない文書の承認の要求を決定にしない
- [dedupe-gate.md](pivot-fix2/dedupe-gate.md) — 参照の読み手を task-ops の `RefReader` に寄せる
- [fix-driver.md](pivot-fix2/fix-driver.md) — 代役の `rejected_by_not_list`・`rejected_unanswered` と usage の試験

## runbook の『pivot の再試行』
fix-driver が [runbook.md](runbook.md) の『pivot の再試行』の実行前の確認 1 に (a)（D1 の usage を欠測に数えない）・(b)（型に合わない文書は承認の決定にならない）と
「op `rejected_unanswered` が出たときの運用者の手順」を、『流した後に見るもの』に step `rejected_unanswered` を書いたことを確かめた。
確認 1 の「作業 tree の HEAD が pivot-fix2 を含むことを確かめてから流す」に command が無かったので、この unit で確認 4 に `git grep` の 3 行
（`review_verdict.rs` の `cache_read_tokens: Some(0)`、`tree_units.rs` の `strategy_approval_check`、`driver.py` の `rejected_unanswered`）を足した。
起動の形・上限・費用の累計の手順は変わらない（`real-llm*/pilot-budget.json` の和に 05:57Z の再試行の `usd_spent` 0.0 も入る）。

## LLM 0 の stub の E2E（提出時の HEAD で実行）
`bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "${TMPDIR:?TMPDIR unset}/pivot-stub"` → **exit 0**（2026-12-10 15:43:33Z〜15:47:18Z、launcher の
wall 225 秒、試行の wall 149 秒）。
- `end=achieved`・phase `achieved`・root の状態 `failed,done`・goal_grader の o1 `reached`。
- rules: `pc/outcome-open`・`pc/review-failed/strategy-replan`・`pc/checkpoint/evaluate`・`pc/checkpoint/act`・`pc/review-failed/strategy-next`・
  `pc/reach-record`・`pc/resume/question`・`pc/achieved`。**予算の guard（`pc/guard/budget`）は無く**、`pilot-budget.json` の `stopped_by` は null
  （stub の harness は USD を持たないので試行の `usd` は null、`missing` は `collect_usage=tier=stub,usage.usd=null`）。
- **代役が `strategy-approve-v2` に答えた**: op `strategy_v2`（at 106.7、`option` `approve`、`by` `human:pilot`、`selected_from` `raise-write-size`、
  `selected_to` `defer-dir-fsync`）が試行 2 の root（at 137.4 で現れた）より前。`standin` は `answered` 1・`unanswered` 0。op `rejected_unanswered` は無い。
- facts の invocations 22 件のうち cache の欄の無い usage は 0 件。起動しなかった reviewer の run の 3 件は
  `{"input_tokens":0,"output_tokens":0,"cache_read_tokens":0,"cache_creation_tokens":0,"cost_usd":0.0}`（修復後の D1 の形）。
- launcher の log と summary.json の写しは run の成果物 dir の `pivot-stub/` に置いた。

## 実行したコマンドと結果（提出時の HEAD で実行）
下の結果は commit「pivot-fix2 closeout: 記録 pivot-fix2.md と runbook の確認 4 に pivot-fix2 の有無の確認を足す」の HEAD（stub の E2E・fmt・clippy・nextest・
Python はその commit の直前に流した。code・試験・script は同じで、違いはこの記録と runbook の 2 file だけ）で流した。その後の差分はこの記録の結果の行だけで、
最後の commit で test-affected と文書の検査を流し直した。
- `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$TMPDIR/pivot-stub"` → exit 0（上）。
- `cargo fmt --all -- --check` → exit 0。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo nextest run -p task-dispatch -E 'test(strategy_doc_type_) | test(review_unlaunched_reviewer_)'` → exit 0、`7 tests run: 7 passed, 2079 skipped`。
- `for t in scripts/dev/long-horizon-pilot/test_*.py; do python3 -I -W ignore::ResourceWarning $t; done` → 8 file とも exit 0・OK:
  `test_copy_goal_grader` 7・`test_driver_standin` 20・`test_driver_usage` 39・`test_pilot_budget` 23・`test_pilot_daemon` 11・`test_pilot_drain` 15・
  `test_pilot_effect` 21・`test_pilot_gate` 44（計 180）。`-k rejected_by_not_list`（`test_driver_standin.py`）・`-k UnlaunchedReviewer`
  （`test_driver_usage.py`・`test_pilot_gate.py`）も OK。
- `bash scripts/dev/test-affected.sh` → exit 0（154 秒）。対象の変更は文書だけ（「試験対象の変更なし（docs のみ等）」）で、Rust・web・Python の試験は選ばれない（Rust と Python は上の行で別に流した）。
  repo health は `verdict=pass`（`fail_grade=0`・`new=0`・`worsened=1`。worsened は optional の `dup.contract` で、未解決事項の `UsageError` の 1 件）、
  `doc.links`・`adr.numbers`・`progress.index`・`human-text`・`deps.cycle` は pass。health の道具の試験 `Ran 126 tests`・OK、`repo_health_gate: all checks passed`。
- `bash scripts/dev/check-doc-links.sh`・`bash scripts/dev/check-adr-numbers.sh`・`sh scripts/dev/progress-index.sh --check`・
  `sh scripts/dev/check-doc-layout.sh scripts/dev/docs-layout.tsv` → 4 つとも exit 0（`check-doc-links: ok`、`check-adr-numbers: ok (496 files)`、`progress-index --check: ok`、`check-doc-layout: ok`）。

## 未解決事項
- 実 LLM の C11 の pivot の再試行は未実施。人（運用者）が [runbook.md](runbook.md) の『pivot の再試行』で流す。その前に確認 4 の 7 行が `ok` になること
  （この task の branch が親 task の branch `celeris/01M985CY47M9DDTT43VJNZPJYG` に取り込まれた後）。
- 代役は受け付けなかった要求のまとめの決定（key `rejected`）に答えない。CoS が型に合わない文書をもう一度書くと、試行は上限の 7200 秒まで待ち、運用者が止めて
  人に返す（runbook の手順）。代役の規則を広げるかは人の決定。
- v1 の無い試行（old arm など）では、代役は `rejected` の決定を読まない（fix-driver の未解決）。
- 3 つの 1 行の helper `bare`（gate・publish・`strategy_refs`）と、gate の文書の読み（`crate::files::artifact_bytes`）と参照先の読み
  （`project_snapshot::artifact_bytes`）の違いが残る（dedupe-gate の未解決）。
- repo health の `dup.contract` の warning（python の `UsageError` が `pilot_budget.py` など 3 file）が worsened 1 として出る（fail 級ではない。task の
  branch の先行の commit 由来）。

## 提案
- CoS の手順 strategy-review が戦略の文書を書いた直後に、同じ `validate_document` の結果を CoS 自身に返す（今は承認の要求を出すときに初めて落ちる）。
  そうすれば CoS は承認の要求の前に文書を直せ、試行が `rejected` の決定で止まらない。変える範囲（CoS の手順か API か）は別の task で決める。
- `bare` の helper を task-core の `strategy` に 1 つ置く（dedupe-gate の提案）。

## 本番への移行
- config の欄・DB の migration・本番の config の書き換えは無い。
- D1 の usage の形（cache の 2 欄 0）は、release の昇格の後に新しく閉じる起動しなかった reviewer の run の行にだけ効く。既に閉じた行の `usage_json` は
  書き換えない（events は追記専用、DB の行も変えない）。
- 決定の検査（型に合わない戦略の文書の `strategy-approve-v<n>` を決定にしない）は、release の昇格の後に worker が出す決定の要求に効く。既に記録された
  決定の行は変えない。
- 本番の release・昇格は人の手順で行う（`scripts/selfdeploy/release.sh` と `verify.sh` の後、人が GUI の「リリース」画面で昇格する）。この task は本番の
  daemon・DB・config・release に触れていない。
- pilot の driver・試験・runbook の変更は一時 daemon・一時 DB だけで使うもので、本番の移行は要らない。
