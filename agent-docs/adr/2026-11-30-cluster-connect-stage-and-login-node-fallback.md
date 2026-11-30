# クラスタ接続の失敗を段階と ssh の理由で返し、ログインノードの代わりを順に試す

- 日付: 2026-11-30
- 状態: Accepted（task 01M8MZZG0Y1S3PME38V40ZH9JW。人（rmaeda）の依頼「pegasus の接続が切れたので再接続しようとしたが、
  クラスタ画面からできない。原因を調べて修正する task を起票して」、2026-11-30）
- 関連: ADR-0032（D4・D5 に付記する）、ADR-0060、ADR-0062、ADR-0078

## 1. 事象（2026-11-30 UTC、本番 release e6cfba0d0d89）

- 00:52:05Z に pegasus の master が `check_failed` で落ちた（uptime 131651 秒）。01:04:33Z に人がクラスタ画面の
  「接続」を押すと、`POST /api/v1/clusters/pegasus/connect` は 502 `cluster_connect_failed`、`detail` は
  `timed out waiting for ssh` の一文だけだった。どこで止まったか・ssh が何と言ったかは画面にも journal にも無い。
- 運用者の確認（認証は試していない）: `~/.ssh/config` の `Host pegasus` は `HostName pegasus03.ccs.tsukuba.ac.jp` に
  固定。pegasus03 の 22 番は TCP は開くが 8〜15 秒の間 banner が返らない。pegasus01・pegasus02 は即座に
  `SSH-2.0-OpenSSH_8.9p1` を返す。`~/.ssh/known_hosts` には pegasus03 の host key しか無い。

## 2. 原因（偽の ssh で確かめた。試験は §7）

1. master の argv に `ConnectTimeout` が無い。ssh は TCP の接続と banner の交換を OS の再送が尽きるまで待つ
   （banner が返らない相手には上限が無い）。その間に `cluster_admin::PROMPT_TIMEOUT`（30 秒）が尽き、
   `start_totp` は「プロンプトが来なかった」として `ClusterConnectError::Timeout` を返す。
2. 時間切れの経路（`start_totp` の `Ok(Ok(None))`）は `session.cancel()` で ssh を殺し、**stderr を読まずに捨てていた**。
   `Timeout` は値を持たないので、段階も理由も上へ届かない。
3. `HostName` が 1 台に固定されているので、そのノードが落ちると代わりのノードを試す手段が celeris に無い。
   人が `~/.ssh/config` を書き換えるしかなかった。
4. 既知の欠陥（今回の事象の原因ではないが、3 を直すと表に出る）: 初めての接続先では ssh が host key の確認を
   askpass に出す（`Are you sure you want to continue connecting (yes/no/[fingerprint])?`）。従来の実装は最初の
   プロンプトを検証コードのプロンプトとして人に見せ、人が入れた値を host key の答えとして ssh に渡していた。
   その後に来る本当の検証コードのプロンプトは誰も読まないので、必ず時間切れになる。

## 3. 決定

### D1. 失敗を段階と ssh の stderr の末尾で返す

`ClusterConnectError` の `Timeout` と `Failed(String)` を、段階・時間切れか・stderr の末尾を持つ
`Failed(ClusterConnectFailure)` 1 つに置き換える（旧い 2 つの variant は消す）。段階は 4 つ:

| stage | 意味 | 決め方 |
|---|---|---|
| `tcp_connect` | TCP の接続と banner の交換 | プロンプトが来る前に ssh が終わり、stderr が接続の失敗（`connect to host`・`Connection timed out`・`banner exchange`・`Connection refused`・`No route to host`・`Could not resolve hostname`・`Network is unreachable`・`kex_exchange_identification`・`Connection closed by`・`Connection reset by`）を示す |
| `host_key` | host key の確認 | stderr が `Host key verification failed` か `REMOTE HOST IDENTIFICATION HAS CHANGED` を示す。または host key の確認のプロンプトで止まった（人が答えなかった） |
| `prompt_wait` | 認証のプロンプト待ち | 上の 2 つに当たらないまま ssh が終わった、または `PROMPT_TIMEOUT` まで ssh が生きたままプロンプトを出さなかった |
| `code_verify` | 検証コードの検証 | コードを渡した後、`CODE_WAIT` 以内に `-O check` が通らなかった |

段階の分類は ssh の意味を持つ `task_worker::cluster_login`（`classify_ssh_stderr`）だけが行う。時間切れの経路でも
ssh を落とした後に stderr を（上限付きで）読み切ってから返す。

