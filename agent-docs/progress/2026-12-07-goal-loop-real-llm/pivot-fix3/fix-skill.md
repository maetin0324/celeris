---
title: fix-skill — CoS の skill に回答を待たない起票・genre を書かないこと・2 つの 422 の次の手を書く
tasks: [01M9GYPX19NPZQDVTP1KNT8RF6]
status: done
completed: 2026-12-11
updated: 2026-12-11
---
# fix-skill（WU、pivot-fix3）

結論: ADR [2026-12-07-goal-loop-real-llm-loop](../../../adr/2026-12-07-goal-loop-real-llm-loop.md) の付記 2026-12-10（pivot-fix3）D1・D2 を
CoS の skill `cos-operator` に写し、`metadata.version` を 9 から 10 に上げた。repro-api の `strategy_next_skill_` 2 件と
`cos_operator_skill_table_matches_allowed` は exit 0、文書の link の検査も exit 0。code（Rust・TS）は変えていない。LLM 0、本番に触れていない。

## 実装前 brief

1. 根本原因: skill の「案件の controller から戦略の次の版の依頼」の節（`strategy-review.md`）が、受信箱の root の失敗の件の回答は次の版の起票の条件でないことを書かず、
   手順 5 の「人の判断を待つ」を試行 1（seed 1）の CoS が失敗の件の待ちと読んだ。手順 2 は `parent` だけを書かせ、`project_id` と genre に触れていなかった（試行 2、seed 2）。
   拒否の表に D2 の 2 つの 422 の行が無く、CoS が 422 を読んで直す手が書かれていなかった。
2. 責務 owner: CoS の手順の正本 `config/skills/cos-operator/`（`strategy-review.md`・`operations.md` の起票の節・`project-controller.md` の 422 の一覧）。
3. 既存の再利用先: 前の節（checkpoint の replan）の手順 2・3 の形、operations.md の `repository_required` の「新しい idempotency_key で送る」の規則、
   試験 `strategy_next_skill_`（repro-api が置いた）と `cos_operator_skill_table_matches_allowed`。
4. 選択肢: (a) 表の各行に送り直しの key を書く、(b) 表の前置きに 1 回書く。表の他の code も同じく `rejected` の記録が key を持つので (b) を採った。
5. 新しい状態・分岐・fallback・port: 無し（文書だけ）。
6. 撤去対象: 手順 5 の「CoS は別の経路で続けず、人の判断を待つ」の、どの件を待つかを書かない文（guard の件と明記した文に替えた）。旧い規則の経路・config 欄は無い。
7. 不変条件: 次の版の依頼の節が「回答を待たず」「strategy-approve-v」「genre を書かない」を含む、表に 2 つの code の行がある（`strategy_next_skill_`）。
   operations.md の登録表は `ALLOWED` と一致する（`cos_operator_skill_table_matches_allowed`）。

## 変えたこと

- `config/skills/cos-operator/strategy-review.md`
  - 「案件の controller から戦略の次の版の依頼」の手順 2: 受信箱の root の失敗の件（やり直す・開き直す・諦める）の回答を待たずに起票すること、
    body に `"parent":"<root>"` と `"project_id":"<案件 ID>"` を書き genre を書かないこと（理由: 受け手の無い genre は 422 `project_cos_task_unroutable`）。
  - 手順 4: 起票の後に brief を書き、root の失敗の件を `waiting_on` に書かない。brief の更新だけで終えない。
  - 手順 5: 人の判断は決定 `strategy-approve-v<n>` で受け、CoS は root の失敗の件に答えずその回答を待たない。no-progress guard の件は root の失敗の件と別と書いた。
  - checkpoint の replan の節の手順 3（起票の置き場）に `project_id` を足した（作成は親から project_id を継がない。`crates/task-ops/src/add.rs` の `project_id: spec.project_id`）。
  - 「拒否の code ごとの次の手」: 前置きに送り直しの規則、表に `project_cos_task_needs_project`・`project_cos_task_unroutable` の 2 行。
