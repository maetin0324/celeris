---
title: dedupe-gate — 戦略の文書の参照の読み手を task-ops の 1 か所に寄せ、CoS の gate の重複を消す
tasks: [01M9FNCG7NAJV1PSEMR3D7GC60]
status: done
updated: 2026-12-10
---
# dedupe-gate（WU）

基準は `$CELERIS_WU_BASE`（task の branch の先端。done の fix-doc-type を含む）。`cos/operations.rs`・task-dispatch・Python・
task-core・ADR・試験の file は変えていない。gate の規則・API の応答・試験の期待値は変えていない。実 LLM は流していない。本番に触れていない。

## 結論
- 参照 1 件の引き方・成果物の参照の読み・鎖と参照を照合の文脈に入れる処理は、`crates/task-ops/src/project_snapshot/strategy_refs.rs` の
  `RefReader` の 1 か所だけになった。CoS の `task.create` の gate・publish manifest の検査（manifest の GET・署名の前の検査・案件の概要）・
  worker の承認の要求 `strategy-approve-v<n>` の照合の 3 つが共有する。
- `crates/task-api/src/cos/strategy_gate.rs` に `fn lookup`・`fn knowledge`・`fn chain`・`fn references` は無い（`struct Reader` ごと消した）。
- 行数（`wc -l`、base → HEAD）: `strategy_gate.rs` 519 → 328、`strategy_approval.rs` 286 → 157、`strategy_refs.rs` 0 → 221（新規）、
  `publish.rs` 374 → 378、`decisions.rs` 363 → 353、`handlers/project_overview.rs` 62 → 59。crates の合計は +402 / −508（純減 106 行）。

## 公開の形（task-ops）
`task_ops::project_snapshot::RefReader<'a>`（`RefReader::new(store, roots, knowledge_root: Option<&Path>)`）と型 `PointedArtifact`
（作った task の案件、file の今の byte 列）。メソッドは全て `Result<_, StoreError>` を返し、誤りの扱いは呼び出し側が決める。

| メソッド | 中身 |
|---|---|
| `task_project(id)` | task の案件（reader の中で 1 回だけ引く） |
| `produced(task, name)` | task の name の `ArtifactProduced`（記録の順） |
| `pointer(&ArtifactPointer)` | name・sha256 の一致する最後の `ArtifactProduced` の file を `project_snapshot::artifact_bytes` で読み、今の byte 列の sha256 も一致すれば返す |
| `lookup(project, &Reference)` | D3.4 の表の引き口（url・commit・task・artifact・chat・knowledge） |
| `fill_context(project, doc, &mut CheckContext)` | `ctx.chain` を `strategy::previous_versions`、`ctx.references` を `strategy::lookup_references` で埋める。store の誤りは最初の 1 件を返す |

`knowledge` の読み（path の検査・`knowledge::read_page`・front matter の scope）は `RefReader` の private のメソッド。`bare`（`sha256:` を除く）は
`pub(super)` で `strategy_approval.rs` が使う。

## 消した関数・移した関数
| 元 | 扱い |
|---|---|
| `task-api cos/strategy_gate.rs` の `struct Reader` と `Reader::{new, task, task_project, produced, file, artifact_bytes, chain, references, lookup, knowledge}` | 消した。`lookup`・`knowledge`・`artifact_bytes`（→ `pointer`）・`task_project`・`produced` は `RefReader` へ。`chain`・`references` は `RefReader::fill_context`（中は `strategy::previous_versions`・`lookup_references`）へ。`task` は `violations` の中の 3 行、`file` は `crate::files::artifact_bytes` の直呼び |
| `strategy_gate.rs` の `Reader::human_approvals` | 自由関数 `human_approvals(reader, rows, target, strategy_id)` に残した（規約 8。承認の導出は寄せない） |
| `strategy_gate.rs` の `execution_facts`・`approval`（`Intent::Execute` の実行の入口の事実） | 変えていない（規約 8） |
| `task-ops project_snapshot/strategy_approval.rs` の `struct Reader` と `Reader::{new, produced, task_project, pointer, lookup, knowledge}` | 消した（`RefReader` へ）。`Reader::{verify, violations}` は自由関数 `verify`・`violations` に変え、鎖と参照は `RefReader::fill_context` |
| `task-api publish.rs` の型 `Lookup` と `manifest_status`・`check_before_sign` の引数 `lookup` | 消した。両関数は引数 `knowledge_root: Option<&Path>` を取り、`resolve` が `RefReader::lookup` を呼ぶ。`cos` への注入（`Reader::lookup` を closure で渡す形）が要らなくなった |
| `task-api decisions.rs` の `fn reference_status` | 消した（`manifest_status`・`check_before_sign` の 3 か所は `env.kb_root.as_deref().ok()` を渡す） |
| `task-api handlers/project_overview.rs` の `strategy_gate::Reader::new(..).lookup(..)` の closure | 消した（`manifest_status` に `env.kb_root.as_deref().ok()` を渡す） |

