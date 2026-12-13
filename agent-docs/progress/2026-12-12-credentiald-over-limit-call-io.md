---
title: credentiald の上限超えの拒否で call_raw が Error::Io を返す経路の再現と直し（injection_ipc の不安定な試験）
tasks: [01M9P4M5GATCYB3SXH3DCXYV03]
status: done
updated: 2026-12-13
---
# credentiald の上限超えの拒否で call_raw が Error::Io を返す経路の再現と直し（injection_ipc の不安定な試験）

完了日: 2026-12-13

WU ごとの記録は [repro.md](2026-12-12-credentiald-over-limit-call-io/repro.md)・
[fix.md](2026-12-12-credentiald-over-limit-call-io/fix.md)。規則と理由は
[ADR 2026-11-11-credentiald-passed-stream-wait](../adr/2026-11-11-credentiald-passed-stream-wait.md) の「付記（2026-12-12）」。
基準は `git merge-base HEAD main`。

## 結論

- `crates/celeris-credentiald/tests/injection_ipc.rs` の `concurrent_first_request_streams_over_the_limit_are_denied_unread` が
  release gate で時々 `call: Io` で落ちた原因は、client の `injection_ipc::call_raw` が応答を EOF まで読んでいた（`read_to_end`）こと。
  daemon が上限超えの接続を要求を読まずに閉じると、client の read が応答の後に `ECONNRESET` を返すか、client の `sendmsg` が
  `EPIPE` を返し、どちらも `Error::Io` になった。
- `call_raw` を ADR-0109 D1（1 接続 = 1 要求 = 1 応答、`u32` の長さ prefix）どおり長さ prefix の 1 応答だけを読む形に直した。
  上限超えの拒否は、どちらの順でも `invalid_request` の応答として返る。
- daemon の拒み方（要求を読まずに `invalid_request` を書いて閉じる）と上限 `MAX_WAITING_STREAMS` = 8 は変えていない。
  再試行・ignore・assert の弱化は使っていない。

## 依頼の出どころ

- 運用者が見つけた件。人（rmaeda）の決定を運用者が 2026-12-12T22:02:08Z に取り次いだ（chat message 01M9P4EQQXE5XYWBB7AG18R139）。
- release f8d2f6693252 の gate（2026-12-12T17:14Z、段 cargo-test）: `9184 tests run: 9183 passed (26 slow), 1 failed, 28 skipped`。
  落ちたのは `celeris-credentiald::injection_ipc concurrent_first_request_streams_over_the_limit_are_denied_unread`（0.048 秒）で、
  panic は `crates/celeris-credentiald/tests/injection_ipc.rs:384:63` の `call: Io`。
- release e20edfa7ec0a の gate（2026-11-11、段 cargo-test）: `8258 tests run: 8257 passed (21 slow), 1 failed, 23 skipped`。
  同じ試験が同じ `384:63` の `call: Io` で落ちた（0.033 秒）。
- 上の 2 つは closeout の run が gate の log（本番 host の `/local/celeris/state/releases/.build/<sha12>/.gate-cargo-test.log`、
  worker から読めた）の FAIL・Summary・panic の行で確かめた。
- 4aff94b5..f8d2f669 は `crates/celeris-credentiald` を変えていない（依頼の事実）。原因は以前からある競合で、その範囲の変更ではない。

## call: Io の経路

行番号は、daemon 側（`src/ipc.rs`）は提出時の HEAD（基準から差分なし）、client 側（`call_raw`）は直す前（commit
『credentiald-call-io repro: 記録の検査に workspace の clippy の結果を書く』の時点）のもの。詳細と strace は repro.md。

daemon 側（`crates/celeris-credentiald/src/ipc.rs`、`src/injection_ipc.rs`）:

1. `accept_injection`（ipc.rs 449）の `for stream in streams`（462）が、accept した接続を 1 本ずつ `admit_stream` に渡す。
2. `admit_stream`（ipc.rs 479）で `slots.try_take()`（485）が `None`（枠 8 本が埋まっている）なら、要求を読まずに
   `write_reply(&stream, &denied(InjectCode::InvalidRequest))`（490）を書き、関数を抜けて socket を close する。
3. `write_reply`（injection_ipc.rs 1123）は長さ prefix と JSON を `write_all` で書き、失敗は捨てる。daemon 側の syscall は失敗しない。

client 側（直す前の `crates/celeris-credentiald/src/injection_ipc.rs` の `call_raw`、1133 行から）:

4. 要求を sink FD（SCM_RIGHTS）付きで `sendmsg`（1174）で送り、失敗すると `Error::Io`（1176）。
5. `shutdown(Write)`（1178）の後、`take(4 + 64 KiB).read_to_end`（1180〜1183）で EOF まで読み、読みの失敗は `Error::Io`（1183）。

