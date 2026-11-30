---
title: TOTP のクラスタの再接続が「timed out waiting for ssh」だけで失敗する（pegasus）
tasks: [01M8MZZG0Y1S3PME38V40ZH9JW]
status: done
updated: 2026-11-30
---
# TOTP のクラスタの再接続が「timed out waiting for ssh」だけで失敗する（pegasus）

完了日: 2026-11-30

設計は `agent-docs/adr/2026-11-30-cluster-connect-stage-and-login-node-fallback.md`（ADR-0032 に付記）。

## 原因（偽の ssh で確かめた）

1. master の argv に `ConnectTimeout` が無く、banner を返さない pegasus03 に ssh が待ち続ける間に `PROMPT_TIMEOUT`（30 秒）が尽きる。
2. 時間切れの経路（`start_totp` の `Ok(Ok(None))`）が stderr を読まずに ssh を殺し、値の無い `Timeout` を返していた。
   段階も理由も応答・journal に出なかった。
3. ssh が先に終わっても、プロンプトの読み手は `PROMPT_TIMEOUT` まで待っていた（ssh の終了を見ていなかった）。
   `ConnectTimeout` を足すだけでは、TCP の失敗でも 30 秒待ってから返っていた。
4. `HostName` が 1 台に固定され、代わりのノードを試す手段が無い。
5. 他の原因: 初めての接続先の host key の確認のプロンプトを検証コードのプロンプトとして扱っていた（候補を試すと表に出る）。

偽の ssh の再現: `totp_tcp_unreachable_returns_the_ssh_reason_before_the_prompt_timeout`（ssh が banner の時間切れの文言で
すぐ終わる）、`totp_prompt_timeout_returns_prompt_wait_with_the_ssh_stderr`（ssh が生きたままプロンプトを出さない）。
pegasus のログインノードには認証を試していない（運用者の TCP・banner の確認だけを使った）。

## 変更（commit の件名）

- adr: クラスタ接続の失敗を段階と ssh の理由で返し、ログインノードの代わりを順に試す
- cluster connect: 失敗を段階と ssh の stderr で返し、ConnectTimeout とログインノードの代わり・host key の確認を足す
- cluster connect: 画面に止まった段階と ssh の出力、host key の確認を出し、API 文書に host-key を足す
- task-api: クラスタの route を clusters::routes に移す（router の行数の閾値）
- celerisctl: 試験の ClusterConfig に fallback_hostnames を足す
- adr: CoS の除外表に /clusters/{id}/connect/host-key を足す
- progress: クラスタ接続の段階とログインノードの代わりの進捗

消したもの: `ClusterConnectError::Timeout`、`ClusterConnectError::Failed(String)`（`Failed(ClusterConnectFailure)` に置き換え）、
`ClusterAdminError::Failed(String)`（`Failed { detail, stage, stderr_tail }`）、`ClusterConnectSession::stderr_detail`、
`start_totp` の中のプロンプト待ちの重複（`await_prompt` に一本化。host key の受諾の後も同じ経路を使う）。

## 条件ごとの証拠（提出時の HEAD で実行）

- 条件 0（ADR）: 実装の前の commit「adr: クラスタ接続の失敗を…」で ADR を足し、ADR-0032 に付記した。
- 条件 1（段階と stderr、TCP は PROMPT_TIMEOUT を待たない）:
  - `cargo nextest run -p task-worker cluster_login` → 36 passed（新しい試験 7 本を含む）。
  - `totp_tcp_unreachable_…`: `stage = tcp_connect`、`timed_out = false`、stderr に `banner exchange`、argv に `ConnectTimeout=10`、
    `prompt_timeout` 20 秒に対して 10 秒未満で返る。
  - `totp_prompt_timeout_…`: `stage = prompt_wait`、`timed_out = true`、stderr の末尾が返る。
  - API: `connect_maps_failed_to_502_with_the_stage_and_the_ssh_stderr`（502 の本文に `stage`・`stderr_tail`）。
  - 失敗注入（修正を外して実行し、元に戻した）:
    - 読み手の ssh の終了の検査を外す → `totp_tcp_unreachable_…` が FAIL（20.014 秒で返り「must return on the ssh exit」）。
    - 失敗の stderr を空にし、`ConnectTimeout` を argv から外す → `totp_tcp_unreachable_…` と `totp_prompt_timeout_…` が FAIL。
