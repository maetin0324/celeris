---
title: adr-note — ADR 2026-11-21・2026-11-18 に返す承認の要求の例外の付記、付記 pivot-fix4 D3 に key の占め方の 2 点
tasks: [01M9HW5CJNFFKVQNSQNE0C1HJB]
status: done
completed: 2026-12-11
updated: 2026-12-11
---
# adr-note（WU、pivot-fix4）

結論: 計画 v3 の設計 review の advisory（removal_missing 2 件）を文書だけで直した。ADR 2026-11-21 と 2026-11-18 の末尾に
`## 付記 2026-12-11（pivot-fix4）: 文書の検査で返す戦略の承認の要求` を足し、ADR 2026-12-07-goal-loop-real-llm-loop の付記 pivot-fix4 の D3 に
2 点（key を占める記録、同じ path の書き直し）を足した。code・skill・試験は変えていない。新しい ADR の file は作っていない。
実 LLM の run は起こしていない。本番に触れていない。基準は `$CELERIS_WU_BASE`。

## 確かめた code の関数

- `task_core::strategy::counts_record`（`crates/task-core/src/strategy/records.rs`）: byte 列が `None`（読めない）なら数える。byte 列の sha256 が
  記録の sha256 と違えば数えない（同じ path の書き直しで書き換わった記録）。同じなら `parse_document` が文書を返すときだけ数える。
- `task_core::strategy::record_sha256s`（同じ file）: `counts_record` が数える記録の sha256 だけを返す。
- `task_core::strategy::approval_request`（同じ file）: key が問いの版の `strategy-approve-v<n>` で、問いが文書の name と sha256 を 1 回ずつ書く
  決定なら問いの文書を返す。状態・回答は見ない。
- task-ops `project_snapshot::strategy_approval::document_violations`（`strategy_document_violations` が呼ぶ）: `record_sha256s` で絞った記録の
  sha256 に、同じ案件・同じ `strategy_id`・同じ版の `approval_request` の sha256 を足す。`human_approval` は `latest_approved` にだけ使う。
- 比べた base: pivot-fix4 の前の同じ file（親 task のブランチとの merge base、pivot-fix3 の統合の後）は、記録の sha256 を全て入れ、決定からは
  `human_approval` が `Ok` の版の sha256 だけを足していた。
- 例外の範囲の確かめ: `strategy_approval::verify` は key が `strategy-approve-v` で始まる要求だけを照らす。`Err` は `celeris.strategy/1` の違反のほか、
  問いが文書の name・sha256 を書かない・その成果物や file が無い（`source_missing`）・store の誤りでも返る。
  `task_core::decision::prepare_worker_decisions_verified` は形・指す先・key の検査を通った要求だけに `verify` を呼び、`Err` を `returned` に入れる。
  atomic の返しは `task_core::decision::return_to_writer`（`tree_units.rs` の `hold_or_return` から）、leaf の返しは task-dispatch
  `run_settlement::return_to_writer`（`run_settlement/work_unit.rs`）、outcome の文は `task_core::decision::returned_outcome`。

## 足した文の要旨

- ADR 2026-11-21（D1 の fail closed）: 例外の範囲（上の `verify` で落ちた `strategy-approve-v<n>`）、atomic は task を ready・leaf は check の後の
  WU の retry、形の誤り・計画に無い unit・他の key は今どおり `rejected`、D1 の「進行の 1 行だけ・何も残さない」は返した run の task が done に
  ならず書き手が `celerisctl strategy check` の exit 1 で知ることで守る、付記 D4・D7 への link。
- ADR 2026-11-18（D1 のまとめの決定）: 同じ範囲と返し方。D2 で選ばなかった「worker に書き直させる」方式をこの範囲だけで使うこと、
  D2 の懸念（人が知らない・予算）への答え（出す前の検査と既存の上限）、付記 D4・D7 への link。
- 付記 pivot-fix4 D3: (a) key を占める記録。pivot-fix4 の前は人が承認した承認の要求の sha256 だけを足し、今は同じ版の承認の要求の決定の
  sha256 を「開いた・答えたを問わず」足す（`document_violations`・`approval_request`・`human_approval`）。(b) 同じ path の書き直しで
  「書き換わった記録」は `counts_record` が数えず、`record_sha256s` はその sha256 を返さない。

## objective の説明と code の違い

- objective は base を「`git merge-base HEAD main`」と書く。その commit（main の goal-loop 子 8 の統合）には
  `crates/task-ops/src/project_snapshot/strategy_approval.rs` が無い（pivot-fix2 の fix-doc-type で作られた）。人が承認した要求だけを足す挙動は
  親 task のブランチとの merge base（pivot-fix3 の統合の後、`git merge-base HEAD celeris/01M985CY47M9DDTT43VJNZPJYG`）の同じ file にある。
  ADR には「pivot-fix4 の前（pivot-fix3 の直しの後）」と書いた（main に入ると `git merge-base HEAD main` は動く基準になるため）。
- 例外の範囲: objective は「落ちた理由が戦略の文書の検査〈celeris.strategy/1〉だけのもの」と書く。code の `verify` は、問いが文書を指さない・
  成果物や file が無い・store の誤りも同じ `Err` にして返す。ADR には「戦略の文書の検査（`strategy_approval_check`。`validate_document` と、
  問いが指す成果物と file の照合）だけで落ちたもの」と書いた。
- task-api `cos/strategy_gate.rs` は記録を `record_sha256s` で絞るが、決定からは今も人が承認した版（`human_approvals`）の sha256 だけを足す。
  D3 の (a) の bullet の末尾にこの 1 文を書いた。

## 提出時の HEAD の検査

提出時の HEAD で実行した（基準は `$CELERIS_WU_BASE`）。

- `sh scripts/dev/check-doc-links.sh`: exit 0（`check-doc-links: ok`）
- `sh scripts/dev/check-adr-numbers.sh`: exit 0（`ok (496 files)`）
- `sh scripts/dev/progress-index.sh --check`: exit 0
- `sh "$CELERIS_WU_SCOPE_PATHS"`: exit 0。変えた path は ADR 3 件とこの記録の 4 件だけ。`git diff --name-only $CELERIS_WU_BASE -- crates/ web/ scripts/ skills/ .claude/ tests/` は 0 行
  （code・skill・試験の差分なし）
- `bash scripts/dev/test-affected.sh`: exit 0（`試験対象の変更なし（docs のみ等）`、`repo_health_gate: all checks passed`）
- `cargo clippy --workspace -- -D warnings`: exit 0
- `cargo fmt --all -- --check`: exit 0

## 未解決事項

- 付記 D3 の「`key_sha256s` を作る全ての読み手がこの関数を使う」の列挙は、task-dispatch `cos_context/discussion_files.rs` と task-api `publish.rs` を
  含む。code ではこの 2 つは `record_sha256s` を使わない（理由は記録 fix-key.md:
  discussion_files は `validate_document` を通った file だけを記録し、publish は manifest の型）。この WU の objective の範囲（2 点を足す）の外なので
  D3 のその文は直していない。

## 提案

- 付記 D3 の読み手の列挙を code に揃える（`record_sha256s` を使うのは task-ops `strategy_approval.rs`・`celerisctl strategy check`・task-api
  `cos/strategy_gate.rs`。discussion_files・publish は使わない理由つきで分ける）。reclose か次の文書の直しで行う。