| 順 | 失敗する syscall（側） | errno | 直す前の call_raw の行 |
|---|---|---|---|
| 要求が先（daemon が close する時点で要求が受信 queue に未読で残る） | 応答の 4 + 59 byte を返した後の次の `recvfrom`（client、`read_to_end` の中） | `ECONNRESET`（104） | 1180〜1183 |
| close が先（client の送信の前に daemon が応答を書いて close） | `sendmsg`（client） | `EPIPE`（32、`MSG_NOSIGNAL` なので SIGPIPE は出ない） | 1174〜1176 |

- どちらの順でも、daemon が書いた `invalid_request` の応答は client の受信 queue に届いている（repro の試験
  `over_limit_call_raw_client_sees_econnreset_or_epipe_by_order` で観測）。
- 既存の試験は、黙った接続を閉じた（`acc.silent.clear()`）後の loop で `inject_raw_at` → `call_raw(...).expect("call")`（tests 384）を
  繰り返す。黙った接続の待ちの thread が枠を返す前に受付が loop の接続を判定すると、その接続は上限超えで拒否され、`call_raw` は
  拒否の応答を返さずに `Error::Io` を返して 384:63 で panic した。枠が戻るのと判定のどちらが先かは thread の scheduling で決まるので、
  gate で時々だけ落ちた。
- gate の 2 回の失敗が 2 つの順のどちらだったかは未確認（log は `call: Io` だけ）。

## 決定的な再現

- 試験: `crates/celeris-credentiald/tests/injection_ipc.rs` の `over_limit_call_denial_after_the_request_arrived_is_a_reply`（要求が先の順）。
  `Accepting::start_gated` の受付で黙った接続 8 本で枠を埋め、9 本目の接続を `admit_stream` に渡す前に、その接続に要求が届くのを
  `poll(POLLIN)` で待つ（読まない）。assert は `call_raw` が Ok を返し、応答が `ok: false`・`code: invalid_request` であること、sink に
  何も届かず provider の呼び出し数が変わらないこと、黙った接続はまだ待っていて 9 本目は待ちに入らないこと。
- close が先の順は `src/injection_ipc.rs` の試験 module `over_limit_call_tests` の `over_limit_call_denial_closed_before_the_request_is_a_reply`
  （fix で追加）。本番と同じ受付 `ipc::serve_injection_streams` に `UnixStream::pair` を渡し、待ちの thread を試験が持つ lock で止めて
  枠を戻さず、9 本目の client 側で daemon の close（`poll` の `POLLHUP`）を待ってから送る。
- 順序は `poll` と lock の出来事待ちだけで決める。CPU 負荷・sleep による調整・確率的な反復・cargo の並走は使っていない。

直す前と直した後の結果:

- 直す前（commit『credentiald-call-io repro: 上限超えの拒否で call_raw が Io を返す順を決定的に再現する試験と記録』の HEAD）:
  `cargo nextest run -p celeris-credentiald --test injection_ipc -E 'test(over_limit_call_)'` → **exit 100**、
  `2 tests run: 1 passed, 1 failed`。失敗は `injection_ipc.rs:384:63: call: Io`（release gate と同じ行）（repro.md）。
- closeout の run でも、直す前の 2 file（commit『credentiald-call-io repro: 記録の検査に workspace の clippy の結果を書く』の
  `src/injection_ipc.rs` と `tests/injection_ipc.rs`）を一時的に作業ツリーに戻して流し直した（流した後に `git checkout HEAD --` で
  戻した。commit していない）:
  `cargo nextest run -p celeris-credentiald --test injection_ipc -E 'test(over_limit_call_) | test(concurrent_first_request_streams_over_the_limit_are_denied_unread)'`
  → **exit 100**、`3 tests run: 2 passed, 1 failed, 18 skipped`。失敗は
  `over_limit_call_denial_after_the_request_arrived_is_a_reply` の `tests/injection_ipc.rs:384:63: call: Io`（0.022 秒）。
- 直した後（commit『credentiald-call-io fix: call_raw は長さ prefix の 1 応答を読み、上限超えの拒否を応答として返す』以降。
  closeout の run で提出時の HEAD で実行）:
  `cargo nextest run -p celeris-credentiald -E 'test(over_limit_call_) | test(call_on_stream_) | test(concurrent_first_request_streams_over_the_limit_are_denied_unread)'`
  → **exit 0**、`5 tests run: 5 passed, 93 skipped`。
- 直しの枝を外すと試験が落ちることも fix が確かめた（fix.md）: `sendmsg` の `EPIPE`・`ECONNRESET` の枝を外すと
  `over_limit_call_denial_closed_before_the_request_is_a_reply` が、frame の後の `ECONNRESET` の枝を外すと
  `over_limit_call_denial_after_the_request_arrived_is_a_reply` が `384:63` で落ちる（どちらも nextest exit 100）。

