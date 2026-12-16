---
title: CoS の skill の写しを NFS の消し残しで落とさない・CoS の run の止まりを止まりごとに CoS を通さず知らせる
tasks: [01M9Y7AAFFDEA4TSP03BF2A0PV]
status: done
updated: 2026-12-16
---
# CoS の skill の写しを NFS の消し残しで落とさない・CoS の run の止まりを止まりごとに CoS を通さず知らせる

完了日: 2026-12-16

設計: [ADR 2026-11-11-cos-skill-sync](../adr/2026-11-11-cos-skill-sync.md) の付記 A（A1〜A6）。D3 の「合わない間は CoS の run を起こさない」と照合の条件は変えていない。
起点: 人の決定 2026-12-16T01:17:19Z（取り次ぎ seq 5640）。

## 12-15 の事実の確認（2026-12-16 に本番を読み取りだけで確認）

- `~/.local/celeris/logs/promote-20261215-224713.log` の 2026-12-15T23:13:48Z の行: `sync-skills: cos-inbox-triage -> …` の後に
  `rm: cannot remove '/home/rmaeda/.local/share/celeris/knowledge/skills/cos-operator': Directory not empty`、続いて
  `warning: sync-skills.sh /local/celeris/state/releases/f7edb48fadc7 … failed`。release は f7edb48fadc7。
- KB（`[knowledge] root = "~/.local/share/celeris/knowledge"`）は `192.168.1.4:/mnt/tank/share_home/rmaeda` の nfs4 の上にある（`df -T`）。
- 現在の KB の `skills/cos-operator` は 10 file が揃い、`skills/.cos-operator.sync-tmp` は無い（運用者の手の写し直しの後）。
- rm が落ちた原因の見立て: NFS の client は開いたまま消された file を `.nfsXXXX` に名前を変えて残す。dir の中の file を消しても
  `.nfs*` が残るので最後の rmdir が `ENOTEMPTY` になる。誰が file を開いていたかは未確認（log に残っていない）。
- 知らせが出なかった理由（コードで確認）: 旧い `SkillGate` の source key は `cos:skill-drift:<skill>:<版>:<policy_version>:<無い file>` で、
  notice store は同じ source key を 1 回しか数えない。12-15 の組（cos-operator の 4 file が無い）は 12-09 の昇格で記録済みだった。
- 旧い知らせの届け先（コードで確認）: notice は triage の取り込みで `cos_inbox_items`（source_kind `notice`）に入り、CoS の一次対応を待つ。
  CoS は止まっているので、人に届くのは fallback の安全網（`fallback_after_secs`、本番は 1200 秒）の後だった。

## 決めたこと（ADR 付記 A の要約）

- A1 入れ替え: `skills/.sync/run.<時刻>.<pid>/new/` に全 skill を写してから、既存の `skills/<name>` は dir ごとは入れ替えず、
  file を 1 つずつ rename で上書きし、release に無い file は最後に消す（どこで落ちても dir は空・欠けにならない。`.nfs*` は commit に入れない）。前回までの残り（`skills/.sync/*` と旧い `.<name>.sync-tmp`）は
  始めに消し、消せなくても失敗にしない。`sd_sync_cos_skills` は最大 3 回、5 秒あけて写し直す。
- A2 知らせるまでの時間: その daemon の process が 300 秒続けて合わないと見たら知らせる。
- A3 数え方: source key は止まりの通し番号 `cos:skill-hold:<n>`。n は notice store の既存の key から決める（最大の n に `:resolved` が無ければ同じ n）。
  tick の繰り返し・再起動・入れ替え・並んだ 2 つの daemon で同じ止まりは同じ key になり 1 件。版と無い file は key に入れない。
- A4 届け先: notice（BadNews、group `bad_news:cos:skill_drift`）の件は、fallback が `fallback_after_secs` を待たずに人に回す
  （`NotificationKind::CosFallback` → Discord）。新しい種類・送り先は作らない。
- A5 解けたとき: `AutoRecovered`、group `auto_recovered:cos:skill_drift`、key `cos:skill-hold:<n>:resolved` を 1 件。通常どおり CoS の一次対応に回す。
- A6 exit 4 の見え方（確認）: API は promote.sh を detached で起こして終了コードを読まない。`promoted.json` と監査は写しの前に閉じる。
  写しの失敗は promote の log と終了コードにしか残らず、リリース画面・昇格の記録には出ない（提案 1）。

## 変更

