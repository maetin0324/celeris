---
tasks: [01M9GSYD03FFRM4X77MPRQFZP5]
title: 知識候補抽出の source・model を route で選ぶ
status: done
updated: 2026-12-11
completed: 2026-12-11
---
# 知識候補抽出（langmem）の source・model を route で選ぶ

完了日: 2026-12-11

決定と根拠は ADR `agent-docs/adr/2026-12-10-knowledge-extraction-source-routing.md`。

## 要点
- 原因: route は qwen を先頭に選ぶが、ランナーが接続不能を「分類できない失敗」で返すため qwen が cooldown にならず、次の run も qwen を選んだ。
  proxy は明示 source の中でしか倒れない。
- 直し: ランナーの目印 `CELERIS_LLM_SOURCE_UNREACHABLE` → adapter が `Exhausted` → 既存の source cooldown → 次の run が route の次の候補を選ぶ。
- 目印の判定（ADR の付記 2026-12-11 と付記 2）: proxy が応答したときは proxy の `error.type` で決め、`network_error`・5xx の `upstream_error`・
  503 `no_source_available` だけを「source が答えない」とする。`no_source_available` は Qwen の口が長く落ちているときに proxy が返す応答
  （relay の probe の失敗で候補が空、または breaker open。12-10 の run の stderr もこれ）。OAuth の source でも同じに扱い、run の account を
  既定 300 秒 cooldown にする（proxy は dispatcher と同じ account 台帳から選ぶので、出るのは全 account が cooldown か proxy の同時要求で埋まっているか、
  breaker が開いているとき）。proxy が 5xx で返す拒否（502 `upstream_refused`）・
  401（502 `unauthorized`）・資格情報の誤り（500 `credentials_error`）・無効な source（503 `source_unavailable`）は目印を出さない。
  例外の型名で判定するのは proxy から応答が無いとき（接続不能・timeout）だけ。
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
- `adr: langmem の接続不能の判定は proxy の error.type で読む付記を足す`（review の差し戻し: status >= 500 だけの判定が 502 `upstream_refused`・502 `unauthorized`・
  500 `credentials_error` も真にし、Claude Code と共有の Claude account を cooldown にする。ADR 2026-10-26-ldr-proxy-and-route-fixes A3 と食い違う）
- `knowledge: langmem の接続不能の判定を proxy の error.type で行う`
- `adr: proxy の 503 no_source_available も source が答えないに入れる付記を足す`（review の差し戻し: 付記 2026-12-11 の判定は 12-10 と同じ応答
  503 `no_source_available` に目印を出さず、Qwen が cooldown にならなかった）
- `knowledge: langmem のランナーが proxy の 503 no_source_available も source が答えないと読む`

## 試験
- `task-worker` `langmem/tests.rs`: 目印 → `Exhausted`、目印なし → 分類しない（倒さない）。ランナーの判定
  （`the_runner_detects_an_unreachable_source_only`）: 接続不能・timeout・cause の鎖・503 `network_error`・502/500 `upstream_error`・
  503 `no_source_available`（12-10 の stderr と同じ body と、cause の鎖の中の場合を含む）は真、
  502 `upstream_refused`・502 `unauthorized`・500 `credentials_error`・503 `source_unavailable`・429 `rate_limited`・400 `upstream_error`・
  本文の無い 502・その他の例外は偽。
- `llm-proxy` `tests/proxy_integration.rs` の `proxy_route_relay_request_never_falls_back_to_another_source`: 届かない relay（127.0.0.1:1）を
  名指しした要求の応答が 503 で、`error.type` が `no_source_available` であることを確かめる（ランナーが読む語と proxy が返す語を結び付ける）。
- 手元の確認（試験の外、付記 2 の後）: 同じ venv の `ChatOpenAI` に 12-10 と同じ 503 `no_source_available` の body を返させると、例外の鎖は
  `OpenAIAPIError` → `InternalServerError` → `HTTPStatusError` で、判定は真。503 `network_error` は真、502 `upstream_refused`・503 `source_unavailable` は偽
  （出力は成果物 `runner-sdk-check.json`）。
- 手元の確認（試験の外）: langmem の venv の本物の `ChatOpenAI`（`langchain_openai` 1.6.2・`openai` 3.16.2）に httpx2 の MockTransport で
  proxy の形の応答を返させ、同じ判定になることを確かめた（503 `network_error`・502 `upstream_error`・閉じた port 127.0.0.1:1 は真、
  `upstream_refused`・`unauthorized`・`credentials_error`・`source_unavailable`・400 は偽）。
- `task-dispatch` `dispatcher/tests/knowledge_route.rs`: Qwen 可 → qwen、Qwen cooldown → claude_oauth、両方 cooldown → codex_oauth、
  有料の候補が quota 枯渇・枠いっぱい → 起動しない、宣言に無い候補は足さない。

## 本番への移行
本番 config の変更は要らない（本番の `[route_defaults.langmem]` は既に qwen・claude_oauth・codex_oauth の 3 候補。`[knowledge.langmem].model` は route が上書きする）。
- 変更前後の設定: どちらも同じ（変えない）。
- 確かめ方（昇格後）: Qwen の口が落ちている間に抽出 task を 1 件起こす。proxy は 503 `no_source_available` を返し、run の stderr に
  `CELERIS_LLM_SOURCE_UNREACHABLE` が出て、events に `provider_throttled`（provider `qwen`、reason `exhausted`）が残り、
  `llm_route_selected` の 2 回目が claude_oauth か codex_oauth になること。
- 戻し方: 直前の release に rollback（config は変えていない）。
- この直しの release の昇格の前に operator が人に確認する。task の中で本番 config・本番 host は変えていない。
- 失敗した item（failed-01M9GPYCC8RANHGHY0KCB9D2XG-…）の「やり直す」には答えていない（人が選ぶ）。

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main）
- `bash scripts/dev/test-affected.sh` → exit 0（対象 celeris・celeris-campaign・celerisctl・llm-proxy・task-api・task-dispatch・task-worker と web。
  nextest 6514 passed・32 skipped、web typecheck と unit 108 files・777 tests passed）
- `cargo clippy --workspace -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0
- `node web/scripts/gen-types.mjs --check` → exit 0
- 付記 2 の直しの試験: `cargo nextest run -p task-worker -p llm-proxy -E 'test(langmem) | test(proxy_route_relay_request_never_falls_back_to_another_source) | test(no_source_available)'` → 26 passed
- 前回までの確認: `UPDATE_SCHEMA=1` で再生成した後、`cargo nextest run -p task-api committed_schema_matches_generated` → 1 passed

## 未解決
- 端から端まで（Exhausted の後の requeue で次の run が claude_oauth を選ぶ）を 1 本で通す試験は無い。各段は個別の試験で押さえた（上の「試験」と既存の `route_failure`・`route_launch` の試験）。

## 提案
- 無し。
