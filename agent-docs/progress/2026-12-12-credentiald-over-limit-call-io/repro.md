---
title: credentiald-call-io repro — 上限超えの拒否で call_raw が Error::Io を返す経路と決定的な再現
tasks: [01M9P4M5GATCYB3SXH3DCXYV03]
status: done
updated: 2026-12-12
---
# credentiald-call-io repro（WorkUnit repro）

結論: `injection.sock` の受付は、枠（`ipc::MAX_WAITING_STREAMS` = 8）が埋まっているとき、上限を超えた接続の要求を
読まずに `invalid_request` を書いて close する。client の `injection_ipc::call_raw` は応答を EOF まで読む
（`read_to_end`）ので、要求が daemon の close より先に届いた順では、応答を受け取った後の `recvfrom` が
`ECONNRESET` を返し、`Error::Io` になる。close が先の順では `sendmsg` が `EPIPE` を返し、やはり `Error::Io` になる。
要求が先の順を決定的に作る試験 `over_limit_call_denial_after_the_request_arrived_is_a_reply` を
`crates/celeris-credentiald/tests/injection_ipc.rs` に足した。直す前のコードで release gate と同じ
`injection_ipc.rs:384:63` の `call: Io` で落ちる（nextest exit 100）。この WorkUnit では直していない（`src/` の差分なし）。
基準は `$CELERIS_WU_BASE`。

## 経路（コードの行。行番号はこの WorkUnit の HEAD のもの）

daemon 側（`crates/celeris-credentiald/src/ipc.rs`、`src/injection_ipc.rs`）:

1. `accept_injection`（ipc.rs 449）の `for stream in streams`（462）が、accept した接続を 1 本ずつ `admit_stream` に渡す。
2. `admit_stream`（ipc.rs 479）で `slots.try_take()` が `None`（487、枠 8 本が埋まっている）なら、待ちの thread を
   起こさず、要求を読まずに `write_reply(&stream, &denied(InjectCode::InvalidRequest))`（490）を呼ぶ。関数を抜けると
   `Arc<UnixStream>` が drop されて socket が close される。
3. `write_reply`（injection_ipc.rs 1123）は 4 byte の長さ prefix と JSON を `write_all`（1128、std の `send`）で書き、
   失敗は捨てる。shutdown はしない。

client 側（`crates/celeris-credentiald/src/injection_ipc.rs` の `call_raw`、1133 行から）:

4. `connect` の後、長さ prefix 付きの要求を sink FD（SCM_RIGHTS）付きで `sendmsg`（1174）で送る。`n < 0` なら
   `Error::Io`（1175）。
5. `shutdown(Write)`（1178）の後、`take(4 + 64 KiB).read_to_end`（1180〜1183）で EOF まで読み、読みの失敗は
   `map_err(|_| Error::Io)` で `Error::Io` になる。長さ prefix で 1 応答を区切って読むのではない。

2 つの順と errno（観測は下の「再現」の試験と strace）:

| 順 | 失敗する syscall（側） | errno | call_raw の行 |
|---|---|---|---|
| 要求が先（daemon が close する時点で要求が受信 queue に未読で残る） | 応答の 4 + 59 byte を返した後の次の `recvfrom`（client、`read_to_end` の中） | `ECONNRESET`（104） | 1180〜1183 の `read_to_end` |
| close が先（client の送信の前に daemon が応答を書いて close） | `sendmsg`（client） | `EPIPE`（32、`MSG_NOSIGNAL` なので SIGPIPE は出ない） | 1174〜1175 |

- daemon 側の syscall（応答の `send` と `close`）は失敗しない。daemon の `write_all` の結果は捨てられる。
- close が先の順でも、応答は client の受信 queue に届いている。試験 `over_limit_call_raw_client_sees_econnreset_or_epipe_by_order`
  で、`EPIPE` の後に長さ prefix の応答（`invalid_request`）が読め、その後の read が EOF（0）になることを観測した。
- 仕組みの説明（この run では kernel の source を読んでいない。観測と合う説明として書く）: Linux の AF_UNIX の
  stream socket は、受信 queue に未読の data を残して close すると相手の socket に `ECONNRESET` の error を立て、
  相手の read は queue の data を返し切った後の呼び出しでその error を返す。close された相手への送信は `EPIPE` になる。

既存の試験の失敗との対応:

- `concurrent_first_request_streams_over_the_limit_are_denied_unread`（tests/injection_ipc.rs 1219）の後半は、
  `acc.silent.clear()`（1255）で黙った接続を閉じ、loop（1257〜1265）で `inject_raw_at`（1258）→ `call_raw(...).expect("call")`
  （384）を繰り返す。黙った接続の待ちの thread が枠を返す前に受付が loop の接続を判定すると、その接続は上限超えで
  読まれずに拒否され、`call_raw` は応答を返せずに `Error::Io` を返して 384:63 で panic する。loop は拒否の応答
  （`invalid_request`）を受け取って繰り返す設計（1263 の assert）だが、`call_raw` がその応答を返さないので届かない。
  枠が戻るのが先か判定が先かは thread の scheduling で決まるので、release gate（2026-12-12 の f8d2f6693252、
  2026-11-11 の e20edfa7ec0a）で時々だけ落ちた。gate の落ち方が 2 つの順のどちらだったかは未確認（log は `call: Io` だけ）。
- 同じ試験の前半の `offer_and_read_code` は `sendmsg` の結果を捨て、長さ prefix の 1 応答だけを読む（EOF まで読まない）
  ので、どちらの順でも通る。

## 再現

足した試験（どちらも tests/injection_ipc.rs、接頭辞 `over_limit_call_`）:

