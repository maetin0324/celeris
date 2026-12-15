---
title: reviewer の継続セッション — 作っただけで使っていない行を resume して起動直後に落ちる件を直す
tasks: [01M9W8GCN4PY4JAHVB6ENSGPQA]
status: done
updated: 2026-12-15
---
# reviewer の継続セッション — 作っただけで使っていない行を resume して起動直後に落ちる件を直す

完了日: 2026-12-15

設計: [ADR 2026-12-15-node-session-open-at-launch](../adr/2026-12-15-node-session-open-at-launch.md)（D1〜D5）、[ADR-0054](../adr/0054-stateful-sessions-and-streaming-chat.md) の付記（2026-12-15）。

## 原因（試験で確かめた）

CoS の見立てどおり。`pick_reviewer` の `resolve_node_session` が Fresh の決定で `node_sessions` に行を作り、その後の §18 の target
同期の読みが未完で `spawn_review` が `Ok(false)` を返すと、行が active（turns 0）のまま残る。次の tick の pick は `sessions::decide`
が Resume を返し、harness に無い会話を `resume = true` で起動する。resume の拒否は検出され（`ReviewerSink::session_resume_failed` が
retire。incident の run 01M9VKN9HNZJQZ0MK1QCTQCFDC の usage は `session_resumed: false`）、やり直しの pick は新しい行を作るが、同期を
また最初から始めて見送るので同じことを繰り返す。直す前の code で、試験は reviewer run 4 本がすべて `resume = true`・毎回別の id で
起動することを示した（本番の 12 本と同じ形）。

もう 1 つの経路: 決定的な条件が落ちた review は reviewer を起こさない（ADR-0007 D5 2.）が、pick は行を作っていた。同じ部署の次の
review の reviewer run はその行を resume して落ちる（試験で再現）。

## 変更

commit（件名。基準は `git merge-base HEAD main`）:

- `lead-session-open repro: 見送った review の pick が作った Lead セッションを次の reviewer run が resume=true で起動することを確かめる試験（直す前は落ちる）`
- `lead-session-open fix: 新規の Lead セッションの行は reviewer の process を起こす直前に書き（SessionOpen）、run を 1 回も終えていない行は resume しない`
- `lead-session-open record: ADR・ADR-0054 の付記・architecture map・進捗を書く`
- `lead-session-open record: 提出時の HEAD の検査の結果を進捗に書く`
- `lead-session-open record: attempt 2 — この task 自身の review が本番の code で同じ形で落ちた事実と、review の通し方の人の決定を進捗に書く`
- `lead-session-open record: attempt 2 の提出時の HEAD の検査の結果を進捗に書く`
- `lead-session-open record: attempt 3 — 人の決定 promote-then-review と昇格の事実を進捗に書き、status を done に戻す`
- `lead-session-open record: attempt 3 の提出時の HEAD の検査の結果を進捗に書く`

変えた行:

- `crates/task-dispatch/src/sessions.rs`: `SessionOpen`（新規の行を持ち、`apply` が同じ key の現役の行を retire してから作る）と
  `NodeSessionChoice { handle, diff, open }`・`NodeSessionChoice::opened` を足した。`decide` は turns 0 の行に
  `Fresh(FreshReason::NeverUsed)` を返す。常に `false` で呼ばれていた `resume_failed` 引数と `FreshReason::ResumeFailed` を消した。
- `crates/task-dispatch/src/dispatcher/run_context.rs`: `resolve_node_session` は読みだけで `NodeSessionChoice` を返す（retire・create を
  しない。`SessionAction::Resume` と現役の行の組み合わせを `expect` で仮定していた所は store の error にした）。CoS の対話 run の
  `run_extras` は `.opened()?` でその場で書く。
- `crates/task-dispatch/src/dispatcher/review_spawn.rs`（`pick_reviewer`）: 決定を `ReviewerRun.session` にそのまま渡す。
- `crates/task-dispatch/src/review.rs`: `ReviewerRun.session` を `NodeSessionChoice` にし（`session_diff` の欄は消した）、
  `run_within_token_budget` が token 予算を確かめた後、adapter を起こす直前に `SessionOpen::apply` を呼ぶ。
  `crates/task-dispatch/src/health_review/design_gate.rs` は `run.session.handle`・`run.session.diff` を読む。
