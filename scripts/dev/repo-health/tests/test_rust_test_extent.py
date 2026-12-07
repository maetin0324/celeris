"""Rust の `#[cfg(test)]` の範囲（試験と数える行）の判定の正例・負例。

守る不変条件:
- `,` で終わる 1 行の item（struct の field・struct literal の欄）に付いた `#[cfg(test)]` は、属性とその行だけを
  試験と数え、後ろの別の block（`impl` や次の関数）を隠さない。`;` で終わる式の文も同じ。
- `#[cfg(any(test, …))]`（test が先頭）と `#[cfg(all(test, …))]` の中は試験と数える。`#[cfg(not(test))]` と
  test を含まない `#[cfg(any(…))]` は試験と見ない。
- source-size-report.py の `analyze_rust_file`（行数）と health/source_size.py の `rust_test_mask`（行ごとの
  mask）が同じ判定を返す（mask の行数が食い違うと `rust_test_mask` は Unsupported を投げる）。

既存の試験（scripts/tests/test_source_size_report.py の InlineTestExtentTests）は `mod` の block・`fn` の
block・`mod x;`・文字列の中の `}` だけを見ており、`,` で終わる item と cfg(any(test, …)) の例を持たない。
`rust_test_mask` を直接確かめる試験も無かった。この file は検査器（policy の file）と同じ
scripts/dev/repo-health/ の下に置く。

実行: python3 -I -m unittest discover -s scripts/dev/repo-health/tests -p 'test_*.py'
"""
from __future__ import annotations

import sys
import textwrap
import unittest
from pathlib import Path

TOOL = Path(__file__).resolve().parents[1]  # scripts/dev/repo-health
sys.path.insert(0, str(TOOL))

from health import source_size  # noqa: E402


def lines_of(src: str) -> list[str]:
    return textwrap.dedent(src).strip("\n").splitlines()


class RustTestExtentTests(unittest.TestCase):
    def assert_test_lines(self, src: str, expected: list[int]) -> None:
        """expected は試験と数える行の番号（0 始まり）。2 つの実装の両方で確かめる。"""
        lines = lines_of(src)
        want = [k in expected for k in range(len(lines))]
        info = source_size.module().analyze_rust_file(lines)
        self.assertEqual(info.inline_test_lines, len(expected), "analyze_rust_file の試験の行数")
        self.assertEqual(info.prod_lines, len(lines) - len(expected), "analyze_rust_file の本体の行数")
        got = source_size.rust_test_mask(lines)
        self.assertEqual([k for k, v in enumerate(got) if v], [k for k, v in enumerate(want) if v],
                         "rust_test_mask の行")

    def test_struct_field_hides_only_its_own_line(self):
        self.assert_test_lines("""
            pub struct Dispatcher {
                store: Store,
                #[cfg(test)]
                test_hooks: TestHooks,
            }

            impl Dispatcher {
                pub fn run(&self) {}
            }
        """, [2, 3])

    def test_struct_literal_field_hides_only_its_own_line(self):
        self.assert_test_lines("""
            fn build() -> Dispatcher {
                Dispatcher {
                    store: Store::new(),
                    #[cfg(test)]
                    test_hooks: Default::default(),
                }
            }

            fn other() {
                work();
            }
        """, [3, 4])

    def test_expression_statement_hides_only_its_own_line(self):
        self.assert_test_lines("""
            fn f() {
                let x = 1;
                #[cfg(test)]
                record(x);
                done();
            }
        """, [2, 3])

    def test_block_valued_struct_literal_field_hides_to_its_closing_brace(self):
        # 値が複数行の block の欄は、同じ字下げの `},` まで（`,` で終わる行の規則で途中の行を切らない）。
        self.assert_test_lines("""
            fn build() -> Dispatcher {
                Dispatcher {
                    #[cfg(test)]
                    test_hooks: TestHooks {
                        a: 1,
                    },
                    store: Store::new(),
                }
            }
        """, [2, 3, 4, 5])

    def test_cfg_any_test_feature_counts_as_test(self):
        self.assert_test_lines("""
            pub struct Clock;

            #[cfg(any(test, feature = "test-clock"))]
            impl Clock {
                pub fn set(&self) {}
            }

            pub fn now() {}
        """, [2, 3, 4, 5])

    def test_cfg_all_test_counts_as_test(self):
        self.assert_test_lines("""
            #[cfg(all(test, unix))]
            fn helper() {
                1;
            }

            pub fn prod() {}
        """, [0, 1, 2, 3])

    def test_cfg_not_test_is_not_test(self):
        self.assert_test_lines("""
            #[cfg(not(test))]
            fn real_clock() {
                1;
            }
        """, [])

    def test_cfg_any_without_test_is_not_test(self):
        self.assert_test_lines("""
            #[cfg(any(feature = "metrics", feature = "trace"))]
            fn metrics() {
                1;
            }
        """, [])


if __name__ == "__main__":
    unittest.main()
