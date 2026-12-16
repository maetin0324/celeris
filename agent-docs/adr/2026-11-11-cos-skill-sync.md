---
tasks: [01M75722RHE7ZQ6KS09FMSXD3V, 01M9Y7AAFFDEA4TSP03BF2A0PV]
---
# ADR 2026-11-11: CoS の skill の正本は repo、KB は配備先。昇格で写し、版が合わなければ CoS run を起こさない

- 状態: 採用（実装済み）。
- 関係: [ADR 2026-10-05 cos-chat-home](2026-10-05-cos-chat-home.md) D3/D6（`[cos.triage]` の policy_skill・policy_version）、
  [ADR 2026-10-28 cos-session-policy-key](2026-10-28-cos-session-policy-key.md)（版と skill の hash を session key に入れる）、
  [ADR 2026-10-28 cos-routine-delegated-answers](2026-10-28-cos-routine-delegated-answers.md)（policy_version の bump の手順）、
  [ADR-0127](0127-skills-native-delivery.md)（KB の `skills/<name>/` からの配送）、
  [ADR-0122](0122-ui-ux-external-skills.md) D1（`celerisctl skills import`）、[ADR-0041](0041-self-improvement-loop-hardening.md) D4（どの `promote.sh` を走らせるか）、
  [ADR 2026-10-11 破壊的変更](2026-10-11-breaking-changes-by-default.md)。
- 記録: [進捗](../progress/2026-11-11-cos-skill-sync.md)。

## 背景

CoS の run は skill を本番の KB（`[knowledge] root` の `skills/`）から読み、repo の `config/skills/` は読まない。
repo の skill を KB に写す段はどこにも無く、人が手で写していた。2026-11-11 に operator が読み取りで確かめた本番は次のとおり。

- KB の `cos-inbox-triage` の `metadata.version` は 10、本番 config の `[cos.triage] policy_version` は "11"
  （2026-11-05 の release の A7 の commit で 10→11）。daemon は 11 を CoS に渡し、CoS は 10 の方針で一次対応していた。
- Core（`task_worker::cos_chat::core`）が読めと書く `cos-operator/consult.md` と、`cos-operator/SKILL.md` が指す
  `project-controller.md` が KB に無かった。

version を上げても KB が古いままでは、CoS は版の違う方針で動き、それを誰も検出しない。

## 決定

### D1: 正本は repo、KB の `skills/<CoS の skill>/` は配備先

CoS の skill（`config/skills/cos-operator`・`config/skills/cos-inbox-triage`）の正本は repo。KB の同名の dir は
release の写しで、人や curation が KB の側で直さない（直した分は次の配備で上書きされる）。直すときは repo を変え、
release と昇格を通す。KB の他のページ（curation が書いた `projects/` など、CoS 以外の skill）は配備で変えない。

### D2: release に写しを入れ、昇格で KB に写して KB の git に commit する

- `release.sh` は gate の通った作業ツリーの `config/skills/<name>/`（`scripts/selfdeploy/cos-skills.txt` に並べた名前だけ）を
  release の `skills/<name>/` に入れる。release は本番に触れない（ADR-0040 D5 のまま）。
- `promote.sh` は昇格を記録した後（credentiald の切り替えと同じ位置）に
  `sync-skills.sh <release> <knowledge root>` を呼ぶ。`sync-skills.sh` は `cos-skills.txt` の各 dir を KB の
  `skills/<name>/` と丸ごと置き換え（release に無い file は消す）、その path だけを `git add` して、差があれば
  `selfdeploy: sync CoS skills from release <sha12>` で commit する。他の path は stage しないので、curation の未 commit の変更も
  commit されない。KB が git でなければ写すだけ。`rollback.sh` も戻した先の release で同じ段を呼ぶ。