- 試験: `crates/task-dispatch/src/dispatcher/tests/lead_session_unused.rs`（新規 3 件）、`sessions/tests.rs`（D2 の判断を足し、
  `a_failed_resume_is_fresh_even_if_nothing_else_changed` を消した。消した理由: `decide` の `resume_failed` 入力を廃止した。resume の
  拒否を retire して次を新規にする契約は `dispatcher/tests/review.rs` の `a_rejected_lead_session_resume_retires_it_and_the_next_review_starts_fresh`
  が検出する。helper の行は turns 1 にした）、`dispatcher/tests/review.rs`（`resolve_node_session_self_heals_a_non_uuid_claude_code_session_id`
  は、決めた時点では壊れた行が残り、apply で置き換わることを確かめる形にした）、`dispatcher/tests/{conversation_cos,cluster_tunnel}.rs`
  （2 本目の `run_extras` の前に 1 本目の run の終わり〈`node_session_touch`〉を置いた。D2 で、run を終えていない行は resume しない）。
- 文書: ADR 2026-12-15-node-session-open-at-launch（新規）、ADR-0054 の付記、`docs/architecture-map.md` の継続セッションの行。

## 試験（守る不変条件と、既存の試験で検出できなかった理由）

不変条件: reviewer run が `resume = true` で頼む session は、前の run が実際に起動した session だけ。既存の Lead セッションの試験は
見送りを挟まず、pick の直後に必ず reviewer を起こすので検出できなかった。偽の adapter（`ConversationLedgerAdapter`）は実機の CLI と
同じく、自分が起動した id だけを resume でき、知らない id の resume は `session_resume_failed` を報告して落ちる。実時間の sleep は使わず、
§18 の worker の終わりは `review_sync_runs().join` で待つ。

- `lead_session_unused_review_sync_deferral_does_not_resume_an_unused_session`: `git_off_tick` で 1 回目の入口を見送らせ、次の reviewer run が
  `resume = false` で 1 本だけ起動し、task が done になり、見送った回に行が無いこと。直す前は reviewer run 4 本がすべて `resume = true`
  で落ちた（repro の commit の HEAD で `cargo nextest run -p task-dispatch lead_session_unused` → 2 件 FAIL）。
- `lead_session_unused_failed_deterministic_check_leaves_no_session_for_the_next_review`: 決定的な条件の不合格で reviewer を起こさなかった
  review の後、同じ部署の次の review の reviewer run が `resume = false` で起動し、間に行が無いこと。直す前は 1 本目が `resume = true` で
  落ち、2 本目が新規で通った。
- `lead_session_unused_a_leftover_row_without_turns_is_not_resumed`: 本番に残りうる turns 0 の現役の行を resume せず、決めた時点では
  行を書かず、apply で置き換わる。touch した行は resume し、resume は行を書かない。

## CoS の対話 run（SessionKind::Conversation）の確認

`dispatch_one`（`dispatcher/dispatch_run.rs`）は lease と `WorkerStarted` で run を確定した後に `run_extras` を呼び、その後に
`return Ok(false)` の見送りは無い（`?` の store の error だけ）。したがって見送りで行が残る形は無い。run を確定した後、adapter を
起こす前に落ちると turns 0 の行が残る形はありうるので、D2（turns 0 は resume しない）で扱う。行を書く時点は今までと同じ
（`NodeSessionChoice::opened`）。CoS チャット（`sessions::cos_chat`、thread ごとの session）は別の決定（`decide_cos_chat_session`）で、
この変更の範囲の外。

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main）

- `cargo nextest run -p task-dispatch` → 2154 passed、0 failed（fix の commit の後）。
- `bash scripts/dev/check-health.sh --base $(git merge-base HEAD main)` → verdict=pass、new 0、worsened 0。size.responsibility-growth:
  Dispatcher の method の数 430 → 430、dispatcher module の本体の行 31705 → 31698、dispatcher.rs 2035 → 2035、`pick_reviewer` 210 → 209、
  `run_extras` 412 → 412。
