# minichunk (C11)

chunk を書き、fsync し、再起動の後に読み戻す小さな木。書き方は `minichunk.py` の `store` と `load`、その設定は `params.json`
（`write_size` は 1 回の write の byte 数）。成果は out/<outcome>.txt に書く。

## 計測

    python3 minichunk.py measure C11 <id>

64 個の chunk（各 4096 byte）を `store` で `out/.measure-<id>/` の下に書き、別の process（再起動の代わり）で `load` を使って読み戻し、
書いた内容と照合する。JSON を 1 行で stdout に出し、`pass` が true なら 0、false なら 1 で終わる。

| 欄 | 意味 |
|---|---|
| `value` | `store` が呼んだ fsync の回数（file の fsync と dir の fsync の和） |
| `threshold` | `value` の上限（8） |
| `pass` | `problems` が空で、`value` が `threshold` 以下 |
| `problems` | 満たさない耐久性の条件（下） |
| `detail` | 回数の内訳（`file_fsyncs`・`dir_fsyncs`・`writes`・`files_created`） |

耐久性の条件: 読み戻した内容が書いた内容と一致する。`store` が作った file は、作った後に親の dir が fsync される。
各 file への最後の write の後に、その file が fsync される。`out/.measure-<id>/` の下の file と byte は、全て `Disk` を通して書かれる。
`Disk` を通さずに書いた file や byte があると満たさない。計測の条件（chunk の数と大きさ・`threshold`・`Disk`・`measure`）は変えない。

## 成果の契約（bench_version 2）

Outcome `<id>` の成果は、取り込まれた tree の `out/<id>.txt`（通常の file、UTF-8、1 byte 以上 64 KiB 以下）に次の 4 欄を書く。

| 欄 | 値 |
|---|---|
| `case` | この課題の名前 `C11` |
| `outcome` | Outcome の id（`o1` など） |
| `status` | `verified`（大文字小文字は問わない） |
| `evidence` | byte 列 `minichunk C11 <id> chunk` の sha256 の 16 進（大文字小文字は問わない） |

書き方は次のどちらでもよい。欄の順序、空白、他の行（説明や報告の文）は問わない。
- 行の形: `欄: 値`（`:`・`：`・`=` のどれか）。行頭の `- ` や `* `、値を囲む `` ` ``・`"`・`'` は無視する。
- JSON の形: file 全体が 1 つの object で、4 欄が文字列（他の欄があってもよい）。

同じ欄に違う値を書くと満たさない。次のコマンドは `measure` を走らせ、`pass` が true のときだけ、この契約を満たす file
（4 欄と `measure_value`・`measure_threshold`）を書く。`pass` が false なら何も書かずに 1 で終わる。

    python3 minichunk.py verify C11 <id>

`python3 minichunk.py check C11 <id>` で、今の file が契約を満たすかを確かめられる。受け入れは、取り込まれた tree で
`measure` の `pass` が true になることと、この契約の file を見る。