- `config/skills/cos-operator/operations.md` の起票の節: 案件の thread の CoS の起票の 2 つの 422 と次の手、送り直しの key。登録表は変えていない。
- `config/skills/cos-operator/project-controller.md`: 分担の (2) に戦略を付けた root の review 不合格・grader 未達は strategy-review.md の節で受けること、
  「してはいけないこと（422）」に 2 つの code。
- `config/skills/cos-operator/SKILL.md`: `metadata.version` 9 → 10、表の strategy-review.md の行に次の版の依頼の場面。
- `config/skills/cos-operator/SOURCE.md`: Notes に 2026-12-10（version 10）の 1 行。

## idempotency_key の扱い（code で確かめた）

- `crates/task-api/src/cos/operations.rs` の操作の入口は、同じ thread・同じ `idempotency_key` の記録があり request hash が違えば 409 `chat_conflict`、
  同じなら既存の記録をそのまま返す（`operation_response` は 200）。
- 拒否も `OperationAudit::reject` → `cos_operation_apply` → `cos_operation_reject_locked` で同じ key の `rejected` の記録になる
  （`crates/task-core/src/chat/operations.rs` の `cos_operation_apply_at`）。D2 の 2 つの 422 も同じ `reject` を通る（ADR D2）。
- したがって表の他の code と同じく、直した body は新しい key（`-r<k>`）で送る。同じ key・同じ body は 200 で前の `rejected` の記録を返すだけで task は作られない。
  operations.md の `repository_required` の既存の文（「本文を補って新しい idempotency_key で送る」）と同じ規則。

## 版の値を固定する試験・config の例

- `cos-operator` の `metadata.version` を固定する試験・config の例は無い（`grep -rn 'version: "9"'` は SKILL.md だけ。照合の門
  `task_ops::cos_skill_gate::check` が版を比べるのは policy skill `cos-inbox-triage` と `[cos.triage] policy_version` で、`cos-operator` は file の有無と link だけ）。
- `docs/ops/project-controller.md` の「3. CoS の KB skill の版」は project-controller の release の時点（version 7）の確認の一覧で、version 8・9 の上げでも
  変えていない。この変更でも変えない。

## 証拠（提出時の HEAD で実行）

| 条件 | command | 結果 |
|---|---|---|
| 0 | `cargo nextest run -p task-api -E 'test(/^strategy_next_skill_/) \| test(cos_operator_skill_table_matches_allowed)'` | exit 0、3 tests run: 3 passed |
| 1 | `sed -n 6p config/skills/cos-operator/SKILL.md` | `  version: "10"` |
| 2 | `bash scripts/dev/check-doc-links.sh` | exit 0、`check-doc-links: ok` |
| repo | `bash scripts/dev/test-affected.sh` | 下の「repo の検査」 |
| repo | `cargo clippy --workspace -- -D warnings` | 下の「repo の検査」 |
| repo | `cargo fmt --all -- --check` | 下の「repo の検査」 |

直す前（base の repro-api の commit）の `strategy_next_skill_` 2 件は assert で落ちていた（記録 [repro-api.md](repro-api.md)）。

### repo の検査

- `bash scripts/dev/test-affected.sh`: exit 0（`test-affected: 試験対象の変更なし（docs のみ等）`、`repo_health_gate: all checks passed`）。
  config/skills の変更は test-affected の対象 crate に当たらないので、skill の file を読む試験は上の条件 0 の command で別に流した。
- `cargo clippy --workspace -- -D warnings`: exit 0。
- `cargo fmt --all -- --check`: exit 0。
- 追加で `cargo nextest run -p celerisctl -p celeris --lib -E 'test(/skill|operations_table/)'`: exit 0（1 passed）。celerisctl の
  `skill_allowed_rows`・`script_cos_wrapped_requests_match_the_operations_table` が読むのは operations.md の「## 除外する操作」より前の表で、この変更は触れていない。

## 未解決事項

- 本番 KB への取り込みは人が行う（`celerisctl skills import config/skills --name cos-operator --root <kb_root>`）。手順は closeout が pivot-fix3.md の『本番への移行』に書く。
- skill の文で API の挙動は変わらない。422 の実装は leaf fix-create、振り分け直しは leaf fix-reroute が持つ。

## 提案

無し。