- `bash scripts/dev/test-affected.sh` → exit 0（attempt 2 の提出時の HEAD で 638 秒。対象 celeris・celeris-campaign・celerisctl・
  llm-proxy・task-dispatch、nextest 4214 passed・11 skipped、repo-health verdict=pass・new 0・worsened 0、repo_health_gate all checks
  passed。attempt 1 は 833 秒で同じ結果）。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。`cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `sh scripts/dev/progress-index.sh --check` → ok。

test-affected・clippy（2 通り）・fmt・progress-index は attempt 2 の進捗の commit の後の HEAD で再実行した（その後の commit はこの進捗ファイルの検査の結果の追記だけ。main は動いていない）。

attempt 3（code は attempt 2 と同じ。commit `lead-session-open record: attempt 3 — 人の決定 promote-then-review と昇格の事実を進捗に書き、status を done に戻す` の後の HEAD で再実行。main は動いていない）:

- `bash scripts/dev/test-affected.sh` → exit 0（1036 秒。対象 celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch、
  nextest 4214 passed・11 skipped、repo-health verdict=pass・new 0・worsened 0、repo_health_gate all checks passed）。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。`cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `sh scripts/dev/progress-index.sh --check` → ok。

その後の commit はこの進捗ファイルの検査の結果の追記だけ。

## 本番への移行

config・DB の書き換えは無い。本番の `node_sessions` は書き換えない（ADR D4）。2026-12-15 に読みだけで確かめた本番の DB では、
lead・conversation の現役の行は engineering（claude-code、turns 1）と research（codex、turns 1）の 2 件で、turns 0 の現役の行は無い。
turns 0 のまま retire された lead の行は 556 件（2026-12 は operations の 41 件）で、履歴として残す。昇格までに turns 0 の現役の行が
できても、昇格後の次の reviewer run が新規を決め、その起動時に retire する。

昇格の後、運用者が読むだけで確かめる手順:

1. 次の reviewer run（部署のある task の review）の `request.json` を開き、`context.session` を見る。
   `python3 -c "import json,sys;print(json.load(open(sys.argv[1]))['context'].get('session'))" /local/celeris/data/workspaces/<task id>/runs/<reviewer run id>/request.json`
   - 新規なら `resume: False`。`resume: True` なら、その `session_id` の行が `node_sessions` で turns 1 以上であること（下の 3）。
2. 同じ run の `stderr.log` に `No conversation found with session ID` が無いこと。`stdout.jsonl` の `result` に
   `startup_failure_reason: resume_target_not_found` が無いこと。
3. `sqlite3 "file:/local/celeris/data/db/celeris.sqlite3?mode=ro" "SELECT node_id, kind, session_id, turns, created_at, last_used_at, retired_at FROM node_sessions WHERE kind IN ('lead','conversation') ORDER BY created_at DESC LIMIT 10;"`
   - review の見送り（target 同期の待ち）の間に新しい行が増えないこと。reviewer run が起動した時刻に行が 1 件でき、判定の後に turns が
     1 進むこと。
4. task 01M9TKRZ53Q50CC1CQ03FV1N1Q（tick の外へ (d)）は、この変更が本番に入ってから人が開き直す（人の決定 2026-12-15 07:04Z ごろ）。

## attempt 2: この task 自身の review が本番で同じ形で落ちた（人の決定を求めた）

attempt 1 の提出の後、この task の review の reviewer run 4 本（seq 1〜4、2026-12-15 08:02:59Z〜08:17:47Z）がすべて起動直後に落ち、
reviewer infra failure ×3 で attempt 2 になった。本番の daemon はまだ直す前の code で、落ち方は本件と同じ。読みだけで確かめた事実:

- 4 本の `request.json` の `context.session` はすべて `resume: True`。`session_id` は毎回、その reviewer run の 6〜13 秒前に作られた
  operations の lead の行（turns 0）。例: 行の作成 08:02:46Z → reviewer run の起動 08:02:59Z、08:16:35Z → 08:16:48Z。
- 4 本の `stderr.log` はすべて `No conversation found with session ID: <id>`。`stdout.jsonl` の `result` は
  `subtype: error_during_execution`・`num_turns: 0`・`startup_failure_reason: resume_target_not_found`。
