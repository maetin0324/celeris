---
title: trusted login の navigation の間の controller の応答待ちを login の期限（15 秒）までにし、遅い login page で credential を無効にしない
tasks: [01M9XWG8HS9EE671SFR8E17NQB]
status: done
updated: 2026-12-16
---
# trusted login の navigation の間の controller の応答待ちを login の期限（15 秒）までにし、遅い login page で credential を無効にしない

完了日: 2026-12-16

起点: 人の決定 2026-12-15T22:11Z（原因を調べて直す task を起票する）。release の gate 1e5d90bab196（2026-12-13 04:13Z）と
b6662a972649（2026-12-15 21:40Z）で `task-api::browser_h3_injection production_h3_injects_once_without_exposure` だけが落ち、
無関係な task を差し戻した。決定は [ADR 2026-12-16-trusted-login-navigation-reply-wait](../adr/2026-12-16-trusted-login-navigation-reply-wait.md)。

## 実装前 brief

1. 根本原因: login の navigation が文書を待つ間も、controller の CDP の応答待ちが 5 秒（`TIMEOUT`）で切れる。`read_response` は
   login の期限（15 秒、ADR-0109）と 5 秒の小さい方を使い、さらに 1 回の `poll` を 5 秒で切っていた（Chrome は server の応答が
   届くまで `Page.navigate` に答えず、その間は何も送らないので、`poll` の 5 秒でも落ちる）。症状は run-login の
   `navigation_failed` → `credential_failure_reentry` による credential の無効化と再登録の要求。
2. 責務 owner: `crates/task-worker/src/browser_cdp_sink.rs` の `CdpController::read_response`（daemon と launcher の両方の経路が通る）。
3. 再利用先: `begin_login_navigation` が記録する `LoginNavigation::deadline`（15 秒）。試験は `sso_tests` の Chromium と HTTPS の
   fixture、`browser_h3_injection` の World・固定の HTTPS server・6 面の走査。
4. 選択肢: (a) 待つ間の期限を login の期限にする（採用）、(b) login の期限も延ばす（15 秒を超えた例が無いので採らない）、
   (c) password を入れる前の navigation の失敗では credential を無効にしない（credential の扱いの境界の変更で、人の決定が要る。
   採らず、提案に書いた）。
5. 新しい状態・分岐・fallback・port: 無し。定数 `LOGIN_NAVIGATION_TIMEOUT` 1 つ（2 か所に書かれていた `from_secs(15)` を 1 つにした）。
6. 撤去対象: `read_response` の「5 秒との小さい方」と `poll` の 5 秒の上限、2 か所の `from_secs(15)`。
7. 不変条件: 注入は 1 回（注入の要求 1 件、auth section の記録は開く・閉じる）、6 面に credential が出ない、期限を超えたら注入せずに
   `navigation_failed` で credential を無効にして登録の wait を開き直す（今までどおり）。試験は下の「試験」。

## 原因の確かめ直し（main で）

- daemon の経路（`browser_auth::inject_h3` → `controller_command("Page.navigate")` → `read_response`）: task の説明のとおり。
  加えて、`read_response` の `poll` も 1 回 5 秒で切れるので、期限だけを延ばす変更（途中の版）では直らなかった（下の証拠 2）。
- launcher の経路（`browser_launcher::backend::run_login`）: 同じ原因がある。同じ `CdpController` と `begin_login_navigation(…, 15 秒)`・
  `controller_command("Page.navigate")` を通る。失敗の code は `LaunchFailed`（launcher の `Response::Error`）、worker の summary は
  `launcher_authenticate_failed`、その後は同じ `credential_failure_reentry`（`browser_launcher_run.rs`）。両方とも `read_response` の
  1 か所で直った。launcher の client の待ち（150 秒）は今までどおりで足りる。
- gate で効いたのが 5 秒と 15 秒のどちらかは未確認のまま（gate の log に worker の出力が無い）。今後は assert の文に summary が出る。

## 変えた行

- `crates/task-worker/src/browser_cdp_sink.rs`: `read_response` の期限を、login の navigation が文書を待つ間は login の期限にし、`poll` は
  残りの時間だけで待つ。`LOGIN_NAVIGATION_TIMEOUT`（15 秒）を足し、`TIMEOUT` を crate の中から読めるようにした（試験が本番の 5 秒を使うため）。
- `crates/task-worker/src/browser_auth.rs:116` と `crates/task-worker/src/browser_launcher/backend.rs:1193`: `from_secs(15)` を
  `LOGIN_NAVIGATION_TIMEOUT` に替えた（値は同じ 15 秒）。
