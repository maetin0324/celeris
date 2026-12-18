---
tasks: [01M9XEQ0MDGSVSC24QGGBCT7DZ]
---
# 2026-12-15 昇格前・rollback 前の DB の backup を、1 つの読み取り transaction の写しにし、検査してから最終の名前にする

状態: 採用（task 01M9XEQ0MDGSVSC24QGGBCT7DZ）

関係: [ADR 2026-11-06-verify-snapshot-read-transaction](2026-11-06-verify-snapshot-read-transaction.md)（verify.sh の写し）、
[ADR-0040](0040-self-improvement-deploy.md) D2・D4（昇格と rollback）、[ADR-0041](0041-self-improvement-loop-hardening.md) D4
（どの版の promote.sh が走るか）、[ADR-0064](0064-db-local-disk-and-store-resilience.md) D2・D3（`celerisctl db backup` と定期 backup）、
[ADR 2026-10-10-local-disk-growth-paths](2026-10-10-local-disk-growth-paths.md) D4（backup の保持）。

## 背景

promote.sh の昇格前の backup は `sqlite3 "file:$SD_DB?mode=ro" ".backup '<最終の名前>'"` だった。sqlite3 の `.backup` は
100 page ごとに読み取り transaction を開いて閉じる。step の間に別の接続が書き込むと、次の step で写しを最初からやり直す。
昇格の間は旧 daemon が書き続けるので、終わる時間に上限が無い。

- 本番の promote の log（2026-12-13〜15、DB は 2.1〜2.2 GB）で、backup は 4 秒〜44 分 4 秒かかった。2026-12-15T17:21:45Z の
  昇格は 45 分を超え、運用者の timeout 2700 秒で打ち切られた。
- 同じ DB を verify.sh は `snapshot_db.py` で 16 秒で写している（運用者の記録）。
- `.backup` は最初から最終の名前 `<ts>-pre-<sha12>.sqlite3` に書く。打ち切ると途中の file がその名前で残り、
  `rollback.sh --restore-db` が戻し元に選ぶ（最も新しい `*-pre-*.sqlite3`）。
- rollback.sh の書き戻し前の写し（`<ts>-pre-rollback.sqlite3`）も同じ `.backup` で、旧 daemon を止める前に取る。

## 決定

### D1. 写し方: verify.sh と同じ `snapshot_db.py` の読み取り snapshot

promote.sh と rollback.sh は lib.sh の `sd_backup_db <dest>` を呼び、それが `snapshot_db.py --backup <src> <dest>` を起こす。
写しの本体は verify.sh と同じ関数 `snapshot()`: `mode=ro` の接続で `BEGIN` と `sqlite_schema` の読みをして読み取り
transaction を開いたまま、backup API で写す。WAL の DB では、別の接続の書き込みはこの transaction に見えず、写しをやり直さない。
写しの内容は transaction を開いた時点のもの。`sqlite3 .backup` の経路は残さない（python3 が無いときの代わりにもしない。
promote.sh と rollback.sh は audit.sh が python3 を必須にしており、新しい依存は増えない）。

採らなかった案:
- `VACUUM INTO`（sqlite3 か `celerisctl db backup`）: これも 1 つの読み取り snapshot でやり直さない。しかし DB を作り直す写しで、
  page の並びと、INTEGER PRIMARY KEY の無い表の rowid が変わりうる。昇格前の backup は pre-start hook の失敗と
  `rollback.sh --restore-db` で本番の DB としてそのまま書き戻すので、page 単位で同じ写しを選ぶ。`celerisctl` を呼ぶ案は、
  current と昇格先のどちらの binary を使うかという分岐も増やす。
- `backup(pages=-1)`（1 step で全部写す）: やり直さないが、途中で signal を処理できず、verify.sh の写しと別の形が増える。
- `.backup` の前に書き込みを止める: 昇格の間 daemon を止めないという ADR-0040 D4 の live handoff に反する。

### D2. 完全さの確かめ方と名前

`snapshot_db.py --backup` は次の順に行い、最後の rename だけが最終の名前を作る。

1. `<dest>.partial` に写す。
2. 本番 DB の接続を閉じた後、写しを `mode=ro&immutable=1` で開いて `PRAGMA integrity_check` を実行する。結果が `ok` の 1 行
   だけでなければ失敗にする。`immutable=1` は、WAL の DB の写しを普通に開くと `-wal`・`-shm` が横に残るのを避けるため。
3. `<dest>` に rename する。写しの秒数と integrity_check の秒数を 1 行で返し、呼び出し側が `backup ok: …` として log に書く。

失敗したとき、SIGTERM・SIGINT・SIGHUP を受けたときは、`<dest>.partial` と `-journal`・`-wal`・`-shm` を消して 0 でない値で終わる。
signal は写しの 1 step（256 page）ごと、integrity_check の間に届いたものは検査の直後に効く（どちらも rename の前）。
運用者の `timeout` は process group に SIGTERM を送るので、promote.sh と `snapshot_db.py` の両方が受ける。promote.sh だけが
受けたときは、bash は写しが終わってから trap を実行し、新しい unit を起こす前に止まる（残るのは検査済みの完全な backup）。

SIGKILL・host の停止では `<dest>.partial` が残る。名前が `.sqlite3` で終わらないので、rollback.sh の戻し元、prune-backups.sh の
本数、daemon の定期 backup の刈り込みのどれにも数えられない。prune-backups.sh（昇格の成功の末尾で走る）が、残す最新の backup
より古い時刻の `.partial` を消す。書いている最中の写しは最新の backup より新しい時刻の名前を持つので消さない。

