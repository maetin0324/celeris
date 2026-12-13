---
title: credentiald-call-io fix — call_raw を長さ prefix の 1 応答として読み、上限超えの拒否を応答として返す
tasks: [01M9P4M5GATCYB3SXH3DCXYV03]
status: done
updated: 2026-12-12
---
# credentiald-call-io fix（WorkUnit fix）

結論: client の `injection_ipc::call_raw` を、ADR-0109 D1 の「1 接続 = 1 要求 = 1 応答」どおり長さ prefix の
1 応答だけを読む形に直した。D5 の上限超えの拒否（daemon が要求を読まずに `invalid_request` を書いて閉じる）は、
要求が先の順（応答の後の read が `ECONNRESET`）でも close が先の順（`sendmsg` が `EPIPE`）でも、`Error::Io` ではなく
`invalid_request` の応答として返る。daemon の拒み方と上限 `MAX_WAITING_STREAMS` = 8 は変えていない
（`crates/celeris-credentiald/src/ipc.rs` に main 基準の差分なし）。基準は `$CELERIS_WU_BASE`。

## 採った案と理由（ADR と照らして）

- ADR-0109 D1 は wire を「1 接続 = 1 要求 = 1 応答。frame は `u32`（big endian）の長さ + JSON 本文」と決めている。
  応答の終わりは長さ prefix で決まり、EOF は wire の一部ではない。直す前の `call_raw` は `read_to_end` で EOF まで読んで
  いたので、D5 の拒否で daemon が未読の要求を残して close すると、応答を読み終えた後の read が `ECONNRESET` を返して
  `Error::Io` になった（repro.md の経路）。
- ADR 2026-11-11-credentiald-passed-stream-wait D5 は、9 本目の接続を「要求を読まずに `invalid_request` を書いて閉じる」と
  決めている。読まずに閉じれば Linux の AF_UNIX は相手に `ECONNRESET`（未読の要求を残した close）か `EPIPE`（close が先の
  送信）を返すので、この 2 つは D5 の拒み方から必ず起こる結果で、client が受け止めるべきものと判断した。daemon 側で要求を
  読んでから閉じる案は、D5 の「読まない」を変えるので採らなかった（下）。
- 付記（2026-12-12）を ADR 2026-11-11-credentiald-passed-stream-wait の本文末に足した（client の読み方、errno の 2 つの順、
  D5 と上限 8 を変えないこと）。

実装（owner は `crates/celeris-credentiald/src/injection_ipc.rs` の `call_raw` だけ）:

1. `call_raw` を接続（`UnixStream::connect`）と、接続済みの stream での送受信 `call_on_stream`（pub にしない）に分けた。
2. 応答は 4 byte の長さを `read_exact` で読み、本文は 64 KiB（`MAX_REPLY`）を上限に `read_exact` で読む。長さが上限を
   超える・本文が途中で EOF になるときは `Error::Invalid`（直す前の `take(4 + 64 KiB).read_to_end` の後の長さ照合と同じ分類）。
3. frame の後の 1 回の read（`take(1).read_to_end`）は 0 byte（EOF）か `ECONNRESET` を終わりとして応答を返す。余分な byte は
   直す前どおり `Error::Invalid`、ほかの error（期限切れなど）は `Error::Io`。
4. `sendmsg` が `EPIPE` か `ECONNRESET` で失敗したときも応答を読みに進む。ほかの errno と短い書き込みは `Error::Io` のまま。
   daemon が応答を書かずに閉じていれば、長さの `read_exact` が EOF になり `Error::Io` を返す。

## 採らなかった案

- daemon（`admit_stream`）が拒否の前に要求を読み捨てる・shutdown してから閉じる: D5 の「要求を読まずに拒む」を変え、
  task の禁止事項（拒み方を変えない）に当たる。要求が先の順の `ECONNRESET` は消せても、close が先の順の `EPIPE` は
  daemon 側では消せないので、client を直す必要は残る。
- 試験側で `Error::Io` を拒否として受け入れる（assert を緩める）: task の禁止事項（assert の弱化）に当たり、本番の client も
  拒否の理由（`invalid_request`）を受け取れないままになる。
- `call_raw` に再試行を足す: task の禁止事項。枠が埋まっている間は再試行しても同じ拒否になる。
- 上限 `MAX_WAITING_STREAMS` を変える: task の禁止事項。競合の順は上限の値によらず起こる。

## 試験

足した試験（`src/injection_ipc.rs` の試験 module `over_limit_call_tests`、`#[cfg(all(test, feature = "same-uid-harness"))]`。
`same-uid-harness` は crate の dev-dependency で試験の build に常に入る）:

