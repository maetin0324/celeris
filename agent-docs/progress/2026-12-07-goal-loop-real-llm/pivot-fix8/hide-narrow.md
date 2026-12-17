---
title: pivot-fix8 hide-narrow — 置き換えた要素の違反を、同じ要素の他の欄を読む規則だけ要素ごと隠す
tasks: [01M9Z1XY8X1MKDSJEQMCE2E082]
status: done
completed: 2026-12-17
updated: 2026-12-17
---
# pivot-fix8 hide-narrow（WU、ADR 付記 pivot-fix8 D2 の補記）

完了日: 2026-12-17。`task_core::strategy::hidden_by` の隠す範囲を規則ごとに決め直した。`Stale` と `OtherProject` の、証拠の要素の中の
参照の違反は、同じ要素で serde の必須の欄が欠けても 1 回の検査で返るようになった。規則ごとの扱いと理由の表は ADR
`agent-docs/adr/2026-12-07-goal-loop-real-llm-loop.md` の付記 pivot-fix8 D2 の末尾の「D2 の補記（hide-narrow）」にある。

基準は `$CELERIS_WU_BASE`（この WU の base）。commit は件名で挙げる:

- 「hide-narrow repro: 同じ証拠の要素で observed_at の欠けと別の案件・編集された発言の参照が並ぶ文書の試験を足す（直す前は 2 件が隠れて落ちる）」
- 「hide-narrow fix: 置き換えた要素の違反を、同じ要素の他の欄を読む規則だけ要素ごと隠す（Stale・OtherProject も置き換えた欄の下と上だけ）」
- 「hide-narrow record: 」（ADR の補記とこの記録）

## 実装前 brief

1. 根本原因: `hidden_by`（`crates/task-core/src/strategy/mod.rs`）は、`Rule::SourceMissing` 以外の規則の違反を、例に置き換えた欄を含む並びの
   要素の下で全部隠した。要素ごと隠す理由は「例の値が同じ要素の他の欄の検査を変える」ことだが、同じ要素の他の欄を読まない規則の違反も隠れ、
   次の返しに回った。症状は書き手への返しの回数の増加（付記 pivot-fix8 (b)）。
2. 責務 owner: `task_core::strategy` の `hidden_by`（意味の検査の違反を例の値への違反として捨てる判定）。
3. 既存の再利用先: 検査の表 `CHECKS` と各 `check_*`、`Rule` の列挙。試験は `strategy/tests/violations.rs` の helper（`sha`・`cited_now`・
   `V2_KEEPS`）と本体の `record_context`・`document_as_checked`・`previous_versions`・`lookup_references`（dispatcher の承認の要求の検査と同じ組み方）。
4. 選択肢: (A) 規則ごとに「並びの要素の中の違反を同じ要素の他の欄から決めるか」を全部の `Rule` を書く match（`reads_element`）に置く（採用。規則を
   足すと match が compile で知らせる）。(B) `hidden_by` の match に狭める規則だけを足し、残りを `_` で要素ごとにする（却下: 新しい規則の扱いを
   決めずに通る）。(C) 違反ごとに読んだ欄を持たせる（却下: `Violation` の型と全部の検査の関数が変わる。objective は規則ごとの見直し）。
5. 新しい状態・分岐・fallback・port: 無し。`reads_element`（規則 → 真偽の純関数）を足し、`hidden_by` の分岐をそれに置き換えた。
6. 撤去対象: `hidden_by` の `Rule::SourceMissing` だけの分岐（`reads_element` に置き換えた）と、それを説明した doc comment の段落。
7. 不変条件: 例の値への違反は返さない（同じ要素の他の欄を読む規則は要素ごと隠す。試験
   `returned_reason_next_run_all_violations_rules_reading_the_element_stay_hidden`・既存の `strategy_review_contract_missing_fields_rejected`）。
   読まない規則の違反は同じ 1 回の検査で返る（`returned_reason_next_run_same_element_serde_stale_and_other_project`・
   `returned_reason_next_run_all_violations_same_element_serde_and_source_missing`）。型に合う文書の結果は変わらない（既存の `strategy_*` の試験）。

## 規則ごとに確かめた結果（要点。表は ADR の補記）

- 要素ごと隠す: `Shape`（仮説の `evidence` が `id` を、候補の `rejected_by`・`experiment` が `state`・`hypotheses`・`cost` を読む）、`Limit`（候補の
  `rejected_by` の件数が `state` を読む）、`UnsupportedClaim`（仮説の `confidence` が `id` を指す証拠を読む）、`RefuteRemoved`・`RevisitRejected`
  （要素の全部の欄を比べる。候補の `selected` は `state` を読む）。
- 狭めて効果があるもの: `SourceMissing`（repair-1 で済み）、`Stale`・`OtherProject`（要素の中の違反は参照 1 件だけを読む）。
- 狭めても効果が無いもの: `Secret`・`ContentHash`（path が根 `""`）、`StateNotWritable`・`Actor`・`Consent`・`Unapproved`・`Outbound`・`Supersedes`・
  `Idempotency`（path が並びの要素の中に無い）。objective が候補に挙げた `Secret`・`ContentHash` は狭めても結果が変わらない。`Limit` は上のとおり
  `state` を読むので要素ごと隠すままにした。