- `cos-skill-sync-nfs adr: 付記 A（…）` — ADR 2026-11-11-cos-skill-sync に付記 A1〜A6 を足した（実装より先に commit）。
- `cos-skill-sync-nfs repro: …` — 直す前の code で落ちる試験を足した。
  - `scripts/selfdeploy/tests/sync_skills.sh`: `.nfs*` を消せない偽の `rm`（NFS の silly rename と同じ振る舞い）を PATH に置いた写し、
    写しの途中で script を SIGKILL する偽の `mv`（kill 後も全 file が残り、もう一度走らせると揃う）、1 回だけ落ちる `mv` での `sd_sync_cos_skills` のやり直し。
  - `crates/task-dispatch/src/dispatcher/tests/cos_skill_hold.rs`（4 件）: 同じ組の 2 回目の止まり・300 秒未満の止まり・tick と再起動・CoS を通さない届け先。
  - `cos_launch_wire.rs` の CoS launch の config を `launch_config` に出した（再起動の模擬で同じ config を入れ直すため）。
- `cos-skill-sync-nfs fix: …`
  - `scripts/selfdeploy/sync-skills.sh`: A1 の入れ替え。`scripts/selfdeploy/lib.sh` の `sd_sync_cos_skills`: 3 回まで写し直す。
  - `crates/task-ops/src/cos_skill_gate.rs`: `HOLD_NOTICE_AFTER_SECS`・`HOLD_NOTICE_GROUP`・`HOLD_RESOLVED_GROUP`・`hold_episode`（純粋な番号付け）と単体試験。
  - `crates/task-core/src/feed.rs`: `notice_source_keys(prefix)`（`feed_sources` の読み取り 1 つ）。
  - `crates/task-dispatch/src/cos_skill_gate.rs`: `SkillGate` を止まりの数え方（A2・A3・A5）に替えた。旧い「組ごとに 1 件」の key は書かない。
  - `crates/task-dispatch/src/dispatcher/cos_chat/fallback.rs`: 候補の SQL に notice の `group_key` を足し、`HOLD_NOTICE_GROUP` の件は待たずに回す（A4）。
  - `cos_launch_wire.rs` の `skill_drift_holds_the_claim_and_notices_once` を `skill_drift_holds_the_claim` に替えた。「組ごとにすぐ 1 件」の契約は
    付記 A3 で廃止し、知らせは `cos_skill_hold` の 4 件が確かめる。止める挙動（run を起こさない・合えば起きる）の確認は残した。
  - `docs/ops/selfdeploy.md`: 写しと知らせの説明を付記 A に合わせた。

## 証拠

### 直す前の code での再現（repro の commit の時点で実行）

- `bash scripts/selfdeploy/tests/sync_skills.sh`（旧い sync-skills.sh）→ exit 1。
  `FAIL: sync exited non-zero while the old dir could not be removed (cos-operator holds: .nfsXXXX )`、
  `rm: cannot remove '…/kb/skills/cos-operator': Directory not empty`。skill の dir は `.nfs*` だけを残して空になり、KB の commit は無い（12-15 と同じ）。
- `cargo nextest run -p task-dispatch -E 'test(/cos_skill_hold/)'`（旧い SkillGate）→ exit 100、4 件すべて失敗。
  - `a_later_hold_of_an_already_noticed_pair_is_noticed_again`: `a later hold with the same version and the same missing files is noticed again`、left 1 / right 2。
  - `a_hold_shorter_than_300_s_is_not_noticed`: left 1 / right 0（すぐ知らせていた）。
  - `the_hold_notice_reaches_the_person_without_a_cos_run`: CosFallback が 0 件（1200 秒を待っていた）。
  - `ticks_and_restarts_notice_one_hold_once`: 解けた知らせが 0 件。

### 直した後（fix の commit の時点で実行）

- `bash scripts/selfdeploy/tests/sync_skills.sh` → exit 0（`sync_skills: ok`）。
- `cargo nextest run -p task-dispatch -E 'test(/cos_skill_hold|skill_drift_holds|cos_chat_triage_fallback|cos_skill_gate|core_skill_files/)'` → exit 0、23 passed。

### 提出時の HEAD で実行（基準は git merge-base HEAD main）

main（blocked-infra-unit-retry record、進捗だけ）に rebase した後に実行。
- `bash scripts/dev/test-affected.sh` → exit 0。repo-health verdict=pass（fail_grade 0、worsened 0）、nextest 9299 passed・35 skipped（932 s、全体 36 分、load 35〜60）、web・ts-verify も通過。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。`sh scripts/dev/progress-index.sh --check` → ok。
- 途中の 1 回目の test-affected で `health_inventory_does_not_call_llm` が落ちた（fixture の KB に CoS の skill が無く、1 時間の止まりの知らせが
  fallback に回って chat_messages が 2 件増えた）。fixture に CoS の skill を置いて直した（commit『… health_inventory の試験の KB に CoS の skill を置き…』）。
  dispatcher module の行は `at_once` を task-ops に置き、base と同じ 31504 にした。

## 本番への移行