`docs/architecture-map.md`: 「戦略の参照の型と `cos_operations` の strategy の照会」の行に `RefReader` を足し、「決定の要求・plan/phase gate」の行に
照合の鎖と参照が `RefReader` であることを書いた。

## 振る舞いの差（理由）
store の誤りのない入力では、gate・publish・承認の照合の結果は変わらない（試験の期待値を変えずに通る）。差は次の 3 点だけ。
1. gate の参照先の成果物（`supersedes` の鎖と `artifact` の参照）は、name・sha256 の一致する**最後の**記録を `project_snapshot::artifact_bytes`
   （足回りの dir に記録の path を繋いで読む）で読む。以前の gate は**最初の**記録を `crate::files::artifact_bytes`（canonicalize して workspace の中を確かめる）
   で読んでいた。差が出るのは、同じ name・sha256 の記録が 2 つ以上あって path が違うときと、記録の後に file を workspace の外への symlink に
   差し替えたときだけ。記録の path は worker が `task_worker::artifact::resolve` で絶対 path・`..`・外への symlink を拒んでから記録し、読んだ byte 列は
   今も参照の sha256 と一致しなければ使わない。controller の `strategy_series` と承認の照合は以前から同じ読み方なので、3 者が同じ文書を同じ規則で読む。
   gate が作る task の文書そのもの（`strategy` の欄が指す文書）は以前のまま `crate::files::artifact_bytes` で読み、`ContentHash` の違反も同じ。
2. 承認の照合の側は、参照 1 件の引きで store の誤り（task・commit・artifact）が出たとき、以前はその参照を `Missing` にしていたが、今は文書全体を
   読めない文書（`source_missing`、detail「文書を読めない: …」）にする。どちらも要求は受け付けられず、まとめの決定 `rejected` に入る。
3. gate は `fill_context`（鎖と参照）を承認の導出の前に呼ぶ。store の誤りが複数ある場合に返す誤りの順が変わりうるが、どれも同じ `store_problem` の応答。
chat の発言の照会の誤りは、以前の gate と承認の照合と同じく `Missing` のまま。

## check の結果（提出時の HEAD で実行）
- `cargo nextest run -p task-api -E 'test(/strategy_gate|strategy_review|publish|overview|decision|strategy/) | binary(decisions) | binary(project_overview) | binary(publish_manifest) | binary(/strategy_review/)'`:
  97 passed（`cos::strategy_gate::tests` 10・`cos::strategy_gate::review_tests` 9・`strategy_review_shadow` 5・`strategy_review_regression` 2・`publish_manifest` 16・
  `decisions` 13・`project_overview` 23 を含む）。
- `cargo nextest run -p task-dispatch -p task-ops -E 'test(/strategy_doc_type_|goal_loop_strategy|strategy/)'`: 34 passed（`strategy_doc_type_` 2 件を含む）。
- `cargo fmt --all -- --check`: exit 0。
- `cargo clippy --workspace -- -D warnings`: exit 0。
- `bash scripts/dev/test-affected.sh`: 1 回目は repo health の `doc.links` が fail（`strategy_refs.rs` の doc comment がこの記録を指し、記録がまだ無かった）。
  記録を足した後の結果は下の「最終の検査」。
- 範囲: `sh "$CELERIS_WU_SCOPE_PATHS"` の変更 path は `crates/task-api/src/{cos/strategy_gate,decisions,publish,handlers/project_overview}.rs`・
  `crates/task-ops/src/project_snapshot.rs`・`crates/task-ops/src/project_snapshot/{strategy_approval,strategy_refs}.rs`・`docs/architecture-map.md`・この記録。

### 最終の検査
- `bash scripts/dev/test-affected.sh`（記録を足した commit の HEAD）: exit 0。repo health は verdict=pass（fail_grade=0・new=0。`deps.cycle` pass
  findings=17、`doc.links` pass）。worsened=1 は optional の `dup.contract`（python の `UsageError` が `scripts/dev/long-horizon-pilot/pilot_budget.py` など
  3 file。この leaf の変更ではなく task の branch の先行の commit 由来）。Rust は nextest 7290 passed・34 skipped、web は型検査と unit 108 file・777 passed。
- `cargo clippy --workspace -- -D warnings`: exit 0。`cargo fmt --all -- --check`: exit 0。

## 未解決・提案
- gate の `bare`・publish の `bare`・`strategy_refs::bare` は同じ 1 行の helper が 3 つある。task-core の `strategy` に置けば 1 つになるが、この leaf の範囲
  （task-core を変えない）の外なので残した。
- gate の作る task の文書の読み（`crate::files::artifact_bytes`）と参照先の読み（`project_snapshot::artifact_bytes`）は読み方が違う。workspace の中の確認を
  task-ops の `artifact_bytes` に入れれば 1 つにできるが、snapshot・概要・系列の読みも変わるので別の task で決める。