- 4 行とも turns 0 のまま、resume の拒否で retire された（`retired_at` は各 run の終わりの直前）。
- 現役の lead・conversation の行は engineering（claude-code、turns 1）と research（codex、turns 1）の 2 件だけで、operations には無い。
  したがって本番の code のままでは、operations の部署の task の review は毎回「作る → 見送る → 作っただけの行を resume して落ちる」を
  繰り返し、通らない。この task（担当 cluster-hpc、部署 operations）の review も、差分を変えずに再提出すると同じ形で落ちる見込み。

attempt 2 は code を変えていない（main は動いておらず、基準の `git merge-base HEAD main` は main の先頭と同じ）。この task の review を
どう通すかは人の決定 `self-review-path` に出した（result.json の decisions、needed_before self）。選択肢:

- `promote-then-review`（推奨）: 人がこの branch から release を作って昇格し（`scripts/selfdeploy/release.sh celeris/01M9W8GCN4PY4JAHVB6ENSGPQA`
  → `verify.sh` → GUI の「リリース」画面）、その後に答える。次の run は差分を変えずに再提出し、review は直した code の reviewer で走る。
  その reviewer run の `request.json` が上の「本番への移行」の手順 1〜3 の最初の確認になる。main への取り込みは review の合格の後。
- `human-review-merge`: 人が差分を読んで承認し、運用者が main へ no-ff で取り込み task を閉じる。本番へは次の通常の release で入る。

## attempt 3: 人の決定 promote-then-review と昇格

人（rmaeda）が 2026-12-15T11:13Z 直前に `self-review-path` に `promote-then-review` を選び（取り次ぎ seq 5490）、運用者
（claude-code-ops-session）が 12:10:25Z に答えを取り次いだ。運用者の報告: task の branch の head（attempt 2 の最後の commit。
main の先頭の直上の 6 commit、migration・config の変更なし）から release を作り（gate ok、飛ばした段 0、schema 128）、`verify.sh`
（ok=true、live_ok=true）の後、12:09:52Z に `promote.sh` で昇格した（live handoff）。この task が main に入るまで、運用者は main から
作った release を昇格しない。

attempt 3 は code を変えず、差分のまま再提出する。変えたのはこの進捗ファイル（status を done に戻し、この節と証拠を足した）だけ。
main は動いていない（基準の `git merge-base HEAD main` は main の先頭と同じ）ので、同期（rebase・merge）はしていない。

読みだけで確かめた事実（12:11Z と 12:32Z）:

- `readlink -f ~/.local/celeris/current` は `/local/celeris/state/releases/` の下の attempt 2 の最後の commit の release を指す。
- 本番の `node_sessions` の lead・conversation の行は、昇格の後に増えていない。現役の行は engineering（claude-code、turns 1）と
  research（codex、turns 1）の 2 件で、turns 0 の現役の行は無い。operations の lead の行は attempt 2 の 4 行（turns 0、retire 済み）が
  最後。

この task の review の reviewer run（部署 operations）が、昇格した code の最初の確認になる。運用者は上の「本番への移行」の手順 1〜3 で、
その reviewer run の `request.json` の `context.session.resume` が `False` であること、`stderr.log` に `No conversation found` が無い
こと、operations の lead の行が reviewer run の起動の時刻に 1 件でき、判定の後に turns が 1 になることを読みで確かめる。

## 未解決

- 同じ部署の Lead session を 2 本の reviewer run が重なって持つとき、1 本目の終わりの touch は現役の行（2 本目の行）に入る（ADR D5。
  今回は変えていない）。
- 同じ review の試行の中で resume の失敗をすぐ新規でやり直す仕組みは入れていない（ADR D3 に理由）。
- 本番の 556 件の turns 0 の retired の行のうち、resume の失敗によるものの数は未確認。

## 提案

- 提案 1: reviewer infra failure の event に resume の拒否（`session_resume_failed`）の印を残し、受信箱で「resume の拒否が続いた」ことを
  区別して見せる。今回の件は failed になるまで原因が event から読めなかった。