- この ADR より前に作った release（rollback の戻り先など）は `skills/` を持たない。そのときは KB を変えずに log に残して終わる（exit 0）。
  KB が config と合わなければ D3 が CoS run を止めて知らせる。release.sh は束ねられなければ release を作らないので、新しい release は必ず `skills/` を持つ。
- 写しの失敗は昇格を取り消さない（daemon は既に新しい）。exit 4 と log で知らせ、D3 が CoS run を止めて受信箱に出す。
- KB の場所は `$SD_CONFIG` の `[knowledge] root`（相対なら config の dir 基準、`~` を展開）。欄が無い・config の file が無いときは
  daemon と同じ既定 `~/.local/share/celeris/knowledge`。config があるのに読めない（TOML の誤り、root が文字列でない）ときは
  既定の場所を推測して写さず、写しの失敗（exit 4）にする。別の場所に写して成功と記録すると、本当の KB が古いまま残るため。
- 時機を昇格の後にした理由: 昇格の前に写すと、昇格が失敗して旧 daemon に戻ったときに KB だけが新しくなる。
  昇格の後なら、D3 が CoS run を止めるのは、新しい daemon が起きてから同じ `promote.sh` が写し終えるまでの間だけになる。
- どの `promote.sh` が写すか: 昇格を走らせるのは **いま動いている版（`current`）の** `promote.sh`（ADR-0041 D4。
  Web の「昇格」と `POST /releases/{sha12}/promote` も同じ）。写しの段は、この変更を含む release が一度昇格されて
  `current` になった後の昇格から働く。**この変更を含む release の最初の昇格**は写しの段の無い旧い `promote.sh` が走るので、
  KB は変わらない。そのときは運用者が昇格の直後に `sync-skills.sh` を手で 1 回実行する（手順は進捗の「本番への移行」）。
  それまでの間、D3 が CoS run を止めて受信箱に 1 件知らせる。`rollback.sh` も、写しの段を持つ版のものを走らせたときだけ写す。
- 既存の `celerisctl skills import`（ADR-0122 D1、`task_ops::knowledge::skills_put`）は使わない。あれは取り込みで、
  release に無い古い file を消さず、front matter に `source:` を足し、skill ごとに commit する。配備は KB の dir を
  release と同じ内容に置き換える必要があり、意味が違う。

### D3: CoS run の claim の前に skill と config を照らす（版の組ごとに 1 回知らせる）

dispatcher の CoS の tick（`tick_cos_chat_launch`）は、新しい run を claim する前に
`task_dispatch::cos_skill_gate::SkillGate::ready` を呼ぶ（照合そのものは純粋な `task_ops::cos_skill_gate::check`、
知らせの記録と log は dispatcher 側の `SkillGate`）。次のどれかなら claim せず（queue の発言・受信箱の件・relay・plan の
再判定のどれも run を起こさない）、`false` を返す。

1. `[cos.triage] policy_skill` の `SKILL.md` の front matter の `metadata.version` が `[cos.triage] policy_version` と違う（無いも違う）。
2. Core が読めと書く file（`CORE_SKILL_FILES`: `cos-operator/{SKILL.md,consult.md,operations.md,deploy.md}`）が無い。
3. `cos-operator` と policy skill の `SKILL.md` が同じ dir の `.md` を link（`](x.md)`）しているのに、その file が無い。

止めたときは notice（`NoticeKind::BadNews`、group `bad_news:cos:skill_drift`）を 1 件記録する。source key は
`cos:skill-drift:<skill>:<skill の版>:<policy_version>:<無い file>` で、同じ組は notice store が 1 回しか数えないので、
tick を重ねても daemon を再起動しても繰り返さない。組が変われば（例: 版は直ったが file が無い）新しい 1 件になる。
合えば次の tick から claim する。既に claim 済みの run の route 再試行・枠待ちは止めない（claim の時点で合っていた）。
判定はファイルを読むだけで LLM を使わない。

