---
title: strategy-root / ipc-limit-race — credentiald の上限の拒否の試験が送信の失敗で落ちる競合を、試験の helper で直す
tasks: [01M9BP6YRRS6FHTWB8N9HSKEFA]
status: done
updated: 2026-12-09
---
# strategy-root / ipc-limit-race（WU）

完了日: 2026-12-09

基準は `$CELERIS_WU_BASE`。task の final review の受け入れ条件 4（test-affected）が、この task が変えていない
`crates/celeris-credentiald/tests/injection_ipc.rs` の `concurrent_first_request_streams_over_the_limit_are_denied_unread` で
落ちた（384 行 `call: Io`）。2026-11-11 の [cluster-job-early-wakeup の進捗](../../2026-11-11-cluster-job-early-wakeup.md) にも
同じ失敗があり、そこでは原因は未確定とされていた。この WU は試験だけを直した。本番のコード `crates/celeris-credentiald/src/` は
変えていない（一時の変更もしていない）。

## 原因
- 試験の後半は、黙った接続を閉じて枠が戻るまで注入を繰り返す。その loop は `inject_raw_at` →
  `injection_ipc::call_raw(...).expect("call")` を使っていた。
- 枠が戻る前の接続は、受付（`ipc.rs` の `admit_stream`）が要求を読まずに `invalid_request` を書いて close する
  （[ADR 2026-11-11-credentiald-passed-stream-wait](../../../adr/2026-11-11-credentiald-passed-stream-wait.md) D5）。
- `call_raw` はこの拒否された接続では、送る順によらず `Error::Io` を返す。一時の変更で 2 つの経路を確かめた（下の「検出の確認」）。
  - 受付の close が client の `sendmsg` より先: `sendmsg` が `EPIPE` になり、`call_raw` は送信の失敗で `Io` を返す。
  - client の `sendmsg` が close より先: 要求は受付の socket に読まれずに残り、close で client 側に `ECONNRESET` が立つ。
    `call_raw` の `read_to_end` は応答の 63 byte を読んだ後の読みで `ECONNRESET` を受け、`Io` を返す。
- loop は `invalid_request` の応答だけを扱う作りで、拒否の回の `Io` を扱わない。旧い試験は、1 回目の注入までに受付の
  待ちの thread が枠を返していたときだけ通っていた。負荷の下で受付が先に `try_take` を呼ぶと、1 回目が拒否になり panic した。
- 前半の 9 本目の拒否は `offer_and_read_code`（送信の失敗を無視し、長さつきの応答を `read_exact` で読む）を使っていたので落ちなかった。

## 実装前 brief
1. 根本原因: 試験の loop が拒否の回に `call_raw` を使う。`call_raw` は拒否された接続で必ず `Io` を返す（上の 2 経路）。
   症状は 384 行の `expect("call")` の panic。
2. 責務 owner: 試験 `crates/celeris-credentiald/tests/injection_ipc.rs` の helper と loop。受付（`ipc.rs`）は D5 どおりに
   拒否を書いて閉じており、`call_raw` は controller の injection client として 1 要求 1 応答を読む本番の関数なので、どちらも直さない。
3. 既存の再利用先: 前半の `offer_and_read_code` の送り方と読み方、`seqpacket`・`mux`・`Accepting`・`fx.calls()`・`fx.journal()`。
4. 選択肢: (a) loop で `call_raw` の `Io` を拒否として扱う（`Io` が拒否なのか別の失敗なのかを区別できず、assert が弱まる）。
   (b) `call_raw` を直す（本番の変更。範囲外）。(c) 応答全体を返す helper に置き換え、loop をそれで回す。(c) を採った。
5. 新しい状態・分岐・fallback・port: 無し（試験の helper だけ）。
6. 撤去対象: `offer_and_read_code`（応答の code だけを返す旧い helper）。`offer`・`read_reply`・`offer_and_read_reply` に置き換えた。
7. 不変条件: 下の「試験と守る不変条件」。

## 変更（commit は件名で挙げる）
- `strategy-root ipc-limit-race: credentiald の上限の試験が拒否の後の送信の失敗でも応答を読む` —
  `crates/celeris-credentiald/tests/injection_ipc.rs` だけを変えた。
  - `offer_and_read_code` を消し、次の 3 つに分けた。
    - `offer`: 要求（長さ 4 byte + body）を sink FD 1 本つきで 1 回 `sendmsg` し、送れた byte 数か `io::Error` を返す。
    - `read_reply`: 長さつきの応答を `read_exact` で長さの分だけ読み、`InjectionReply` を返す。その後の EOF・`ECONNRESET` は読まない。
    - `offer_and_read_reply`: connect し、read timeout を `IO_TIMEOUT + 5 秒` にし、送信の失敗を無視して `read_reply` の結果を返す。
  - `concurrent_first_request_streams_over_the_limit_are_denied_unread`:
    - 前半の 9 本目は `offer_and_read_reply` に移した。assert（`invalid_request`・`IO_TIMEOUT` の内・sink に何も届かない・provider 0 回・
      journal 不変・黙った接続が待ち続ける・待ちに入らない）は変えていない。
    - 枠の戻りを待つ loop は、毎回 `seqpacket` と `mux` を作って `offer_and_read_reply` を呼ぶ。拒否の回は `invalid_request` を確かめ、
      10 ms 後に繰り返す（保険 60 秒は今のまま）。拒否の回に「sink に frame が届かない」「`fx.calls() == before`」も確かめる（足した assert）。
      成功の回は `reply.ok`、mux の frame に SENTINEL があること、`fx.calls() == before + 1` を確かめる（frame の assert は旧い loop に
      無く、足した）。
  - 試験 `concurrent_first_request_denial_is_read_when_the_send_fails` を足した。