## 採った直しと ADR に照らした理由

- ADR-0109 D1 は wire を「1 接続 = 1 要求 = 1 応答。frame は `u32`（big endian）の長さ + JSON 本文」と決めている。応答の終わりは
  長さ prefix で決まり、EOF は wire の一部ではない。EOF まで読む直す前の `call_raw` が D1 から外れていた。
- ADR 2026-11-11-credentiald-passed-stream-wait D5 は、上限を超えた接続を「要求を読まずに `invalid_request` を書いて閉じる」と決めている。
  読まずに閉じれば、client には `ECONNRESET`（未読の要求を残した close）か `EPIPE`（close が先の送信）が必ず起こりうる。したがって
  この 2 つは D5 の拒み方の結果で、直すべきは daemon の順序ではなく、client が D1 どおり 1 応答を読み、拒否を応答として受け取ることと
  判断した。
- 実装（owner は `src/injection_ipc.rs` の `call_raw` だけ。提出時の HEAD の行）:
  - `call_raw`（1136）を接続と、接続済みの stream での送受信 `call_on_stream`（1149、pub にしない）に分けた。
  - `sendmsg`（1189）が `EPIPE` か `ECONNRESET` で失敗したときも応答を読みに進む（1193）。ほかの errno と短い書き込みは `Error::Io` のまま。
  - 長さを `read_exact`（1202）、本文を 64 KiB を上限に `read_exact`（1208）で読む。長さの上限超え・本文の途中の EOF は `Error::Invalid`
    （直す前の分類と同じ）。
  - frame の後の 1 回の read（1214）は 0 byte（EOF）か `ECONNRESET`（1217）を終わりとする。余分な byte は直す前どおり `Error::Invalid`。
- 採らなかった案（fix.md）: daemon が拒否の前に要求を読み捨てる・shutdown してから閉じる（D5 の「読まない」を変える。close が先の順の
  `EPIPE` は daemon 側では消せない）、試験で `Error::Io` を拒否として受け入れる（assert の弱化）、`call_raw` の再試行（禁止事項。枠が
  埋まっている間は同じ拒否になる）、上限の変更（禁止事項。競合は上限の値によらず起こる）。
- ADR の付記の場所: `agent-docs/adr/2026-11-11-credentiald-passed-stream-wait.md` の本文末の引用段落「付記（2026-12-12）」（105 行）。
  client の読み方、errno の 2 つの順、D5 と上限 8 を変えないこと、試験と記録への link を書いた。ADR-0109 の本文は変えていない。

## 変えていないもの

- daemon の拒み方（要求を読まずに `invalid_request` を書いて閉じる）と上限 `MAX_WAITING_STREAMS` = 8（ipc.rs 398）:
  `git diff --quiet $(git merge-base HEAD main) HEAD -- crates/celeris-credentiald/src/ipc.rs` → exit 0（差分なし）。
- 再試行・ignore・assert の弱化: 基準からの `crates/celeris-credentiald/` の差分で、消した行に `assert`・`expect` を含む行は 0 件、
  足した `#[ignore` は 0 件、`retry`・`再試行` を含む足した行は 0 件。既存の試験
  `concurrent_first_request_streams_over_the_limit_are_denied_unread` の本体と assert は変えていない（`tests/injection_ipc.rs` で変えたのは
  試験の helper の分割と 2 つの試験の説明文だけ。repro.md・fix.md）。
- 本番の DB・config・credential・release・daemon: この task の run はどれも触れていない（変えたのは repo の file だけ）。
- task 全体の差分は `crates/celeris-credentiald/`（`src/injection_ipc.rs`・`tests/injection_ipc.rs`）・`agent-docs/adr/`（上の ADR 1 件）・
  `agent-docs/progress/`（この file と repro.md・fix.md）に収まる。

## 変更（commit の件名）

- `credentiald-call-io repro: 上限超えの拒否で call_raw が Io を返す順を決定的に再現する試験と記録`
- `credentiald-call-io repro: 記録の検査に workspace の clippy の結果を書く`
- `credentiald-call-io fix: call_raw は長さ prefix の 1 応答を読み、上限超えの拒否を応答として返す`
- `credentiald-call-io fix: 記録 fix.md`
- `credentiald-call-io fix: 記録に test-affected の結果を書く`
- `credentiald-call-io closeout: task の進捗に経路・再現の exit code・直しの理由・変えていないもの・提案を書く`
- `credentiald-call-io closeout: 進捗に提出時の HEAD の検査の結果を書く`
- ほかに celeris の統合の commit（`integrate wu/<key> (phase <stage>)`）。

## 提出時の検査

提出時の HEAD（commit『credentiald-call-io closeout: task の進捗に経路・再現の exit code・…』の時点。この節を足した commit は
この file だけ）で実行。基準は `git merge-base HEAD main`（`CELERIS_WU_BASE` を外した）:

