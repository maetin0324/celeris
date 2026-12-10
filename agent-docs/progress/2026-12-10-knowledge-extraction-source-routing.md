---
tasks: [01M9GSYD03FFRM4X77MPRQFZP5]
title: 知識候補抽出の source・model を route で選ぶ
status: done
updated: 2026-12-10
completed: 2026-12-10
---
# 知識候補抽出（langmem）の source・model を route で選ぶ

完了日: 2026-12-10

決定と根拠は ADR `agent-docs/adr/2026-12-10-knowledge-extraction-source-routing.md`。

## 要点
- 原因: route は qwen を先頭に選ぶが、ランナーが接続不能を「分類できない失敗」で返すため qwen が cooldown にならず、次の run も qwen を選んだ。
  proxy は明示 source の中でしか倒れない。
- 直し: ランナーの目印 `CELERIS_LLM_SOURCE_UNREACHABLE` → adapter が `Exhausted` → 既存の source cooldown → 次の run が route の次の候補を選ぶ。
- 旧い説明（`celeris/cheap`・proxy 内の fallback・langmem = Qwen）を今の挙動に直した: `dispatcher.rs` の doc comment、`probe.rs` の module doc、
  `config/celeris.example.toml` の `[knowledge.langmem]` と `[route_defaults.langmem]`、`docs/guides/knowledge.md` §7・§7.1（(4) を追加）、
  `task-api` の `knowledge.via` の doc comment（`api-v1.schema.json` と web の写し `web/api/generated/schema.json` を再生成）と
  `docs/api/v1/api.md`。ADR-0132 に付記を足した。

## 変更（commit の件名）
- `adr: 知識候補抽出の source・model は route で選び、答えない source は cooldown にする`
- `knowledge: langmem の接続不能を供給側の失敗にして route の次の候補へ回す`
- `phase 1: doc comment を短くし、進捗の front matter を直す`
- `docs: langmem の旧い倒し方（celeris/cheap・proxy 内 fallback・langmem = Qwen）の説明を route の挙動に直す`（review の差し戻し: example config の旧い説明）
- `progress: 差し戻しの直しと提出時の検査を書く`
- `web: knowledge.via の説明を直した API schema の写しを再生成する`（review の差し戻し: `web/api/generated/schema.json` に旧い説明が残り `gen-types.mjs --check` が exit 1）

## 試験
- `task-worker` `langmem/tests.rs`: 目印 → `Exhausted`、目印なし → 分類しない（倒さない）、ランナーの判定（接続・5xx・cause の鎖は真、4xx・その他は偽）。
- `task-dispatch` `dispatcher/tests/knowledge_route.rs`: Qwen 可 → qwen、Qwen cooldown → claude_oauth、両方 cooldown → codex_oauth、
  有料の候補が quota 枯渇・枠いっぱい → 起動しない、宣言に無い候補は足さない。

## 本番への移行
本番 config の変更は要らない（本番の `[route_defaults.langmem]` は既に qwen・claude_oauth・codex_oauth の 3 候補。`[knowledge.langmem].model` は route が上書きする）。
- 変更前後の設定: どちらも同じ（変えない）。
- 確かめ方（昇格後）: Qwen の口が落ちている間に抽出 task を 1 件起こし、events の `llm_route_selected` の 2 回目が claude_oauth か codex_oauth になること。
- 戻し方: 直前の release に rollback（config は変えていない）。
- この直しの release の昇格の前に operator が人に確認する。task の中で本番 config・本番 host は変えていない。
- 失敗した item（failed-01M9GPYCC8RANHGHY0KCB9D2XG-…）の「やり直す」には答えていない（人が選ぶ）。

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main）
- `bash scripts/dev/test-affected.sh` → exit 0（nextest 6514 passed・32 skipped、web typecheck と unit 108 files・777 tests passed）
- `cargo clippy --workspace -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0
- `UPDATE_SCHEMA=1` で再生成した後、`cargo nextest run -p task-api committed_schema_matches_generated` → 1 passed
- `node web/scripts/gen-types.mjs --check` → exit 0（直す前は `stale web/api/generated/schema.json` で exit 1）

## 未解決
- 端から端まで（Exhausted の後の requeue で次の run が claude_oauth を選ぶ）を 1 本で通す試験は無い。各段は個別の試験で押さえた（上の「試験」と既存の `route_failure`・`route_launch` の試験）。

## 提案
- 無し。