`POST /clusters/{id}/connect` の 502 `cluster_connect_failed` は、`detail`（一行の説明）に加えて拡張欄
`stage`（上の 4 つ）と `stderr_tail`（ssh の stderr の末尾、`truncate_detail` の上限）を持つ。
`POST /clusters/{id}/connect/host-key`（D4）の失敗も同じ形で返す。クラスタ画面は段階を日本語の名前
（TCP の接続・host key の確認・認証のプロンプト待ち・コードの検証）で出し、stderr の末尾を整形済みの文として出す。

ADR-0032 D4 は変えない: 検証コードは ssh の stderr に入らない（askpass の標準出力で渡す）ので、`stderr_tail` に
検証コードは現れない。プロンプト文字列はログに出さない。journal の `cluster: connect failed` には stage を足す
（stderr の末尾はホスト名・ユーザ名を含みうるので journal には出さず、応答にだけ載せる）。

### D2. master の argv に `-o ConnectTimeout=10` を足す

publickey・totp の両経路の master の argv に `-o ConnectTimeout=10` を足す（`[[clusters]]` の欄にはしない）。

値の理由:
- 生きているログインノードは banner を即座に返す（pegasus01・pegasus02 の実測。キャンパス網の RTT は数 ms）。
  10 秒あれば、生きているノードを切ることは無い。
- GUI の接続の `PROMPT_TIMEOUT`（30 秒）・`CONNECT_TIMEOUT`（30 秒）より十分短く、ssh 自身の理由
  （`Connection timed out during banner exchange` 等）が時間切れより先に返る。ディスパッチャの publickey の自動接続の
  `AUTO_CONNECT_TIMEOUT`（8 秒）は tick を止めないための上限で、そちらが先に尽きる（従来どおり cooldown に落ちる）。
- D3 で接続先の候補を順に試すとき、主の接続先と候補 2 台が全て `tcp_connect` で落ちても 30 秒の待ちに収まる。
- OpenSSH の `ConnectTimeout` は TCP の接続と SSH の banner の交換の両方に効く（ssh_config(5)。home-dev の
  OpenSSH_9.9p1）。pegasus03 のように TCP だけ開いて banner が返らない相手でも 10 秒で返る。

コマンドラインの `-o` は `~/.ssh/config` より優先されるので、人の設定を変えずに効く（ADR-0062 A と同じ）。

### D3. ログインノードが落ちたら、設定にある接続先の候補を順に試す

`[[clusters]] fallback_hostnames = ["pegasus01.ccs.tsukuba.ac.jp", "pegasus02.ccs.tsukuba.ac.jp"]`（既定は空）。

- まず従来どおり `host`（ssh の Host 名。`~/.ssh/config` の `HostName` に従う）で試す。その試みが **`tcp_connect` で
  落ちたときだけ**、次の候補を `ssh -o HostName=<候補> -o ControlPath=<host の ControlPath> ... -M -N <host>` で試す。
  `host_key`・`prompt_wait`・`code_verify` で落ちたときは次へ進まない（host key の不一致や認証の失敗を別のノードで
  やり直さない。ロックアウトを避ける）。
- `ControlPath` を固定する理由: ssh の `%h` は `HostName` に置き換わった後の名前なので（home-dev の
  `ssh -G -o HostName=foo bar` で確認）、`HostName` を変えるだけでは socket の path が変わり、`ssh -O check <host>` と
  `SshWorkspace` の多重化の client が master を見つけられない。celeris は `ssh -G <host>` が出す `controlpath`
  （展開済み）を読み、候補の master にもその path を渡す。`ssh -G` は設定を読むだけでネットワークに出ない。
  `controlpath` が無い（`none`）なら候補は試さない（ADR-0018 の前提が欠けている。`tcp_connect` の失敗を返す）。
- 候補の host key の検証には、celeris の known_hosts（`$XDG_STATE_HOME/celeris/ssh_known_hosts`、無ければ
  `~/.local/state/celeris/ssh_known_hosts`）を先頭に、`ssh -G <host>` の `userknownhostsfile` を後ろに並べた
  `-o UserKnownHostsFile=...` を渡す。ssh は新しい host key を先頭の file に書くので、人が D4 で信頼した host key は
  celeris の file に入り、人の `~/.ssh/known_hosts` は変わらない。既に人の known_hosts にある key はそのまま使う。
- 候補を試したことは journal の `cluster: trying a fallback hostname`（`hostname` 欄）に出す。
- 候補を試すのは GUI の接続（`cluster_admin`）だけ。ディスパッチャの publickey の自動接続は 8 秒の上限に候補を試す
  余裕が無いので、候補を使わない（落ちたら従来どおり cooldown。人が GUI から接続すれば候補が使われる）。
- 試みの間の上限は共有する: `PROMPT_TIMEOUT`（publickey は `CONNECT_TIMEOUT`）は全ての試みを合わせた上限。
  全て `tcp_connect` で落ちたら、段階は `tcp_connect`、`stderr_tail` は接続先ごとに `[<名前>]` を付けて並べる。

