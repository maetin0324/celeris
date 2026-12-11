---
tasks: [01M9GSYD03FFRM4X77MPRQFZP5]
title: 知識候補抽出（langmem）の source・model は route で選び、答えない source は cooldown にして次の候補へ回す
---
# 知識候補抽出（langmem）の source・model の選び方

- 日付: 2026-12-10
- 状態: Accepted（人の決定 2026-12-10T20:20Z「知識整理が Qwen しか使わないのがおかしい。Codex など他の枠も使い、良い感じにモデルルーティングする」。設計は CoS・planner に任せる指示）
- 関連: ADR-0052（知識整理 run の fallback）、ADR-0132 D4、ADR 2026-10-11-llm-source-harness-selection、ADR-0013 D9（供給側失敗の cooldown）

## 1. 現状の確認（2026-12-10）

- 失敗: 日次抽出 task 01M9GPYCC8RAN…（harness langmem）が 19:30Z に 25 秒で failed（`langmem runner exited with a non-zero status (exit=1)`）。
  Qwen の口（pegasus のトンネル）が落ちていた。
- **runner の model は route の decision が決めている**。`select_route` が選んだ `source/model` が `AdapterSettings.model` として
  `LangMemAdapter::configure` に渡り、`[knowledge.langmem].model` の固定値を上書きする（`route_launch_proxy_model_name_langmem_*` の試験）。
  固定値は route を経ない起動の既定にすぎない。事件の events でも候補は 3 つ（qwen・claude_oauth・codex_oauth）あり、qwen が先頭で選ばれた。
- **根本原因は選び直しが起きないこと**。(a) 明示の `qwen/<model>` は proxy の中でも同じ source の中にしか倒れない（`llm-proxy/src/fallback.rs`
  の `RequestConstraints`）。(b) ランナーは接続不能でも「分類できない失敗（retryable）」で終わり（`classify_provider_failure` は接続の文面を持たない）、
  qwen の source が cooldown にならない。次の run も先頭の qwen を選ぶ。
- `dispatcher.rs` の `langmem_base_url` の doc comment「Qwen が落ちても proxy が Claude / GPT の cheap に倒す」は、2026-10-13 の source 移行
  （`celeris/cheap` の廃止）で成り立たなくなっていた。ADR-0132 D4 のこの記述も同じ理由で改める（本 ADR が優先）。
- 棚卸し（知識系の定期 task）: 日次抽出・task ごとの抽出（`knowledge_maint`）・KB の GC（`knowledge_gc`）はどれも harness `langmem` で route を通る。
  日次整理（genre `knowledge-curation`）は汎用 harness で、source は固定されていない。**固定は langmem の失敗の扱いだけ**なので、同じ直しで全部が直る。範囲に入れる。

## 2. 決定

### D1. 載せる仕組み
既存の route（`[route_defaults.langmem]` の宣言順、`select_route`）に載せる。新しい設定欄・flag・専用の選択コードは作らない。

### D2. 既定の順と上限
順は設定の宣言順（既定の本番: qwen → claude_oauth → codex_oauth）。有料の source は既存の admission（source の `quota`・`max_runs`・cooldown・
account の残量）を必ず通る。枠の無い候補には進まず、全候補が使えなければ起動しない（fail closed。宣言に無い候補は足さない）。抽出は 1 日 1 回と task ごとの
短い run（`max_turns` / 壁時計は ADR-0047 D4 の小さい予算）なので、専用の上限は足さない。

### D3. 失敗の分類（接続不能は供給側の失敗）
ランナーは接続不能・timeout・5xx（`__cause__` の鎖を含む）で、stderr に `CELERIS_LLM_SOURCE_UNREACHABLE` を出す。adapter はこれを
`ProviderFailure::Exhausted` として返す。dispatcher は既存の経路（`record_supply_failure`）でその source を cooldown にし、attempts を
消費せず再試行し、次の route が次の候補を選ぶ。目印の無い失敗（抽出の失敗・4xx・出力の誤り）は従来どおり分類せず、source を cooldown にしない（別 source に倒しても直らないため）。
`classify_provider_failure`（他の harness と共有）は変えない。