- 試験: `crates/task-worker/src/browser_login_wait_tests.rs`（新規、実 Chromium・userns なし）、`browser_sso_fixture.py` の
  `/slow?s=<秒>`、`browser_sso_tests.rs` の fixture の可視性、`crates/task-api/tests/browser_h3_injection.rs` の login page の遅れの
  3 つの場合（prompt・slow 6 秒・late 17 秒）と、assert の文に出す `browser.credential_use` の summary（`[a-z0-9_]` の code だけ）。
- 文書: ADR（上）、ADR 2026-10-09-browser-credential-username-and-post-login-read 付記 2026-10-10i の「controller 自身の操作は 5 秒」への注記。

commit（件名）:
- `trusted-login-reply-wait adr: …`
- `trusted-login-reply-wait fix: …`
- `trusted-login-reply-wait record: …`

## 試験（直す前と後）

1. `cargo nextest run -p task-worker --lib -E 'test(login_wait_tests) | test(sso_tests)'`
   - 直した後: 7 passed（15.5 s）。
   - 直す前の `read_response`（定数と可視性だけ残した）: 3 failed。daemon の slow は `Err("navigation_failed")`、launcher の slow は
     `Err(LaunchFailed)`（どちらも約 5.4 s で落ちる）、launcher の late は 15 秒の期限より前に落ちた。
   - 既存の fixture の試験が見つけられなかった理由: `ChromeFixture` は遅い host のために応答の上限を 30 秒に上げ、頁はすぐ答える。
     新しい試験は本番の 5 秒に戻し、頁の応答を server の側で遅らせる（host の負荷に依らない）。
2. 期限の `min` だけを直し `poll` を直さない途中の版では、slow の 2 件が落ちた（`poll` の 5 秒で切れる）。
3. `CELERIS_USERNS_TESTS=1 cargo nextest run -p task-api --test browser_h3_injection --no-fail-fast`（飛ばされた試験 0 件）
   - 直した後: 5 passed（injects_once 6.3 s・slow_login_page 13.1 s・past_deadline 20.4 s）。
   - 直す前の `read_response`: slow_login_page だけが落ちた。assert の文は
     `RunOutcome { terminal: Question { text: "Browser credential registration requested", … } … }; browser.credential_use summaries: ["navigation_failed"]`
     で、gate の失敗と同じ形。late は直す前も通る（扱いは変えていない）。

## 検査（提出時の HEAD で実行。基準は git merge-base HEAD main）

（最後の同期の後に埋める）

## 本番への移行

config の変更・DB の migration・手作業は無い。昇格の後、運用者は次を読むだけで確かめる。

1. daemon の経路: 昇格した release の後の `browser.credential_use` の進捗（GUI の run の記録か `celerisctl` の run の出力）で、
   login page の遅い site の run が `success` で終わり、`Browser credential registration requested` の Question が出ないこと。
   `navigation_failed` が残るときは、login page の応答が 15 秒を超えている（ADR D3。credential は今までどおり無効になる）。
2. launcher の経路: controller は launcher の process にあるので、launcher の binary を差し替えるまで直らない。差し替えは
   `docs/ops/browser-credential-login-v5.md` の「2. launcher の再 build と差し替え」の手順（root、人が実行）。差し替えるまでは
   launcher の経路の遅い login page は 5 秒で `launcher_authenticate_failed` になり、今までと同じく再登録を求める。
3. 次の release の gate で `browser_h3_injection` が落ちたら、assert の文の `browser.credential_use summaries` を見る。
   `navigation_failed` なら login page の応答が 15 秒を超えた（host の負荷）、ほかの code ならその code の失敗。

## 未解決事項

- gate で落ちた 2 回が 5 秒と 15 秒のどちらで落ちたかは未確認（上の「原因の確かめ直し」）。15 秒で落ちていたなら、gate の負荷では
  直した後も落ちうる。その場合は assert の文の summary と試験の時間で分かる。
- launcher の本番の binary の差し替えは人の作業（上の「本番への移行」2）。

## 提案

1. password を入れる前の navigation の失敗（login page が応答しない・15 秒を超えた・文書が出ない）では、登録済みの credential を
   無効にせず、run を再試行できる失敗にする。今は login page の側の障害だけで人が再登録を求められる。credential の扱いの境界の
   変更なので、人の決定が要る。選択肢の例: (a) 今のまま（どの失敗でも無効にする）、(b) `navigation_failed` のうち注入の前と
   分かるものは無効にせず、run を retryable な失敗にする、(c) 無効にせず、同じ credential での再試行を人に聞く wait を開く。