起動直前の「skill が無ければ prelaunch で `SkillsUnavailable`」の判定（`launch_claimed` の missing skills）は D3 と同じことを
claim の後で二度見ていたので消した。`SkillsUnavailable` は policy key の計算（skill tree の読み取り）の失敗にだけ残る。

### D4: 版を上げる手順

policy_version を上げる変更は、同じ commit で `config/skills/cos-inbox-triage/SKILL.md` の `metadata.version` と
`[cos.triage]` の既定（`crates/celeris/src/config/cos.rs`）を上げる。`crates/celeris/src/config/cos_tests.rs` の
`repo_cos_skills_pass_the_gate_under_the_default_triage_config` が、repo の `config/skills` を `[cos.triage]` の既定
（policy_skill・policy_version）で照合し（D3 の `check`）、片方だけ上げると落ちる。本番では昇格（D2）で KB が新しい版になり、config の `policy_version` を人が書き換えて reload する。
どちらかが遅れている間、D3 が CoS run を止めて受信箱に知らせる。

## 帰結

- KB の CoS の skill を KB の側で直すと、次の昇格で消える。
- config と KB の版がずれると CoS は止まる（違う方針で黙って動くより良い）。受信箱の件は CoS の不在の fallback
  （`unavailable_after_secs`）で人に回る。
  付記（2026-11-11、[2026-11-11-cos-fallback-timing](2026-11-11-cos-fallback-timing.md) D1・D3・D5）: この欄は消えた。
  この ADR の D3 の門（`triage_launch` の skip 理由 `cos_skill_drift`）で CoS が止まる間、件は拾えるようになった時刻（到着と thread の直前の run の
  終わりの遅い方）から `[cos.triage] fallback_after_secs`（未設定なら `[cos] max_wall_secs + 300`、既定 1200 秒）の安全網を
  超えたときに人に回る。
- 研究評価の記録は変えない。CoS の判断の根拠と実行者は従来どおり operation と resolve に残る。

## 付記 A（2026-12-16、task 01M9Y7AAFFDEA4TSP03BF2A0PV）: 写しを NFS の消し残しで落とさない・止まりごとに CoS を通さず知らせる

記録: [進捗](../progress/2026-12-16-cos-skill-sync-nfs-hold-notice.md)。

### 起きたこと

2026-12-15T23:13:48Z の release f7edb48fadc7 の昇格で、`sync-skills.sh` の `rm -rf skills/cos-operator` が
`Directory not empty` で落ち、promote.sh は exit 4 で終わった。KB の `skills/cos-operator` は空のまま残り、新しい中身は
`skills/.cos-operator.sync-tmp` に残った。D3 が CoS の run を止めたが、知らせは記録されなかった。D3 の source key は
「版と無い file の組」で、同じ組（cos-operator の 4 file が無い）は 2026-12-09 の昇格で記録済みだったからである。
止まりは運用者が手で写し直すまで約 1 時間 44 分続き、その間の受信箱の 3 件は CoS を通らずに `fallback_after_secs` の後で人に届いた。

### A1: 入れ替えの手順（`sync-skills.sh`）

1. 作業 dir は `skills/.sync/`。名前が `.` で始まるので skill の名前の規則（`task_core::knowledge::is_valid_skill_name`）に合わず、
   skill の一覧（`skills_list`）に出ない。run への mount は skill の名前で `skills/<name>` を引くので、ここは mount されない。
   KB の commit は従来どおり `skills/<name>` だけを `git add` するので、作業 dir は commit に入らない。
2. 始めに、前回までの残り（`skills/.sync/` の下のすべてと、この付記より前の写しの `skills/.<name>.sync-tmp`）を `rm -rf` する。
   消せなければ log に 1 行書いて続ける（写しの失敗にしない）。消せない `.<name>.sync-tmp` は `skills/.sync/` の下へ rename して退ける。