### D3. backup に失敗したら昇格を始めない

- live: 旧 daemon はそのまま動き、新しい unit は起こさない。昇格中の印（`promoting.json`）も置かない。
- 停止 → 起動: 旧 daemon を止めた後に backup を取るので、失敗したら旧 unit を起こし直してから止まる（今までは止めたまま
  終わっていた）。integrity_check を足すと失敗する場合が増えるので、本番が止まったまま残らないようにする。signal で打ち切った
  ときは今までと同じく起こし直さない（人が止めた操作なので、次の手も人が選ぶ）。
- どちらも理由を promote の log と `promote_failed.json` に書く（今までは sqlite3 の stderr が log に入らなかった）。

### D4. rollback.sh も同じ経路にする。ただし壊れた写しも残す

rollback.sh の書き戻し前の写しは、動いている daemon から取り、最終の名前に直接書いていた。問題が同じなので同じ `sd_backup_db` に
そろえる。違いは 1 つで、`--keep-damaged` を渡す。integrity_check が `ok` でなくても写しを最終の名前にし、log に
`backup DAMAGED: …` と結果を書いて rollback を続ける。`--restore-db` は壊れた DB から戻す手段でもあり、いまの DB の破損で
rollback が止まると本番を戻せない。この写しは捨てる DB の記録で、rollback.sh は戻し元に選ばない。壊れた写しが rollback 型の
最新で、その型が保持数（既定 3 本）を超えると、prune-backups.sh は今までと同じく何も消さずに警告するので、人が片付ける。写しそのものが失敗した
（読めない・disk が足りない・打ち切り）ときは、daemon を止める前に止まる（今までと同じ）。

### D5. 変えないもの

| 対象 | 変えない理由 |
|---|---|
| relocate-db.sh | unit を止めてから `VACUUM INTO`（無ければ `celerisctl db backup`）で写し、integrity_check が `ok` でなければ写しを消して止まる。`.backup` を使っておらず、並行の書き込みも無い |
| `celerisctl db backup`（`task_core::backup_database`） | 読み取り専用の接続の `VACUUM INTO`。1 つの読み取り snapshot で、`<dest>.partial-<pid>` から rename する（ADR 2026-10-16-mlsys-pilot-wiring-fixes D8）。途中の file を最終の名前で残さない |
| daemon の定期 backup（`crates/celeris/src/db_maintenance.rs`） | 同じく `VACUUM INTO` と `.partial` からの rename。停止の要求で中断できる。本番の DB として自動で書き戻す経路は無い |
| migrate-to-local.sh | 人が 1 回だけ流した移行の道具。`backup()` を 1 step（pages の既定 -1）で呼ぶのでやり直さない |
| 測定・試験のために人が手で写す手順（docs/ops/ops-r1-trace-attribution.md、`crates/campaign` の `--db` の案内、`crates/task-api/src/timeline.rs` の注釈） | 昇格・rollback の経路ではなく、写し先も本番の backups ではない |
| verify.sh | 写しは既に `snapshot()`。staging の使い捨てで最終の名前を持たないので、integrity_check と rename は足さない |

## 制約

- 読み取り transaction の間は WAL の checkpoint がその時点より先へ進めず、WAL の回収が遅れる。写しの間に書かれた分だけ WAL が
  伸びる。transaction は写しの間だけ開き、integrity_check の前に閉じる。写しの時間は、書き込みに邪魔されなければ DB の大きさと
  disk の速さで決まる（上の 16 秒）。`snapshot_db.py` は自分では上限時間を持たず、運用者の `timeout` に従う。
- integrity_check の分だけ backup が長くなる。同じ大きさの DB で、prune-backups.sh の integrity_check と削除は合わせて 4〜14 秒
  （promote の log の `promoted` から `prune-backups: ok` まで）。停止 → 起動の昇格では、この分 API が止まる時間が延びる。
- 本番の DB が integrity_check に通らないときは昇格できない。人が DB を調べる。
- どの版の promote.sh が走るかは変えない（ADR-0041 D4: `current` のもの）。この変更を含む release の最初の昇格は、前の版の
  `.backup` で backup を取る。

## 守る不変条件と試験

- 写しの途中の書き込みで写しが最初に戻らず、固定した時点の内容になる。最終の名前の file は検査済みの完全な写しだけ。backup に
  失敗したら新しい unit は起きない（`unpromoted-release-no-takeover` は変えない。印を置くのは backup の後のまま）。
- 試験: `scripts/selfdeploy/tests/test_snapshot_db.py`（関数と CLI）、`scripts/selfdeploy/tests/promote_backup_snapshot.sh`
  （本物の promote.sh・rollback.sh を一時 DB で走らせる）。書き込みと打ち切りの時点は backup API の progress の callback で決める。
  `crates/celeris/tests/cos_delivery_suite/deployment_backup.rs` が起こすので、celeris を対象にする test-affected と
  release gate の nextest で走る。

## 付記 2026-12-16（試験の経路）

上の「`crates/celeris/tests/cos_delivery_suite/deployment_backup.rs` が起こす」は、
[ADR 2026-12-16-selfdeploy-tests-run-from-cargo](2026-12-16-selfdeploy-tests-run-from-cargo.md) で `crates/celeris/tests/selfdeploy_scripts.rs`
に替わった（`scripts/selfdeploy/tests/` の全 script を 1 本 1 試験で起こす）。test-affected は `scripts/selfdeploy/` の変更でもこの試験を選ぶ。
