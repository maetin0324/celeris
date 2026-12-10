---
tasks: [01M9GSYD03FFRM4X77MPRQFZP5]
title: 知識候補抽出の source・model を route で選ぶ
status: done
updated: 2026-12-10
completed: 2026-12-10
---
# 知識候補抽出（langmem）の source・model を route で選ぶ

決定と根拠は ADR `agent-docs/adr/2026-12-10-knowledge-extraction-source-routing.md`。

## 要点
- 原因: route は qwen を先頭に選ぶが、ランナーが接続不能を「分類できない失敗」で返すため qwen が cooldown にならず、次の run も qwen を選んだ。
  proxy は明示 source の中でしか倒れない。
- 直し: ランナーの目印 `CELERIS_LLM_SOURCE_UNREACHABLE` → adapter が `Exhausted` → 既存の source cooldown → 次の候補。doc comment（`dispatcher.rs`）と example config も直した。

## 本番への移行
本番 config の変更は要らない。確かめ方（昇格後、operator が人に確認してから）: Qwen の口が落ちている間に抽出 task を 1 件起こし、
events の `llm_route_selected` の 2 回目が claude_oauth か codex_oauth になること。戻し方: 直前の release に rollback（config は変えていない）。
この直しの release の昇格の前に operator が人に確認する。失敗した item の「やり直す」は人が選ぶまで答えていない。

## 証拠
下の「検査」を参照（提出時の HEAD で実行）。
