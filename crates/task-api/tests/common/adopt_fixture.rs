//! 採否の門（ADR 2026-12-16-objective-decision-loop D4・付記 A1・A9）より後の検査を見る fixture のための試験用の層。
//!
//! `instructed_by` の無い CoS の root の起票（`parent` の無い `task.create`）・`task.accept`・`adopt` 由来の root の
//! `task.retry` は、`basis` が対象の案件の `adopt` の判断を指すことを要る。門そのものを見ない試験（strategy・添付・監査・
//! 冪等など）がその前提を満たすよう、この層は `/api/v1/cos/operations` の本文に、対象の案件の試験用の `adopt` の判断を
//! 1 行書いて `basis.refs` に `{"kind": "decision"}` で引く。1 つの `adopt` に root は 1 つなので操作ごとに書き、同じ
//! `idempotency_key` の再送には同じ判断を引く（要求の hash を変えない）。本番の code には何も足さない。門の契約は
//! `decision_loop_authz_adopt` が、この層を通らない `task_api::router` で確かめる。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Body;
use axum::extract::State;
use axum::http::{Request, header};
use axum::middleware::{self, Next};
use axum::response::Response;
use serde_json::{Value, json};
use task_core::objective_decisions::{self as od, ObjectiveDecisionKind, ObjectiveEntry};

const OPS: &str = "/api/v1/cos/operations";

#[derive(Clone)]
struct Fixture {
    db: PathBuf,
    /// `idempotency_key` → 引いた判断の id。
    cited: Arc<Mutex<HashMap<String, String>>>,
}

pub fn layer(router: Router, db: &Path) -> Router {
    let fixture = Fixture {
        db: db.to_path_buf(),
        cited: Arc::default(),
    };
    router.layer(middleware::from_fn_with_state(fixture, cite_test_adopt))
}

/// 門の対象の案件（root の起票は本文の `project_id`、accept は task の案件、retry は `adopt` 由来の root の案件）。
fn target(conn: &rusqlite::Connection, op: &Value) -> Option<String> {
    if op.get("instructed_by").is_some_and(|v| !v.is_null()) {
        return None;
    }
    let request = op.get("request")?;
    let method = request.get("method")?.as_str()?.to_ascii_uppercase();
    let path = request.get("path")?.as_str()?;
    let body = request.get("body").cloned().unwrap_or(Value::Null);
    if method != "POST" {
        return None;
    }
    if path == "/api/v1/tasks" {
        if body.get("parent").is_some_and(|v| !v.is_null()) {
            return None;
        }
        return body.get("project_id")?.as_str().map(str::to_owned);
    }
    let rest = path.strip_prefix("/api/v1/tasks/")?;
    let (id, action) = rest.split_once('/')?;
    let project: String = conn
        .query_row("SELECT project_id FROM tasks WHERE id = ?1", [id], |r| {
            r.get::<_, Option<String>>(0)
        })
        .ok()??;
    match action {
        "accept" => Some(project),
        "retry" => {
            let id = id.parse().ok()?;
            od::adopted_lineage(conn, &project)
                .ok()?
                .contains(id)
                .then_some(project)
        }
        _ => None,
    }
}

fn adopt(conn: &rusqlite::Connection, project: &str) -> Option<String> {
    let entry = ObjectiveEntry {
        project_id: project.to_owned(),
        objective_key: "goal:test-fixture".into(),
        kind: ObjectiveDecisionKind::Adopt,
        reason: "test fixture: the adopt gate is not the subject of this test".into(),
        reevaluate_when: None,
        refs: vec![],
        fingerprints: vec![],
        decided_by: "human:test".into(),
        thread_id: None,
        run_id: None,
    };
    od::append_tx(conn, &entry, time::OffsetDateTime::now_utc())
        .ok()
        .map(|d| d.id)
}

fn cite(fixture: &Fixture, op: &mut Value) -> Option<()> {
    let conn = rusqlite::Connection::open(&fixture.db).ok()?;
    let project = target(&conn, op)?;
    let key = format!(
        "{}|{project}",
        op.get("idempotency_key")
            .and_then(Value::as_str)
            .unwrap_or("")
    );
    let mut cited = fixture.cited.lock().ok()?;
    let decision = match cited.get(&key) {
        Some(id) => id.clone(),
        None => {
            let id = adopt(&conn, &project)?;
            cited.insert(key, id.clone());
            id
        }
    };
    let reference = json!({"kind": "decision", "id": decision});
    match op
        .get_mut("basis")
        .and_then(|b| b.get_mut("refs"))
        .and_then(Value::as_array_mut)
    {
        Some(refs) => refs.push(reference),
        None => op["basis"] = json!({"category": "task_scope", "refs": [reference]}),
    }
    Some(())
}

async fn cite_test_adopt(
    State(fixture): State<Fixture>,
    req: Request<Body>,
    next: Next,
) -> Response {
    if req.uri().path() != OPS {
        return next.run(req).await;
    }
    let (mut parts, body) = req.into_parts();
    let Ok(bytes) = axum::body::to_bytes(body, usize::MAX).await else {
        return next.run(Request::from_parts(parts, Body::empty())).await;
    };
    let mut op: Value = match serde_json::from_slice(&bytes) {
        Ok(op) => op,
        Err(_) => {
            return next
                .run(Request::from_parts(parts, Body::from(bytes)))
                .await;
        }
    };
    if cite(&fixture, &mut op).is_none() {
        return next
            .run(Request::from_parts(parts, Body::from(bytes)))
            .await;
    }
    let bytes = serde_json::to_vec(&op).unwrap_or_else(|_| bytes.to_vec());
    parts.headers.remove(header::CONTENT_LENGTH);
    next.run(Request::from_parts(parts, Body::from(bytes)))
        .await
}