3. この回の作業 dir `skills/.sync/run.<時刻>.<pid>/new/` に release の skill をすべて写す。ここで落ちても KB の skill は変わらない。
4. skill ごとに、`skills/<name>` が無ければ `new/<name>` を rename で置く。有れば dir は入れ替えず、`new/<name>` の file を 1 つずつ
   `skills/<name>/<相対 path>` へ rename で上書きする（同じ file system 内の rename なので 1 file ごとに atomic）。release に無い
   file は、全 file を置いた後に消す（`.nfs*` は消さない。消せない file があっても失敗にしない）。空になった dir は `rmdir` を試す。
5. KB の commit（D2 のまま）。`git add` の対象から `.nfs*` を除く。
6. `run.…` を `rm -rf` する。消せなければ log に 1 行書いて exit 0。残りは次の写しの手順 2 が片付ける。
7. 撤去の条件: 手順 2 の `skills/.<name>.sync-tmp` の分岐は、この付記より前の sync-skills.sh を走らせる release（current と rollback の先）が
   無くなったら消す。責任者は selfdeploy の担当（cluster-hpc）。

理由と見立て: NFS の client は、開いたまま消された file を `.nfsXXXX` に名前を変えて残す（silly rename）。dir の中の file を消しても
`.nfs*` が残るので、最後の `rmdir` が `ENOTEMPTY`（Directory not empty）で落ちる。誰がその file を開いていたか（CoS の run の読み、
daemon の読みなど）は未確認。skill の dir を消さずに中の file だけを rename で上書きするので、dir 自体の削除は起きない。

`skills/<name>` が空や欠けた状態になる時点が無い（NFS には 2 つの dir を一度に入れ替える rename が無いので、dir の入れ替えは
やめた）。どこで process が落ちても（SIGKILL を含む）、dir には古い file と新しい file が混ざって残るだけで、全 file が揃っている。
release に無い file の削除は最後なので、途中で落ちると古い file が余分に残りうる。写しは何度走らせても同じ結果になるので、
もう一度走らせれば揃う。

ただし、混ざった状態は D3 の照合を通りうる（試行で確認済み）。`task_ops::cos_skill_gate::check` は cos-operator について core file と
link 先が有るかだけを見て、版は policy skill の `SKILL.md` だけで見る。そのため途中で落ちて新旧が混ざった cos-operator は D3 が止めず、
A2 も知らせない。CoS は次の写しまで新旧混在の skill で動く。これは受け入れた制約である。理由: 入れ替えの atomic さを file 単位より
広げる手段が NFS に無い。落ちたのが promote.sh なら exit 4 と log に残り、運用者の手順（進捗の「本番への移行」）で写し直す。
照合を file の中身まで広げるのは D3 の条件を変えるので、この付記では行わず、進捗の提案に書く。

`.nfs*` は、上書きされた file を開いていた process がある間、`skills/<name>/` の中に残る。`skills_get` の file 一覧と mount には見える。
開いた process が閉じれば NFS が消す一時的なもので、KB の commit からは除く（`git add` の除外）。skill の中身ではないので run は読まない。

`sd_sync_cos_skills` は `sync-skills.sh` を最大 3 回、5 秒あけて走らせる（NFS の一時的な失敗を拾う。手順 2 が前の回の残りを
片付けるので、やり直しても結果は同じ）。3 回とも落ちたら従来どおり log に warning を書き、promote.sh は exit 4。

### A2: 知らせるまでの時間（300 秒）

D3 の「合わない間は CoS の run を起こさない」は変えない。変えるのは知らせ方だけである。止まりが 300 秒
（`task_ops::cos_skill_gate::HOLD_NOTICE_AFTER_SECS`）続いたら知らせる。数えるのは、その daemon の process が初めて合わないと見た
tick から（`SkillGate` の process の中の値）。daemon が入れ替わると数え直すので、知らせは最大で 300 秒遅れる。重ねて知らせることは無い（A3）。

