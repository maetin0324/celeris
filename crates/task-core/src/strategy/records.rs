//! ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-11（pivot-fix4）D3: 戦略の文書の記録を数えるかの判定
//! （1 件ずつの [`counts_record`] と、idempotency の key を占める sha256 の [`record_sha256s`]）と、key を占める承認の
//! 要求の決定（[`approval_request`]）。
//!
//! 同じ版の記録を数える読み手はどれも [`counts_record`] を使い、読み手ごとに filter を書かない: 記録の照合の文脈の
//! `key_sha256s` を作る読み手（task-ops の承認の要求の検査 `project_snapshot/strategy_approval.rs`・
//! `celerisctl strategy check`、task-api の CoS の strategy の門 `cos/strategy_gate.rs`）は [`record_sha256s`] を通して、
//! Critic の対象（`crate::strategy_critic::critic_subjects`）は直接使う。byte 列の読み手は呼び出し側が渡す。events は
//! 書き換えない（記録を数えるかを読むときに決めるだけ）。

use sha2::{Digest, Sha256};

use super::{ApprovalSubject, approval_decision_key, approval_subject, bare_sha, parse_document};
use crate::ArtifactRef;
use crate::decision::DecisionRecord;

/// 戦略の文書の記録 1 件を数えるか。`bytes` は記録の file の今の byte 列（読めなければ `None`）。
///
/// - byte 列がその記録の sha256 で `celeris.strategy/1` の型に合う（`parse_document` が文書を返す）記録は数える。
/// - byte 列がその記録の sha256 で型に合わない記録は数えない（型に合わない文書は記録ではない。raw の 4・5 回目の
///   `strategy_idempotency_conflict` は、先に出した型に合わない v2 が key を占めたため）。
/// - file が読めない記録は数える（読めないことを型に合わないとみなさない。fail closed）。
/// - file が別の sha256 の byte 列に書き換わった記録（同じ path の書き直し）は数えない。書き換わった版は誰も読めず
///   （参照は sha256 の一致を求める）、型に合ったかも決められない。人に出した版は、承認の要求の決定
///   （[`approval_request`]）が key を占め続ける。
pub fn counts_record(record: &ArtifactRef, bytes: Option<&[u8]>) -> bool {
    match bytes {
        None => true,
        Some(bytes) => {
            format!("{:x}", Sha256::digest(bytes)) == bare_sha(&record.sha256)
                && parse_document(bytes, &mut Vec::new()).is_some()
        }
    }
}

/// 同じ task の同じ name の成果物の記録（`ArtifactProduced` の順）のうち、idempotency の key を占めるもの
/// （[`counts_record`] が数える記録）の sha256。`read` は記録の file の今の byte 列（読めなければ `None`）。
pub fn record_sha256s<'a>(
    records: impl IntoIterator<Item = &'a ArtifactRef>,
    mut read: impl FnMut(&ArtifactRef) -> Option<Vec<u8>>,
) -> Vec<String> {
    records
        .into_iter()
        .filter(|a| counts_record(a, read(a).as_deref()))
        .map(|a| a.sha256.clone())
        .collect()
}

/// 決定 `a` が戦略の文書の承認の要求（key が問いの版の `strategy-approve-v<n>` で、問いが文書の name と sha256 を
/// 1 回ずつ書く）なら、問いの文書。状態・回答は問わない（開いた要求・答えた要求のどちらも、その版の key を占める）。
/// 人の承認かどうかは [`super::human_approval`] が決める。
pub fn approval_request(a: &DecisionRecord) -> Option<ApprovalSubject> {
    approval_subject(&a.question).filter(|s| a.key == approval_decision_key(s.version))
}