- 条件 2（ログインノードの扱い・host key・画面）:
  - `totp_falls_back_to_the_next_hostname_with_the_same_control_path`: 主と 1 台目の候補が `tcp_connect` で落ち、2 台目の候補を
    `HostName=good.example`・主の `ControlPath`・celeris の known_hosts を先頭にした `UserKnownHostsFile` で試し、`needs_code` が返る。
    `StrictHostKeyChecking` は argv に無い。
  - `fallback_reports_every_hostname_and_stops_on_other_stages`: 全て落ちたら接続先ごとの stderr を並べる。`prompt_wait` では候補へ進まない。
  - `unknown_host_key_is_a_separate_prompt_before_the_code`: 未知の host key は `NeedsHostKey`、`accept_host_key` が `yes` を渡し、
    その後の検証コードが `NeedsCode`。API は `host_key_accept_returns_the_next_prompt_and_needs_a_token`。
  - 失敗注入: host key の判定を外す → `unknown_host_key_…` が FAIL。候補へ進む条件を外す → `totp_falls_back_…` が FAIL。
  - web: `web/features/ops/clusters-screen.test.tsx` の「クラスタの接続の失敗」3 本（段階の名前と ssh の出力、プロンプト待ち、
    host key の確認で検証コードの入力欄を出さない）。
- 条件 3（検査）: 下の「検査」節。

## 検査（提出時の HEAD で実行）

基準は `git merge-base HEAD main`。
- `cargo fmt --all -- --check` → exit 0。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `bash scripts/dev/test-affected.sh` → exit 0。対象は celeris・celeris-campaign・celerisctl・llm-proxy・task-api・task-dispatch・
  task-worker と web（typecheck+unit）。repo-health は verdict=pass（fail_grade=0、new=0、worsened=0）、web の tsc -b 合格、
  vitest 108 files / 777 tests 合格、nextest 6418 tests 全て合格（32 skipped）、doc test 合格。
- 経緯: 1 回目の test-affected（commit「adr: CoS の除外表に…」の前）は nextest 6418 中 1 件 FAIL
  （`cos_ops_registry_matches_adr_domain_assignment_and_exclusions`: 新しい route が ADR 2026-10-09-cos-operations-all-mutations の
  除外表に無かった）。表に足して直し、上の全体の再実行で合格した。

## 本番への移行

1. この変更を含む release の昇格の後に、本番の config の `[[clusters]] id = "pegasus"` に次を足す（人の操作。旧い release は未知のキーで
   起動に失敗するので、昇格の前に足さない）:
   ```toml
   fallback_hostnames = ["pegasus01.ccs.tsukuba.ac.jp", "pegasus02.ccs.tsukuba.ac.jp"]
   ```
   設定の再読込か daemon の再起動で反映する（`[[clusters]]` の再読込の扱いは既存の規則のまま）。
2. 実機の確認（TOTP の入力が要るので人だけができる）:
   - クラスタ画面で pegasus の「接続」を押す。pegasus03 が落ちたままなら、約 10 秒後に pegasus01 の host key の確認が
     「接続先の host key の確認（検証コードではありません）」として出る。fingerprint を CCS の公開している値と照らし、
     「この host key を信頼して続ける」を押す。次に検証コードの欄が出るので TOTP を入れる。
   - 確認: `ssh -O check pegasus` が `Master running` を返す。`GET /api/v1/clusters` の pegasus が `connected = true`。
     `~/.local/state/celeris/ssh_known_hosts` に pegasus01 の key が入り、`~/.ssh/known_hosts` は変わっていない。
   - journal に `cluster: trying a fallback hostname`（hostname=pegasus01…）が出る。
   - pegasus03 が戻った後は、主の接続先（pegasus03）が先に使われる。
3. ログインノード同士で `/work`・NQSV・bnode150 への経路が同じかの確認（未確認。人に依頼する）:
   - pegasus01 と pegasus03 に入り、`df -h /work/NBB/rmaeda` と `ls /work/NBB/rmaeda` が同じ file system・同じ中身か。
   - `qstat -Q`（NQSV）が両方で同じキューを返し、wait 中の job 331289.nqsv が pegasus01 から `qstat 331289` で見えるか。
   - pegasus01 から `nc -z -w 3 10.110.0.150 18000`（bnode150 の Qwen）が通るか。通らなければ tunnel の forward は pegasus03 専用と分かる。
   - どれかが違えば、その結果を書いて `fallback_hostnames` から外す。

## 未解決事項

- 画面を開き直したとき、host key の確認中のセッションは `connect_pending` だけが残り、画面は検証コードの欄を出す
  （`GET /clusters` は待っている答えの種類を持たない）。その欄からコードを送ると 409 になる。「接続」を押し直せば host key の確認が出直す。
- ディスパッチャの publickey の自動接続（8 秒の上限）は候補を試さない（ADR D3）。
- ssh が host key の確認を askpass に出すこと（`SSH_ASKPASS_REQUIRE=force`、tty 無し）は実機で未確認。出ない場合は `host_key` の段階の
  失敗（`Host key verification failed`）として画面に出る。

## 提案

- `GET /clusters` の `connect_pending` を、待っている答えの種類（`code` | `host_key`）にすると、画面の開き直しでも正しい欄が出る。