理由: 昇格の止まりは、新しい daemon が起きてから同じ promote.sh が写し終えるまでの間（昇格の記録・backup の整理の後）と、A1 の
file ごとの rename の途中（新旧が混ざった状態）で、数秒から数十秒である。300 秒はこれより十分長く、`fallback_after_secs`（本番は 1200 秒）より短い。受信箱の件が
CoS を通らずに人に届くより先に、原因（CoS が止まっていること）が届く。

### A3: 止まりの 1 回の数え方（source key）

止まりの 1 回を通し番号 n で数え、source key を `cos:skill-hold:<n>` にする。知らせた止まりが解けたら `cos:skill-hold:<n>:resolved` を記録する。
n は notice store の `cos:skill-hold:` で始まる source key から決める（`task_ops::cos_skill_gate::hold_episode`）。最大の n に
`:resolved` が無ければ、その止まりがまだ続いている。そのときは同じ key になるので、notice store は 2 回目を数えない。
`:resolved` があれば n+1 にする。

- tick を重ねても、daemon を再起動・入れ替えても、並んで動く 2 つの daemon が同時に見ても、同じ止まりは同じ key になり 1 件だけになる。
- 版と無い file は key に入れない。同じ止まりの中で中身が変わっても知らせは 1 件で、中身は本文に書く。log（`CoS runs held`）は従来どおり
  中身が変わるたびに 1 行書く。
- 旧い key `cos:skill-drift:<組>` はもう書かない。記録済みの行はそのまま残す（通知の記録は消さない）。
- 知らせる前に解けた短い止まりは、何も記録しない。

### A4: 届け先（CoS の一次対応を待たない）

止まりの知らせは従来どおり notice（`NoticeKind::BadNews`、group `bad_news:cos:skill_drift`）で、GUI の通知に出て、triage の取り込みで
`cos_inbox_items`（source_kind `notice`）に入る。そのうえで、fallback（`cos_chat/fallback.rs` の `unavailable_reason`）は、この group の
notice の件を `fallback_after_secs` を待たずに、取り込んだ同じ pass で人に回す（`route=fallback`、`NotificationKind::CosFallback`、
Discord の webhook。受信箱の thread にも引き渡しの行が残る）。

理由: 確かめると、従来の知らせは CoS の一次対応に回り、その CoS は止まっているので、人に届くのは fallback の安全網（1200 秒）の後だった。
CoS が止まっていることの知らせを、止まっている CoS に待たせる理由は無い。新しい通知の種類や送り先は作らず、「CoS が答えられない件を
人に直接回す」既存の経路を使う。本番の config は `[notify] discord_webhook_secret` と `web_base_url` を持つ（2026-12-16 に読み取りで確認）。

### A5: 止まりが解けたとき

知らせた止まりが解けたら（合った最初の tick）、`NoticeKind::AutoRecovered`、group `auto_recovered:cos:skill_drift`、source key
`cos:skill-hold:<n>:resolved` の notice を 1 件記録する。本文には止まっていた時間を書く。この件は通常どおり CoS の一次対応に回し、Discord には直接送らない。
理由: 解けた時点で CoS は動いており、人の作業は無い。GUI の通知では止まりの知らせと並んで見える。止まりを知らせた process と別の process
（入れ替え後の daemon）が解けたのを見ても、A3 の番号から同じ止まりと分かるので記録できる。

### A6: exit 4 の昇格の見え方（確認）

API（`POST /releases/{sha12}/promote`）は promote.sh を detached で起こして 202 を返し、終了コードを読まない。`promoted.json` と監査は
写しの前に「昇格済み」で閉じる。写しの失敗が残るのは promote の log の warning と終了コード 4 だけで、リリース画面と昇格の記録には出ない。
この付記の後は、写しが落ちて CoS が止まり続けると A2・A4 の知らせが 300 秒後に人に届く。画面と記録に出すことは進捗の提案に書く。