### D4. 倒す条件・倒さない条件
- 倒す: 接続不能・timeout・5xx（Qwen の口が落ちている、proxy が上流に届かない）、source の cooldown・quota 枯渇・枠いっぱい（既存の admission）。
- 倒さない: 目印の無い失敗、`langmem` が import できない設定の誤り（`CELERIS_LANGMEM_MISSING`、retryable = false のまま）、timeout の打ち切り（壁時計）。

### D5. ADR-0052 の harness fallback は変えない
proxy 自体に届かないときに汎用 harness へ倒す ADR-0052 D1/D2 は、日次抽出以外の run で従来どおり。日次抽出は `langmem` に留める
（`is_daily_extraction`。バッチの入力・出力契約が langmem 専用のため）。この run の別 source への回避は D3 の route で行う。

### D6. 本番 config
変更は要らない（本番の `[route_defaults.langmem]` は既に 3 候補。`[knowledge.langmem].model` は route が上書きする）。example の候補を 3 つに揃えた。

## 3. 撤去
旧い仕組みのコードの撤去は無い（新しい分岐・flag は足していない）。「proxy が Qwen から Claude / GPT に倒す」「`celeris/cheap`」「langmem = Qwen」
という旧い説明を、次の箇所で今の挙動に直した: `dispatcher.rs` の `langmem_base_url` の doc comment、`task-worker/src/probe.rs` の module doc、
`config/celeris.example.toml` の `[knowledge.langmem]` の説明と例、`docs/guides/knowledge.md` §7 の設定例と §7.1、
`task-api` の `knowledge.via` の doc comment（生成物 `api-v1.schema.json`）と `docs/api/v1/api.md` の同じ説明。ADR-0132 には付記を足した。

## 4. 試験
- `task-worker` `langmem/tests.rs`: 目印 → `Exhausted`、目印なし → 分類しない、ランナーの判定（接続・5xx・cause の鎖は真、4xx・その他は偽）。
- `task-dispatch` `tests/knowledge_route.rs`: Qwen 可 → qwen、Qwen cooldown → claude → codex、有料が quota 枯渇・枠いっぱい → 起動しない、宣言に無い候補は足さない。

## 付記（2026-12-11）: D3・D4 の「5xx」は proxy の `error.type` で読む

- 経緯: 最初の実装は、HTTP の応答の status が 500 以上なら目印を出した。llm-proxy の `error_response`（`llm-proxy/src/server.rs`）は
  上流の 401 を 502 `unauthorized`、要求の拒否（`Refused`）を 502 `upstream_refused`、資格情報 file の誤りを 500 `credentials_error` で返すので、
  status だけでは「source が答えない」と区別できない。claude_oauth の account は Claude Code の coding run と共有なので、拒否された知識 run 1 本ごとに
  その account が cooldown になる。これは ADR 2026-10-26-ldr-proxy-and-route-fixes A3（`Refused` は account の cooldown を付けない）と食い違う。
- 決定: proxy が応答を返したとき（例外に `status_code` がある）は、proxy の `error.type` だけで分類する。正本は llm-proxy の `FailureClass`
  （`llm-proxy/src/fallback.rs`）で、deployment の breaker に数える `Network`・`Server` だけを「source が答えない」とする。
  - 目印を出す: `network_error`（`FailureClass::Network`）、`upstream_error` で status が 500 以上（`FailureClass::Server`）。
  - 目印を出さない: `unauthorized`・`upstream_refused`・`rate_limited`・`credentials_error`・`source_unavailable`（`Local`。設定の誤りで、cooldown で隠さず人に見せる）、
    4xx の `upstream_error`、`error.type` の無い応答。これらは従来どおり共有の文面の分類（`classify_provider_failure`）に任せる。