- `over_limit_call_denial_closed_before_the_request_is_a_reply`（close が先の順 = `EPIPE`）: 本番と同じ受付
  `ipc::serve_injection_streams` に `UnixStream::pair` の daemon 側 9 本を渡す。待ちの thread は待ちに入る直前（`on_wait`）で
  試験が持つ lock を待つので、試験が離すまで 8 本の枠は戻らない。9 本目の client 側で daemon の close（`poll` の `POLLHUP`、
  保険 60 秒）を待ってから `call_on_stream` で送る。assert は応答が `ok: false`・`code: invalid_request` であることと、
  終わった後に待ちに入った thread の数がちょうど 8（9 本目は待ちに入らない）であること。
- `call_on_stream_reads_one_length_prefixed_reply`: daemon 役が frame を書いて閉じた pair で、正しい frame は返り、frame の後の
  余分な byte・64 KiB を超える長さ・途中で切れた本文は `Error::Invalid` になることを確かめる（直す前の分類を保つ）。

要求が先の順（`ECONNRESET`）は repro の試験 `over_limit_call_denial_after_the_request_arrived_is_a_reply`
（`tests/injection_ipc.rs`）がそのまま確かめる。`tests/injection_ipc.rs` は 2 つの試験の説明文だけを直した後の
挙動に合わせた（試験の本体と assert は変えていない）。

直しの枝が試験で押さえられていることの確認（一時的にコードを戻し、確認後に `git checkout` で元に戻した。commit していない）:

- `sendmsg` の `EPIPE`・`ECONNRESET` の枝を外す（どの errno でも `Error::Io`）→
  `cargo nextest run -p celeris-credentiald -E 'test(over_limit_call_) | test(call_on_stream_)'` exit 100。
  `over_limit_call_denial_closed_before_the_request_is_a_reply` が `src/injection_ipc.rs:1505:69: the denial is a reply: Io`、
  `call_on_stream_reads_one_length_prefixed_reply` が 1533:9 で失敗（4 tests run: 2 passed, 2 failed）。
- frame の後の `ECONNRESET` の枝を外す → 同じ command で exit 100。
  `over_limit_call_denial_after_the_request_arrived_is_a_reply` が `tests/injection_ipc.rs:384:63`（release gate と同じ行の
  `call: Io`）で失敗（4 tests run: 3 passed, 1 failed）。

CPU 負荷・sleep による調整・確率的な反復・再試行・ignore は使っていない。順序は lock と `poll`（`POLLHUP`）の出来事待ちで決める。

## 検査（提出時の HEAD で実行）

- `cargo nextest run -p celeris-credentiald -E 'test(over_limit_call_) | test(call_on_stream_) | test(concurrent_first_request_streams_over_the_limit_are_denied_unread)'`
  → exit 0。5 tests run: 5 passed（`over_limit_call_` 3 件、`call_on_stream_` 1 件、
  `concurrent_first_request_streams_over_the_limit_are_denied_unread`）。
- `cargo nextest run -p celeris-credentiald` → exit 0。96 tests run: 96 passed, 2 skipped。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（1 分 30 秒）。
- `cargo fmt --all -- --check` → exit 0。
- `git diff --quiet $(git merge-base HEAD main) HEAD -- crates/celeris-credentiald/src/ipc.rs` → exit 0（差分なし）。
- 範囲: `sh "$CELERIS_WU_SCOPE_PATHS"` の変更 path は ADR 1 件・`crates/celeris-credentiald/src/injection_ipc.rs`・
  `crates/celeris-credentiald/tests/injection_ipc.rs`・この fix.md。
- `bash scripts/dev/test-affected.sh` → exit 0（17 分 49 秒）。対象は celeris-credentiald と逆依存の celeris・
  celeris-campaign・celerisctl・llm-proxy・task-api・task-dispatch・task-worker、web の typecheck+unit。nextest は
  6647 tests run: 6647 passed, 34 skipped、web の vitest は 108 files・777 tests passed、repo health は mode=full で
  verdict=pass（new=0、worsened=0）。実行は commit『credentiald-call-io fix: 記録 fix.md』の HEAD（コードは最後の commit と
  同じ。後の commit はこの記録の追記だけ）。

## commit

- 『credentiald-call-io fix: call_raw は長さ prefix の 1 応答を読み、上限超えの拒否を応答として返す』
- 『credentiald-call-io fix: 記録 fix.md』
- 『credentiald-call-io fix: 記録に test-affected の結果を書く』

## 未解決事項

- release gate の 2 回の失敗（f8d2f6693252、e20edfa7ec0a）が 2 つの順のどちらだったかは未確認（gate の log は `call: Io` だけ）。
  直した `call_raw` はどちらの順でも応答を返す。