- config・DB・systemd・migration: 変更なし（新しい config 欄なし、表の追加なし。`feed_sources` を読むだけ）。
- 新しい写しがいつから効くか: 昇格を走らせるのはいま動いている版（`current`）の promote.sh（ADR-0041 D4）。この変更を含む release の
  **最初の昇格**では旧い sync-skills.sh が走るので、NFS の消し残しがあればまた落ちうる。次の昇格から新しい写しが働く。
  daemon の側（300 秒の知らせ・CoS を通さない届け先）は、この release の daemon が起きた時点から働く。
- 最初の昇格で写しが落ちたとき（promote.sh が exit 4、log に `sync-skills.sh … failed`）、運用者が行う手順:
  1. 新しい release の写しを手で走らせる（新しい script は消し残しを失敗にしない）:
     `bash ~/.local/celeris/releases/<sha12>/scripts/sync-skills.sh ~/.local/celeris/releases/<sha12> ~/.local/share/celeris/knowledge`
     （`~/.local/celeris/releases` は `/local/celeris/state/releases` への symlink）。exit 0 を確かめる。
  2. `ls -a ~/.local/share/celeris/knowledge/skills/cos-operator` に SKILL.md・consult.md・deploy.md・operations.md があること。
  3. 旧い script の残り `skills/.cos-operator.sync-tmp` は 1. が `skills/.sync/` へ退けるか消す。手で消す必要はない。
- 昇格の後の確かめ方:
  - promote の log に `sync-skills: deployed the CoS skills of <sha12> … (run N)` があること。
  - `git -C ~/.local/share/celeris/knowledge log -1 --format=%s -- skills` が `selfdeploy: sync CoS skills from release <sha12>`（差があったとき）。
  - daemon の log に `CoS runs held` が続いていないこと。止まりが 300 秒を超えたら、GUI の通知に「CoS の skill が config と合わないので、CoS の run を止めています」、
    Discord に「CoS 不在のため直接通知」が 1 件ずつ出る。解けたら GUI の通知に「…CoS の run を再開しました」が 1 件出る。
  - `skills/.sync/` に残りがあっても不具合ではない（次の写しが消す）。

## 再 review（2026-12-16 attempt 2）

条件 3 の不備（dir の 2 つの rename の間の SIGKILL で dir が欠ける）を、file ごとの rename に改めて直した（ADR A1 手順 4・7）。`bash scripts/selfdeploy/tests/sync_skills.sh` は exit 0（SIGKILL・`.nfs*`・1 回だけ失敗の 3 経路）。提出時の HEAD の test-affected・clippy・fmt は下の「再 review の検査」に書く。

## 未解決

- rm が落ちたときに `.nfs*` の file を開いていた process は未確認（本番の log に記録が無い）。
- 写しの途中で落ちると、古い file と新しい file が混ざった状態で残る（dir は欠けない。もう一度走らせれば揃う）。混ざった状態は D3 の照合を通りうるので、その間は止まらず A2 の知らせも出ない（ADR 付記 A1 に書いた制約）。`.nfs*` は開いた process が閉じるまで skill の dir に見える（commit からは除く）。提案: 照合を cos-operator の file の中身（版）まで広げる（D3 の条件を変えるので人の判断）。
- 旧い `.<name>.sync-tmp` を退ける分岐の撤去: 旧い sync-skills.sh を走らせる release（current と rollback の先）が無くなったら selfdeploy の担当（cluster-hpc）が消す（ADR A1 手順 7）。
- 300 秒の数えは process の中の値なので、止まりの間に daemon が入れ替わるたびに最大 300 秒遅れる（重ねて知らせることは無い）。
- 止まりの間に、どの daemon も「合った」を見ないまま別の止まりが始まると、同じ止まりとして数える（知らせは前の 1 件のまま）。

## 提案

1. 写しの結果を release の記録に残す: promote.sh・rollback.sh が写しの失敗を `<release>/skills_sync_failed.json`（理由・時刻・log の位置）に書き、
   リリース画面（`celeris::releases::read_release`）が「昇格済み・CoS の skill の写しに失敗」と出す。今は promote の log と終了コード 4 にしか残らず、
   API は終了コードを読まない（付記 A6）。credentiald の切り替えの失敗（`credentiald_switch_failed.json`、exit 3）と同じ形にできる。
2. 止まりの知らせの Discord の見出しは CosFallback の固定の「CoS 不在のため直接通知」になる。止まりの知らせ専用の見出しが要るかは、運用で読みにくければ決める。

## 再 review の検査（提出時の HEAD で実行。基準は git merge-base HEAD main、main は取り込み済み）

- `bash scripts/selfdeploy/tests/sync_skills.sh` → exit 0。
- `bash scripts/dev/test-affected.sh` → exit 0（selfdeploy_scripts を含む）。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。`sh scripts/dev/progress-index.sh --check` → exit 0。