## 証拠（提出時の HEAD で実行）

- 直す前（commit「hide-narrow repro: 」の時点、`hidden_by` は base のまま）:
  `cargo nextest run -p task-core -E 'test(returned_reason_next_run_)'` → exit 100、9 件中 1 件が失敗。
  失敗は `returned_reason_next_run_same_element_serde_stale_and_other_project` で、返った違反は
  `{(Shape, "evidence[0].observed_at"), (SourceMissing, "evidence[0].source")}` の 2 件だけ。期待の
  `(OtherProject, "evidence[0].references[0]")` と `(Stale, "evidence[0].references[2]")` が要素ごと隠れた。
- 守りの試験の確かめ（一時の変更。commit していない）: `hidden_by` で `Shape` 以外を狭めると
  `returned_reason_next_run_all_violations_rules_reading_the_element_stay_hidden` と `strategy_review_contract_missing_fields_rejected` が落ちた
  （`(Limit, "candidates[0].rejected_by")`・`(RevisitRejected, "candidates[0].selected")` が返る）。`Shape` と `UnsupportedClaim` を狭めると同じ試験が
  落ちた（`(Shape, "hypotheses[0].evidence")`・`(UnsupportedClaim, "hypotheses[0].confidence")` が返る）。元に戻した。
- 直した後: 下の表。

| command（提出時の HEAD で実行） | 結果 |
|---|---|
| `cargo nextest run -p task-core -E 'test(/strategy/)'`（violations.rs・hint・review・tests.rs を含む） | exit 0（73 passed） |
| `cargo clippy -p task-core --all-targets -- -D warnings` | exit 0 |
| `cargo fmt --all -- --check` | exit 0 |
| `sh scripts/dev/check-doc-links.sh && sh scripts/dev/check-adr-numbers.sh && sh scripts/dev/progress-index.sh --check` | exit 0 |
| `sh "$CELERIS_WU_SCOPE_PATHS"` | 変えた path は objective の 4 file だけ |
| `bash scripts/dev/test-affected.sh`・`cargo clippy --workspace -- -D warnings` | この run では流していない（task-core の変更でほぼ全 crate が対象になり、nextest だけで約 18 分かかる。run の壁時計 2700 秒に検査の待ちを含めて収まらない。工程の統合と final review の criterion 0 が流す） |

## 試験

- `returned_reason_next_run_same_element_serde_stale_and_other_project`（task-core `strategy/tests/violations.rs`）: v2-keeps-refute の `evidence[0]` で
  `observed_at` と `source` を消し、参照 0 を別の案件の成果物、参照 2 を引いた後に編集された chat の発言とする。文脈は `record_context` に
  `document_as_checked` から引いた鎖と参照を足したもの。1 回の `validate_document` で Shape・SourceMissing・OtherProject・Stale の 4 件が返る。
- `returned_reason_next_run_all_violations_rules_reading_the_element_stay_hidden`（同じ file）: 候補 0 の `state` の欠け（例 `rejected`）と、
  確かめた仮説 0 の `id` の欠け（例 `h-cycle-edges`）で、例の値への違反が返らない。直す前も pass する（狭めすぎを検出する守りの試験）ので、
  名前は `returned_reason_next_run_all_violations_` にした。
- 既存の試験で検出できない理由: repair-1 の試験が同じ要素に並べるのは出典の欠けだけで、別の案件・編集された発言の試験（`strategy_contract_*`）は
  型の誤りの無い文書しか見ない。候補の `state` を欠かす既存の試験の候補は選ばれておらず、仮説の `id` を欠かす試験は無いので、`Limit` 以外の要素ごとの
  規則を狭める誤りを検出できない。

## 未解決事項

- `Limit` と `Shape` には、要素の他の欄を読まない検査（例 証拠の `statement` の長さ、`observed_at` の形）もある。規則の単位で要素ごと隠すので、
  同じ要素で serde の必須の欄が欠けると、それらの違反は次の返しに回る。規則より細かく分けるのはこの WU の範囲の外とした。
- `RefuteRemoved`（`evidence.<id>`）と `RevisitRejected` の前の版との比較（`candidates.<id>`）は path が並びの添字を持たないので、要素ごと隠す扱いでも
  隠れない。例 前の版の反証の証拠で `observed_at` を消した文書は、型の誤りと一緒に「反証の証拠を消したか書き換えた」も返る（commit しない一時の試験で `{(Shape, "evidence[1].observed_at"), (RefuteRemoved, "evidence.e-pilot-refute")}` を確かめた。base からの挙動で、
  この WU では変えていない）。書き手が欠けた欄を前の版の値で埋めれば両方とも消える。

## 提案

- 無し。