- `over_limit_call_denial_after_the_request_arrived_is_a_reply`（1307）: `Accepting::start_gated` の受付で黙った接続
  8 本で枠を埋め、9 本目に `inject_raw_at`（= `call_raw`）で要求を送る。受付の iterator は 9 本目以降の接続を
  `admit_stream` に渡す前に、その接続に要求が届くのを `poll(POLLIN)` で待つ（読まない。保険 60 秒）。これで
  「要求が先」の順が毎回起きる。assert は `call_raw` が Ok を返し、応答が `ok: false`・`code: invalid_request`、
  sink に何も届かず、provider の呼び出し数が変わらず、黙った接続はまだ待っていて、9 本目は待ちに入らないこと。
  直す前は `call_raw` が `Error::Io` を返し、`inject_raw_at` の `expect("call")`（384:63）で落ちる。
- `over_limit_call_raw_client_sees_econnreset_or_epipe_by_order`（1340）: 同じ枠の埋め方で、生の client
  （`send_with_sink` と `read_reply_code`）が 2 つの順の errno を `io::Error::raw_os_error` で観測する。
  要求が先: `sendmsg` が全 byte を送り、応答の後の read が `ECONNRESET`。close が先（client が `poll` で POLLHUP を
  待ってから送る）: `sendmsg` が `EPIPE`、応答は読め、その後の read は 0。直す前も通る（kernel の振る舞いと、
  daemon が要求を読まずに close したことの記録）。

試験の helper の変更（既存の試験と assert は変えていない）:

- `Accepting::start` は `Accepting::start_gated(fx, |_, _| {})` を呼ぶ形にした。`start_gated` は accept した接続を
  `take_while` の後で i 本目（0 起点）として `gate(i, &stream)` に渡してから受付に渡す。drop の起こしの接続は
  `take_while` で止まるので gate に渡らない。
- `offer_and_read_code` の本体を `send_with_sink`（sendmsg の結果を返す）と `read_reply_code`（長さ prefix の 1 応答を
  読む）に分けた。`offer_and_read_code` の挙動（sendmsg の結果を捨てる・1 応答だけ読む）は同じ。

CPU 負荷・sleep による調整・確率的な反復は使っていない。順序は受付の thread の `poll(POLLIN)` と client の
`poll`（POLLHUP）の出来事待ちだけで決める。

再現の command と結果（直す前の HEAD = この WorkUnit の commit で実行）:

- `cargo nextest run -p celeris-credentiald --test injection_ipc -E 'test(over_limit_call_)'` → exit 100。
  2 tests run: 1 passed（errno の観測）, 1 failed。失敗は
  `panicked at crates/celeris-credentiald/tests/injection_ipc.rs:384:63: call: Io`（0.019 秒）。
- `cargo nextest run -p celeris-credentiald --test injection_ipc` → exit 100。21 tests run: 20 passed, 1 failed
  （失敗は上の 1 件だけ。既存の 19 件は通過）。
- 決定性の確認（試験の外で 1 回だけ行った手動の確認。試験は反復しない）: 試験 binary を `--exact` で 20 回ずつ実行し、
  `over_limit_call_denial_after_the_request_arrived_is_a_reply` は 20/20 回 384:63 の `call: Io` で失敗、
  `over_limit_call_raw_client_sees_econnreset_or_epipe_by_order` は 20/20 回通過。
- strace（`strace -f -e trace=sendmsg,recvfrom,read,shutdown,close,poll,accept4,write` で上の失敗する試験を 1 回）の要点:

```
1282033 poll([{fd=26, events=POLLIN}], 1, 60000 <unfinished ...>      # 受付: 9 本目に要求が届くのを待つ
1282021 sendmsg(29, {... iov_len=515 ... SCM_RIGHTS ...}, MSG_NOSIGNAL) = 515   # call_raw 1174
1282033 <... poll resumed>) = 1 ([{fd=26, revents=POLLIN}])
1282021 shutdown(29, SHUT_WR) = 0                                       # call_raw 1178
1282021 recvfrom(29, "\0\0\0;{\"v\":1,\"request_id\":\"\",\"ok\":", 32, ...) = 32
1282033 close(26 <unfinished ...>                                       # admit_stream を抜けて close
1282021 <... recvfrom resumed>"false,\"code\":\"invalid_request\"}", 32, ...) = 31
1282021 recvfrom(29, ..., 1, 0, NULL, NULL) = -1 ECONNRESET (Connection reset by peer)   # read_to_end → Error::Io
```

（daemon の応答の書き込みは std の `send`（`sendto`）で、trace の対象に入れていないので出ていない。）

## 検査（提出時の HEAD で実行）

- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（1 分 47 秒）。
- `cargo fmt --all -- --check` → exit 0。
- `git diff --stat $CELERIS_WU_BASE HEAD -- crates/celeris-credentiald/src` → 差分なし。
- `bash scripts/dev/test-affected.sh` はこの WorkUnit では実行していない。意図して落ちる再現の試験があるので
  exit 100 になる。直しの後の検査は WorkUnit fix と closeout が行う。

## commit

- 『credentiald-call-io repro: 上限超えの拒否で call_raw が Io を返す順を決定的に再現する試験と記録』
- 『credentiald-call-io repro: 記録の検査に workspace の clippy の結果を書く』

## WorkUnit fix への申し送り（事実だけ）

- 要求が先の順は、`call_raw` が長さ prefix の 1 応答だけを読めば（`read_to_end` で EOF まで読まなければ）応答を返せる。
- close が先の順では、`call_raw` は `sendmsg` の `EPIPE` で 1175 から戻る。この順でも応答は受信 queue にあり読める
  （`over_limit_call_raw_client_sees_econnreset_or_epipe_by_order` で観測）。`call_raw` からこの順を決定的に作る口は
  この試験には無い（`connect` と `sendmsg` の間に止める点が `call_raw` の中にない）。
