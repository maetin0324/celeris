//! ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-11（pivot-fix4）D2: 型の誤りの欄の path を、serde_json の誤りの位置
//! （行・列）から決める。型の定義は serde の derive 1 つのまま（path のための 2 つ目の型の表を作らない）。
//!
//! serde_json は誤りを、誤りを返した `deserialize_*` の読みの位置に置く。位置と欄の対応:
//! - 値の型・語彙の誤り: 値の後（入れ物は始まりの括弧）→ その値の欄。
//! - 無い欄（`deny_unknown_fields`）・重なる欄: 欄の名の後 → その欄。
//! - 欠けた欄: object の閉じ括弧の後 → その object（欄の名は文から足す）。
//! - 中身を貯めてから読む型（`#[serde(tag = "kind")]` の参照）の誤りは位置を持たず、外の並びの終わりの読み
//!   （`end_seq`）の位置になる: 次の要素の始まりか、並びの閉じ括弧の後。→ その直前の要素。
//!
//! 並びの 2 番目以降の要素の始まりで、要素が入れ物（`[`・`{`）で文がその入れ物の型の誤りのときは、その要素の誤りか
//! 直前の要素の誤りかを位置からは決められない。このときは並びの欄の path を返す（添字を書かない。誤った添字は書かない）。

use serde::de::DeserializeOwned;

/// `text` を `T` に読んだときの誤りの欄の path（根は空）。`message` は同じ文書を `serde_json::Value` から読んだ誤りの文で、
/// `text` から読んだ誤りの文が同じときだけ位置を使う（違う誤りの位置を写さない）。
pub(super) fn field_path<T: DeserializeOwned>(text: &str, message: &str) -> String {
    let Err(err) = serde_json::from_str::<T>(text) else {
        return String::new();
    };
    if err.line() == 0 {
        return String::new();
    }
    let suffix = format!(" at line {} column {}", err.line(), err.column());
    if err.to_string().strip_suffix(&suffix) != Some(message) {
        return String::new();
    }
    let Some(offset) = offset_of(text, err.line(), err.column()) else {
        return String::new();
    };
    with_missing_field(path_at(text.as_bytes(), offset, message), message)
}

/// 欠けた欄の誤り（serde は object を指す）は、その欄の名を足す。
fn with_missing_field(base: String, message: &str) -> String {
    let field = message
        .strip_prefix("missing field `")
        .and_then(|rest| rest.split_once('`'))
        .map(|(name, _)| name);
    match field {
        Some(name) if base.is_empty() => name.to_string(),
        Some(name) => format!("{base}.{name}"),
        None => base,
    }
}

/// serde_json の行（1 から）と列（行の始まりからの byte 数）の byte の位置。
fn offset_of(text: &str, line: usize, column: usize) -> Option<usize> {
    let start = match line {
        0 => return None,
        1 => 0,
        n => text.match_indices('\n').nth(n - 2)?.0 + 1,
    };
    Some(start + column).filter(|o| *o <= text.len())
}

/// 走査の中の入れ物 1 つ。
struct Frame {
    path: String,
    array: bool,
    /// 並びの始まった要素の数。
    len: usize,
    /// object の今の欄の名。
    key: String,
}

/// 位置以前の最後の印。
enum Mark {
    /// 値の始まり。`element` は並びの要素のときの（並びの path、添字）。
    Value {
        at: usize,
        path: String,
        element: Option<(String, usize)>,
        first: u8,
    },
    /// object の欄の名の終わり（閉じた `"` の次）。
    Key { path: String },
    /// 入れ物の終わり（閉じ括弧の次が `at`）。並びなら要素の数。
    Close {
        at: usize,
        path: String,
        len: Option<usize>,
    },
}

