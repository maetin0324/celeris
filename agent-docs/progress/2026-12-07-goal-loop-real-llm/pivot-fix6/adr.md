---
title: pivot-fix6 adr — 計画の戦略承認を拒み未回答の出どころを記録する
tasks: [01M9PGVBDE0TQCM7S1QCSPPV80]
status: done
updated: 2026-12-13
---
# pivot-fix6 adr — 計画の戦略承認を拒み未回答の出どころを記録する

完了日: 2026-12-13。ADR WU の文書作成を完了。

## 実装前 brief

1. 根本原因: /3 計画の decisions が文書検査を通らず戦略承認 key を占め、正規 worker の同じ key の要求を拒ませる。
2. 責務 owner: 計画の検証は task-core::execution_plan::validation。architecture-map の「実行計画」「再帰task木の操作」「決定の要求」の行を確認した。
3. 既存の再利用先: normalized_decisions、worker_decisions、strategy_approval_check、approval_question、v2_question_ の4試験。
4. 選択肢: 計画の予約接頭辞を拒む。採用時の文書検査・問いの書き換え・代役の規則の拡大を採らない理由を ADR D1 に記した。
5. 新しい状態・分岐・fallback・port: 実装は後続 WU。設計で追加するのは計画検証の予約拒否だけで、新状態・fallback・port は無し。
6. 撤去対象: 予約接頭辞を一般の計画決定として受け付ける挙動。既存 events は保存する。
7. 不変条件: 文書の無い戦略承認を開かない。worker の文書照合・代役の条件・費用の扱いを弱めない。再現4試験と後続の validation/driver 試験で確かめる。

## 変更

[ADR の付記 2026-12-13（pivot-fix6）](../../../adr/2026-12-07-goal-loop-real-llm-loop.md) に D1〜D3 を追記した。
D1 は計画直下・unit 内の接頭辞 strategy-approve-v の拒否と worker 経路への一本化、D2 は未回答3種の raw の本文と出どころ、
D3 は runbook の Usage::before_prompt() の呼び出し・定義・0の値の照合。製品コードと runbook は変更していない。

[再現記録](repro-path.md) の最新結果は4件中3件失敗・1件成功。衝突は worker 要求の拒否であり、戦略 key の接尾辞生成ではない。
実 LLM の消えた DB の発生源は未確認のまま。既存11ファイルの lint 修復は意味不変の試験表現変更として明記し、仕様変更に数えていない。

## 証拠（提出時の HEAD で実行。同期なし、基準は `$CELERIS_WU_BASE`）

- ADR の付記を Python で抽出し、D1〜D3 と予約接頭辞・worker 検査・未回答3種・usage の参照・lint の注記を assert → exit 0。
- `sh scripts/dev/check-doc-links.sh` → exit 0、check-doc-links: ok。
- `sh scripts/dev/check-adr-numbers.sh` → exit 0、496 files。
- `sh scripts/dev/progress-index.sh --check` → exit 0。
- `bash scripts/dev/test-affected.sh --list` → exit 0、対象 crate なし。
- `bash scripts/dev/test-affected.sh` → exit 0。repo-health pass、検査器・gate の試験成功。WU 差分の対象 crate はなく、Rust の試験は実行しない。
- `cargo clippy --workspace -- -D warnings` → exit 0、55.62秒。vendor deno_core の既存 deprecated warning のみ。
- `cargo fmt --all -- --check` → exit 0、差分なし。
- `git diff --check` → exit 0。
- `sh "$CELERIS_WU_SCOPE_PATHS"` → exit 0、ADR とこの進捗の2ファイルのみ。

検査ログはこの run の artifacts の `test-affected.log`・`clippy.log`。

## 未解決

製品の直しは fix-path、stub の実行は stub-e2e、runbook の修正と task 全体の移行記録は closeout が担当する。
この WU の文書完成を、製品の修正済み・実 LLM の閉ループの達成とは扱わない。

## 提案

無し。採った設計は ADR に記載済み。

## 本番への移行

この WU は文書のみ。本番操作・DB変更・実 LLM の実行は無し。後続の実装も過去の決定と events を改変しない。

## commit

- `pivot-fix6 adr: document reserved strategy approvals and unanswered provenance`