- 例外の型名（`APIConnectionError`・`APITimeoutError`・`ConnectError` など）で判定するのは、proxy から応答が無かったとき（proxy が落ちている・接続が切れた・timeout）だけにする。

## 付記 2（2026-12-11）: proxy の 503 `no_source_available` も「source が答えない」に入れる

- 経緯: 付記 2026-12-11 の判定は `network_error` と 5xx の `upstream_error` だけを真にした。12-10 の run の stderr は
  `Error code: 503 - {'error': {'message': 'no reachable llm source is configured for this model', 'type': 'no_source_available'}}` で、
  この応答では目印が出ず、Qwen は cooldown にならなかった（12-10 と同じ、分類できない失敗で終わる）。
  proxy は openai_compatible の relay を要求の前に `GET /models` で probe し（結果は `probe_cache_secs` = 既定 60 秒キャッシュ）、届かない relay を
  候補から外す。候補が空なら 503 `no_source_available` を返す。候補の deployment の breaker が全部開いているときも同じ type を返す
  （`llm-proxy/src/server.rs` の `chat_completions`）。503 `network_error` は、probe の成功がキャッシュに残っている間に要求が落ちたときだけ出る。
  Qwen の口が長く落ちているときに proxy が返すのは、ほぼ常に `no_source_available` である。
- 決定: `no_source_available` は、どの source でも目印を出す（「source が答えない」に入れる）。目印を出す `error.type` は
  `network_error`、5xx の `upstream_error`、`no_source_available` の 3 つになる。それ以外は付記 2026-12-11 のとおり目印を出さない。
- openai_compatible の source（Qwen）: `no_source_available` は probe の失敗か breaker open（`Network`・`Server` の失敗の積み重ね）で、
  source が答えないことそのものである。source の暗黙の account が cooldown になり、次の run は route の次の候補を選ぶ。
- claude_oauth・codex_oauth の source（proxy 側で使える account が無い場合）: proxy の候補は dispatcher と**同じ account 台帳**
  （`celeris/src/daemon/services.rs` が `dispatcher.account_book` を渡す）から、proxy の同時要求の上限（`max_concurrent_per_account`、既定 4）と
  breaker で絞ったものである。`no_source_available` が出るのは、その source の全 account が cooldown か proxy の同時要求で埋まっている、
  または deployment の breaker が開いている（上流の `Network`・`Server` の失敗が続いた）ときで、どれもその source では今は知識 run を
  流せない。proxy は上流に要求を送っていないので、拒否（ADR 2026-10-26-ldr-proxy-and-route-fixes A3）とは違う。目印を出し、run の account を
  既存の経路（`record_supply_failure` → `record_account_failure`、理由 `exhausted`、`[accounts].fallback_cooldown_secs`、既定 300 秒）で
  cooldown にして、次の run は route の次の候補（Codex など）を選ぶ。目印を出さない案は採らない: run は分類できない失敗で終わり、
  再試行は同じ source を選び続けて、人の依頼（他の枠に倒す）を満たさない。
- 代償: proxy の同時要求で全 account が埋まった瞬間に当たると、Claude Code の coding run と共有の account が既定 300 秒 cooldown になる。
  知識 run は 1 日 1 回と task ごとの短い run で、proxy は要求の前に最大 2 回（3 秒以内）候補を引き直すので、この場面は稀と見る。
  頻発するなら（`ProviderThrottled` の reason `exhausted` と proxy の request log の `no_source_available` で数える）、proxy の応答で
  理由を分ける直しを別 task にする。
- 試験: `task-worker` の `the_runner_detects_an_unreachable_source_only` に `no_source_available` の場合（OpenAI SDK の例外の形と、12-10 の
  stderr と同じ body）を足す。`llm-proxy` の `proxy_route_relay_request_never_falls_back_to_another_source`（届かない relay）で、応答の
  `error.type` が `no_source_available` であることを確かめ、runner が読む語と proxy が返す語を結び付ける。