## 試験と守る不変条件
| 試験 | 守る不変条件 | 既存の試験で検出できなかった理由 |
|---|---|---|
| `concurrent_first_request_denial_is_read_when_the_send_fails`（新規） | D5: 枠の外の接続では、受付が拒否を書いて閉じた後に client が要求を送っても（送信は `EPIPE`）、client は `invalid_request` を読める。sink に frame は届かず、provider は呼ばれず、audit の journal は変わらず、黙った接続は待ち続け、拒否された接続は待ちに入らない | 既存の `_denied_unread` の前半は connect の直後に送るので、送信が close より先か後かは実行ごとに変わり、「close の後に送る」順を毎回は作らない。`ipc.rs` の `accept_tests` は `UnixStream::pair` の client 側で要求を送らずに読むだけで、送信の失敗を通らない |
| `concurrent_first_request_streams_over_the_limit_are_denied_unread`（helper を置き換え） | D5: 上限の拒否は lease・provider・journal に触れない。黙った接続を閉じると枠が戻り、同じ lease で 1 回だけ注入できる | （既存の試験。今回は loop が拒否の回で panic しないように直した） |

新しい試験の順の作り方: 枠を `MAX_WAITING_STREAMS`（8）本の黙った接続で埋め、9 本目を connect する。
read timeout 60 秒の blocking な `recv(MSG_PEEK)` で拒否の応答が書かれたことを読み捨てずに待ち、続けて `poll(POLLRDHUP)`（保険 60 秒）で
受付の close（`POLLHUP`）を待つ。その後に `offer` で要求を送り、送信が `BrokenPipe` で失敗したことを assert してから `read_reply` で読む。
sleep で順序を作っていない。待ちはどれも出来事（応答の到着・close）で解ける。CPU を焼く loop は無い。
objective は `recv(MSG_PEEK)` で待ってから送る形を指定していた。close の待ちを足したのは、試験の名の「送信が失敗する」を毎回の事実にして
assert するため（`recv(MSG_PEEK)` だけでは close と送信の順が実行ごとに変わる）。

## 検出の確認（一時の変更。commit していない。確認の後 `git checkout` で戻し、`git diff HEAD` が空であることを確かめた）
1. 新しい試験の順（拒否の書き込みと close の後に送る）で、`call_raw` の connect の後の手順（`src/injection_ipc.rs` の `call_raw` の
   本体の写し: `sendmsg` → 失敗なら `Error::Io`、`shutdown(Write)`、`read_to_end`）を `.expect("call")` で呼ぶ形に置き換えた。
   `cargo test -p celeris-credentiald --test injection_ipc -- concurrent_first_request_denial_is_read_when_the_send_fails` → FAILED、
   `sendmsg failed: Broken pipe (os error 32)` の後に `call: Io` で panic。新しい試験は `call_raw` の読み方では通らない。
2. 枠が埋まった間に本物の `injection_ipc::call_raw` を 20 回呼ぶ一時の試験: 20 回とも `Err(Io)`。同じ間に connect の直後に送る
   写しを 20 回: 20 回とも送信は通り、`read_to_end` が 63 byte の後に `Connection reset by peer (os error 104)` で失敗した。
   拒否された接続では `call_raw` は送る順によらず `Io` になる（原因の 2 経路）。
3. 旧い loop（`inject_raw_at` = `call_raw`）に戻し、`acc.silent.clear()` を 1 回目の注入の後に移して、1 回目を必ず拒否の回にした。
   `cargo test -p celeris-credentiald --test injection_ipc -- concurrent_first_request_streams_over_the_limit_are_denied_unread` →
   FAILED、`panicked at crates/celeris-credentiald/tests/injection_ipc.rs:384:63: call: Io`。final review と同じ行・同じ message を決定的に再現した。
4. 新しい loop で同じく 1 回目を拒否の回にした（`acc.silent.clear()` を 1 回目の後へ）: 拒否 1 回の後に注入が通り、ok（1 passed）。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `cargo test -p celeris-credentiald --test injection_ipc` → exit 0、20 passed（新しい試験 1 件を含む）
- `git diff $CELERIS_WU_BASE..HEAD -- crates/celeris-credentiald/src/` → 差分 0 行
- `bash scripts/dev/test-affected.sh` → exit 0。対象 crate は celeris・celeris-campaign・celeris-credentiald・celerisctl・llm-proxy・task-api・task-dispatch・task-worker。nextest は 6593 tests run、6593 passed、35 skipped。web の型検査（tsc -b）と unit は 108 files・777 tests passed。repo health は all checks passed
- `cargo clippy --workspace -- -D warnings` → exit 0（`cargo clippy -p celeris-credentiald --tests -- -D warnings` も exit 0）
- `cargo fmt --all -- --check` → exit 0

## 未解決事項
- `call_raw`（controller の injection client が使う本番の関数）は、上限で拒否された接続では応答を読めても `Io` を返す。
  呼び出し側は拒否の理由（`invalid_request`）を受け取れない。本番の挙動の変更なので、この WU（試験だけ）では直していない。

## 提案
- `call_raw` を、送信の失敗の後も長さつきの応答を `read_exact` で読み、応答があれば返す形にするかを別 task で検討することを提案する。
  直すなら `ipc.rs` の D5 の拒否が controller に `invalid_request` として届くことを試験で確かめる。