採らなかった案:
- **画面で人に別の接続先を選ばせる**: 候補の一覧はどのみち設定に要る。人がノードの生死を見て選び直す手間が
  増えるだけで、選んだノードが落ちていれば同じ失敗をもう一度待つ。
- **人に `~/.ssh/config` の変更を案内するだけにする**: 今回の事象そのもの（人が画面から直せない）が残る。
- **celeris が `~/.ssh/config`・`~/.ssh/known_hosts` を書き換える**: 人の設定の正本を 2 つにし、他の道具の挙動まで
  変える。依頼で禁じられている。
- **`pegasus.ccs.tsukuba.ac.jp`（DNS の round robin）を `HostName` に使う**: どのノードに当たるか決まらず、
  落ちたノードに当たれば同じ失敗になる。host key もノードごとに確認が要る。
- **候補を並列に試す**: TOTP では人の入力が 1 回で済む接続先は 1 つだけで、並列にすると複数のノードに認証の
  試みが残る。

### D4. host key の確認は飛ばさず、検証コードと別のプロンプトとして人に見せる

- `StrictHostKeyChecking=no`・`accept-new` は渡さない（人の設定の `ask` のまま）。
- askpass に来たプロンプトが host key の確認（`authenticity of host`・`continue connecting`・`key fingerprint` の
  いずれかを含む）なら、`POST /clusters/{id}/connect` は `{"kind": "needs_host_key", "prompt": "<ssh のプロンプトの全文。
  fingerprint を含む>"}` を返す。画面は検証コードの入力欄を出さず、fingerprint の全文と「この host key を信頼して続ける」
  「接続を取り消す」を出す。
- 人が「信頼して続ける」を押すと `POST /clusters/{id}/connect/host-key` が ssh に `yes` を渡し、次のプロンプト
  （検証コード）か接続の成立か失敗を `POST /clusters/{id}/connect` と同じ形で返す。検証コードの入力欄
  （`/connect/code`）に host key の答えを入れる経路は無い（`/connect/code` は host key の確認中のセッションには
  409 `cluster_connect_not_started` を返す）。「取り消す」は従来の `DELETE /clusters/{id}/connect`。
- publickey の経路（`BatchMode=yes`）と、人の設定が `StrictHostKeyChecking yes` の場合は、ssh が
  `Host key verification failed.` で終わり、`host_key` の段階の失敗として返る（次の候補へは進まない）。

## 4. 試験

偽の ssh（`crates/task-worker/src/cluster_login/tests.rs`）で外部ネットワークに出ずに確かめる。TCP がつながらない場合は、
偽の ssh が `ConnectTimeout` の値を argv から読み、その秒数ではなく即座に（試験では遅延なしで）ssh と同じ文言を
stderr に書いて終わる。prompt の時間切れは試験から短い `prompt_timeout` を注入する（sleep に頼った判定はしない。
偽の ssh は親が生きている間だけ待つ）。

- totp・TCP がつながらない: `stage = tcp_connect`、`stderr_tail` に ssh の文言、`timed_out = false`、
  `prompt_timeout`（試験では 30 秒）より十分前に返る。master の argv に `ConnectTimeout=10` がある。
- totp・プロンプトが来ないまま時間切れ: `stage = prompt_wait`、`timed_out = true`、`stderr_tail` に ssh が出した文言。
- 候補: 主の接続先が `tcp_connect` で落ちると、次の候補を `HostName`・固定した `ControlPath`・celeris の known_hosts 付きで
  試す。`prompt_wait` で落ちたときは候補へ進まない。
- host key: 未知の接続先では `needs_host_key` が返り、`yes` を渡すと次の検証コードのプロンプトが `needs_code` で返る。
- API（`crates/task-api/tests/cluster_connect_admin.rs`）: 502 の本文に `stage`・`stderr_tail` が載る。
  `/connect/host-key` の写像。
- web（`web/features/ops/clusters-screen.test.tsx`）: 502 の `stage`・`stderr_tail` を画面が段階の名前と一緒に出す。
  `needs_host_key` で fingerprint の全文と「信頼して続ける」が出て、検証コードの入力欄は出ない。

## 5. 本番への移行

- 昇格の後、本番の config の `[[clusters]] id = "pegasus"` に `fallback_hostnames = ["pegasus01.ccs.tsukuba.ac.jp",
  "pegasus02.ccs.tsukuba.ac.jp"]` を足す（人の操作。この欄を知らない旧い release は未知のキーで起動に失敗するので、
  昇格の前に足さない）。
- 実機の確認（TOTP の入力が要るので人だけができる）と、ログインノード同士で `/work`・NQSV・bnode150 への経路が
  同じかの確認の手順は、task の進捗ファイルの「本番への移行」節に書く。
