# 2026-12-16 trusted login の navigation の間の controller の応答待ちは login の期限（15 秒）まで

状態: 採用（task 01M9XWG8HS9EE671SFR8E17NQB）

関係: [ADR-0109](0109-browser-p4b-injection-ipc-cdp-sink.md)（「移動開始から 15 秒以内に … 待つ。期限まで現れなければ
`navigation_failed`」の節）、[ADR-0110](0110-browser-p4b-h3-shared-cdp-trusted-selector.md)（H3 と trusted login）、
[ADR 2026-10-09-browser-launcher-credential-release](2026-10-09-browser-launcher-credential-release.md)（launcher の `authenticate`
も 15 秒待つ）、[ADR 2026-10-09-browser-credential-username-and-post-login-read](2026-10-09-browser-credential-username-and-post-login-read.md)
付記 2026-10-10i（agent の command の応答待ちを 25 秒にした。controller の command は対象外のまま）。

## 背景

release の gate（1e5d90bab196 と b6662a972649）で `task-api::browser_h3_injection production_h3_injects_once_without_exposure` が、
run-login の結果が Done でなく Question「Browser credential registration requested」になって落ちた。

trusted login は controller（`browser_cdp_sink::CdpController`）が login page へ `Page.navigate` を送って始まる。Chrome は
server の応答（header）が届くまで `Page.navigate` に答えない。controller の command の応答待ちは `TIMEOUT`（5 秒）で、
`read_response` は login の navigation が文書を待つ間だけ、それと login の期限（`begin_login_navigation` の 15 秒）の
**小さい方**を使っていた。このため login page の最初の応答が 5 秒を超えると、ADR-0109 が決めた 15 秒の待ちの途中で
`Page.navigate` が失敗した。

- daemon の経路（`browser_auth::inject_h3`）: `navigation_failed` → `browser.rs` の credential の区間の失敗 →
  `credential_failure_reentry` が登録済みの credential を無効にし、登録の wait を開き直す（人に再登録を求める）。
- launcher の経路（`browser_launcher::backend::run_login`）: 同じ `CdpController` の同じ `read_response` を通る。
  `Page.navigate` の失敗は `LaunchFailed`（文書の待ちの期限切れは `Timeout`）→ launcher の `Response::Error` → worker の
  summary `launcher_authenticate_failed` → 同じ `credential_failure_reentry`。

試験の固定の HTTPS server を止める（SIGSTOP）か、login page の応答を 6 秒遅らせると、両方の経路で決定的に再現する。

## 決定

D1（応答待ちの期限）: login の navigation が文書を待つ間（`begin_login_navigation` から、`login_password_document` が
password の文書を見つけるまで）、controller の command の応答待ちの期限は login の navigation の期限そのものにする
（`read_response`）。5 秒（`TIMEOUT`）との小さい方をやめる。agent の command（25 秒）と controller の fetch（40 秒）は、
期限が 15 秒より短くなるので今までと同じ値になる。文書を待っていない間（文書を見つけた後・submit の後・login の外）は
今までどおり 5 秒・25 秒・40 秒。daemon の経路と launcher の経路は同じ `CdpController` を使うので、両方がこの 1 か所で直る。

D2（期限の値）: login の期限は 15 秒のまま変えない。ADR-0109 が「移動開始から 15 秒以内」と決めた値で、launcher の ADR も
同じ値を書いている。2 つの経路に別々に書かれていた `Duration::from_secs(15)` を `browser_cdp_sink::LOGIN_NAVIGATION_TIMEOUT`
の 1 つにする。gate の失敗が 5 秒と 15 秒のどちらで起きたかは gate の log からは分からない（D4 で以後は分かる）。
15 秒を超えた例は見つかっていないので、値を延ばす根拠は無い。

D3（期限を超えたとき）: 扱いは変えない。daemon の経路は `navigation_failed`、launcher の経路は `LaunchFailed`（文書の待ちは
`Timeout`）で worker の summary は `launcher_authenticate_failed`。どちらも password を入れる前に終わり（credentiald への注入の
要求は 0 件）、`credential_failure_reentry` が登録済みの credential を無効にして登録の wait を開き直す（Question
「Browser credential registration requested」）。password を入れる前の navigation の失敗で credential を無効にしない案は
credential の扱いの境界の変更なので、この ADR では採らない（人の決定が要る。進捗の提案に書く）。

D4（試験の失敗の文）: `browser_h3_injection` の run-login の assert の文に、worker の出力の `browser.credential_use` の
summary（固定の code）を出す。summary は `[a-z0-9_]` だけの code のときだけ出し、それ以外の形は出さない（credential の値が
assert の文と gate の log に出ないようにする）。

## 守ること

- 注入は 1 回だけ（credentiald への注入の要求 1 件、auth section の記録は開く・閉じるの 2 回）、6 つの観測面に credential が
  出ないという `browser_h3_injection` の判定は弱めない。遅い login page の場合も同じ判定を当てる。
- password を入れた後の失敗の扱い（submit の待ち 5 秒、post-login の待ち、`clear_injected_values`）は変えない。
- 期限は ADR-0109 の 15 秒で、試験は期限を延ばさない。

## 試験

- `browser::login_wait_tests`（実 Chromium、userns なし）: login page が 6 秒遅れても、応答の上限を本番の 5 秒にした controller で
  daemon の経路の `complete_trusted_login` と launcher の経路の `run_login` が password を 1 回入れて成功する（直す前は
  `navigation_failed`・`LaunchFailed`）。期限を超える応答は期限で `navigation_failed` / `LaunchFailed` になり、注入の要求は 0 件。
- `task-api::browser_h3_injection`（`CELERIS_USERNS_TESTS=1`）: login page を 6 秒遅らせた run-login が Done で終わり、注入 1 回・
  6 面の走査が通る。17 秒遅らせた run-login は Question「Browser credential registration requested」、summary `navigation_failed`、
  fixture は password を受け取らず、credential は無効になり、6 面の走査が通る。