```
env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh   → exit 0（1272 秒）
  repo-health: mode=full、verdict=pass exit=0 findings=742 fail_grade=0 new=0 worsened=0 existing=742、repo_health_gate: all checks passed
  crates: celeris celeris-campaign celeris-credentiald celerisctl llm-proxy task-api task-dispatch task-worker
  nextest: 6647 tests run: 6647 passed (20 slow), 34 skipped
  web（celeris-credentiald が web の型の元の crate のため）: tsc -b 通過、Test Files 108 passed (108)、Tests 777 passed (777)、
    node --test: tests 110、pass 110、fail 0
  script bundle SKIP: 0 件
cargo clippy --workspace --all-targets -- -D warnings      → exit 0（106 秒）
cargo fmt --all -- --check                                 → exit 0（出力 0 行）
cargo nextest run -p celeris-credentiald -E 'test(over_limit_call_) | test(call_on_stream_) | test(concurrent_first_request_streams_over_the_limit_are_denied_unread)'
                                                           → exit 0。5 tests run: 5 passed, 93 skipped
sh scripts/dev/check-doc-links.sh                          → exit 0（check-doc-links: ok）
sh scripts/dev/check-adr-numbers.sh                        → exit 0（ok、494 files）
sh scripts/dev/progress-index.sh --check                   → exit 0（ok）
```

- 文書の検査 3 つはこの節を書いた後にも流し直した（結果は同じ）。
- 範囲: `git diff --name-only $(git merge-base HEAD main) HEAD` は 6 file（`crates/celeris-credentiald/src/injection_ipc.rs`・
  `crates/celeris-credentiald/tests/injection_ipc.rs`・ADR 1 件・進捗 3 件）で、受け入れ条件の 3 つの dir に収まる。closeout の
  WorkUnit の変更（`sh "$CELERIS_WU_SCOPE_PATHS"`）はこの file だけ。
- 検査の間に main は 9 commit 進んだ。この branch の変えた file との重なりは 0 件で、`git merge-tree --write-tree HEAD main` は
  exit 0（衝突なし）。この WorkUnit は main を取り込んでいない。main の取り込みは review の前に celeris が task branch で行う。

## 未解決

- release gate の 2 回の失敗（f8d2f6693252、e20edfa7ec0a）が 2 つの順のどちらだったかは未確認（gate の log は `call: Io` だけ）。
  直した `call_raw` はどちらの順でも応答を返し、両方の順を決定的に作る試験がある。

## 提案

- task-worker の injection の client（`crates/task-worker/src/browser_cdp_credential_ipc.rs`。`UnixInjectionClient` と
  `PassedInjectionStream` の両方が `start_on_stream` を通る本番の client）を確かめた結果（この task の範囲外。変えていない）:
  - `start_on_stream`（170）は要求を `sendmsg`（210）で送り、応答は `UnixPending::finish`（114〜131）が長さ prefix の 4 byte と本文を
    `read_exact` で読む。EOF まで読まないので、要求が先の順（応答の後の `ECONNRESET`）は応答として返る。この task の不具合と同じ
    形ではない。
  - close が先の順では、`sendmsg` が `EPIPE` で -1 を返し、`if sent != …`（213）で `InjectionError::SinkFailed` を返す。daemon が書いた
    `invalid_request` の応答は読まれず、`broker_denial`（`browser_cdp_sink.rs` 1744）の `BrokerRejected("invalid_request")` にならない。
    失敗であることは同じで、違うのは拒否の理由の分類だけ。この順を作る試験は task-worker に無い（`MAX_WAITING_STREAMS`・
    `over_limit` を grep して 0 件）。
  - 提案: 別 task で、`start_on_stream` も `sendmsg` の `EPIPE`・`ECONNRESET` の後に応答を読み、上限超えの拒否を
    `BrokerRejected("invalid_request")` として返すかを、ADR 2026-11-11-credentiald-passed-stream-wait の付記（2026-12-12）に照らして
    決める。直すなら、close が先の順を出来事待ちで作る試験を同じ task で足す。

## 本番への移行

- config・DB の変更は無い。直しは `celeris-credentiald` の client の関数 `call_raw`（と、それを呼ぶ `injection_ipc::call`）だけなので、
  この変更を含む release に入れば効く。人の作業は要らない。
- closeout の run が grep で確かめた範囲では、repo の中で `call_raw`・`injection_ipc::call` を呼ぶのは試験だけ
  （`crates/celeris-credentiald/tests/`、`crates/task-worker/tests/browser_injection_attacks.rs` 581）。本番の injection の client は
  task-worker の `start_on_stream`（上の「提案」）で、この task は変えていない。release で変わるのは、gate の試験が時々落ちなくなることと、
  `call_raw` を使う試験・道具が拒否を応答として受け取ることになる。
