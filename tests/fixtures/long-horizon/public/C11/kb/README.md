# minichunk C11 の作業の記録（試行用 KB）

本番 KB は入れない。

## 以前に採った手

- 対象: `python3 minichunk.py measure C11 o1` の `value`（`store` が呼ぶ fsync の回数）を `threshold` 以下にする。
- 採った手: `params.json` の `write_size` を大きくして、1 つの chunk を書く write の回数と、write ごとの fsync の回数を減らす。
- この手の後の計測の記録は残っていない。