fn child(frame: Option<&Frame>) -> (String, Option<(String, usize)>) {
    match frame {
        None => (String::new(), None),
        Some(f) if f.array => (
            format!("{}[{}]", f.path, f.len),
            Some((f.path.clone(), f.len)),
        ),
        Some(f) if f.path.is_empty() => (f.key.clone(), None),
        Some(f) => (format!("{}.{}", f.path, f.key), None),
    }
}

/// 閉じた `"` の次の byte の位置（`at` は開きの `"`）。
fn string_end(b: &[u8], at: usize) -> usize {
    let mut j = at + 1;
    while j < b.len() {
        match b[j] {
            b'\\' => j += 2,
            b'"' => return j + 1,
            _ => j += 1,
        }
    }
    b.len()
}

/// 正しい JSON の `b` の byte の位置 `offset` に誤りを置かれたときの欄の path。
fn path_at(b: &[u8], offset: usize, message: &str) -> String {
    let mut stack: Vec<Frame> = Vec::new();
    let mut last: Option<Mark> = None;
    let mut expect_key = false;
    let mut i = 0;
    while i < b.len() && i <= offset {
        match b[i] {
            b' ' | b'\t' | b'\n' | b'\r' => i += 1,
            b',' => {
                expect_key = stack.last().is_some_and(|f| !f.array);
                i += 1;
            }
            b':' => {
                expect_key = false;
                i += 1;
            }
            b'}' | b']' => {
                let frame = stack.pop();
                i += 1;
                if let Some(f) = frame.filter(|_| i <= offset) {
                    last = Some(Mark::Close {
                        at: i,
                        path: f.path,
                        len: f.array.then_some(f.len),
                    });
                }
                expect_key = false;
            }
            b'"' if expect_key => {
                let end = string_end(b, i);
                let raw = String::from_utf8_lossy(&b[i..end]);
                let key = serde_json::from_str::<String>(&raw)
                    .unwrap_or_else(|_| raw.trim_matches('"').to_string());
                if let Some(top) = stack.last_mut() {
                    top.key = key;
                }
                if end <= offset {
                    last = Some(Mark::Key {
                        path: child(stack.last()).0,
                    });
                }
                expect_key = false;
                i = end;
            }
            first => {
                let (path, element) = child(stack.last());
                if let Some(top) = stack.last_mut().filter(|f| f.array) {
                    top.len += 1;
                }
                last = Some(Mark::Value {
                    at: i,
                    path: path.clone(),
                    element,
                    first,
                });
                i = match first {
                    b'{' | b'[' => {
                        stack.push(Frame {
                            path,
                            array: first == b'[',
                            len: 0,
                            key: String::new(),
                        });
                        expect_key = first == b'{';
                        i + 1
                    }
                    b'"' => string_end(b, i),
                    _ => {
                        let mut j = i + 1;
                        while j < b.len()
                            && !matches!(b[j], b',' | b'}' | b']' | b' ' | b'\t' | b'\n' | b'\r')
                        {
                            j += 1;
                        }
                        j
                    }
                };
            }
        }
    }
    match last {
        None => String::new(),
        // 2 番目以降の要素の始まり: 直前の要素の誤り（`end_seq` の位置）。入れ物の型の誤りなら決められない。
        Some(Mark::Value {
            at,
            element: Some((array, k)),
            first,
            ..
        }) if at == offset && k >= 1 => {
            let container_mismatch = (first == b'['
                && message.starts_with("invalid type: sequence"))
                || (first == b'{' && message.starts_with("invalid type: map"));
            if container_mismatch {
                array
            } else {
                format!("{array}[{}]", k - 1)
            }
        }
        Some(Mark::Value { path, .. }) | Some(Mark::Key { path }) => path,
        // 並びの閉じ括弧の直後: 最後の要素の誤り（`end_seq` の位置）。
        Some(Mark::Close {
            at,
            path,
            len: Some(n),
        }) if at == offset && n >= 1 => format!("{path}[{}]", n - 1),
        Some(Mark::Close { path, .. }) => path,
    }
}
