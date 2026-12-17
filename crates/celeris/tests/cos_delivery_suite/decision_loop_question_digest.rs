//! ADR 2026-12-16-objective-decision-loop A12-5: 通常の質問（`urgency = daily`）は日次の集約の時刻まで送らず、過ぎたら
//! 目的ごとに並べた 1 通にまとめる。`urgency = immediate` の件だけが次の tick で 1 件ずつ届く。
//!
//! notifier の 1 tick（`support/notifier.rs`）を偽 webhook（127.0.0.1）に向けて回す。時刻はすべて引数で渡し、
//! 実時間を待たない。集約の時刻は `[notify] digest_schedule` の既定（毎日 0 時 UTC）。
use serde_json::{Value, json};
use task_core::{NotificationKind, SqliteStore, Task};
use time::{Duration, OffsetDateTime};

use crate::cos_chat_triage_scenarios::{at, config, ingest, question_task, view};
use crate::notifier::Notifier;
use crate::notify::SendBatch;
use crate::webhook::{Hook, hook};

/// `at()`（2027-01-15 08:00 UTC）の後の最初の集約の時刻。
fn fire() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_800_057_600).expect("2027-01-16T00:00:00Z")
}

struct Env {
    dir: tempfile::TempDir,
    store: SqliteStore,
    hook: Hook,
}

/// 人に回した 1 件: 元の task・CoS の受信箱の item・outbox の行。
struct Asked {
    task: Task,
    item: String,
    row: String,
}

async fn env() -> Env {
    let dir = tempfile::tempdir().expect("dir");
    let store = SqliteStore::open(&dir.path().join("celeris.db")).expect("db");
    Env {
        dir,
        store,
        hook: hook().await,
    }
}

/// `task_api::cos::inbox::outbox_body` が書く、必須欄の揃った packet（A12-4）。
fn packet(task: &Task, objective: &str, urgency: &str) -> Value {
    let title = &task.title;
    json!({
        "summary": format!("{title}の可否"),
        "objective_key": objective,
        "background": format!("{title}の経緯と根拠"),
        "decide_now_reason": format!("{title}を今決める理由"),
        "options": [
            {"key": "go", "label": "進める", "detail": "意味", "consequence": format!("{title}が進む")},
            {"key": "stop", "label": "やめる", "detail": "意味", "consequence": format!("{title}が止まる")},
        ],
        "recommended": "go",
        "recommendation_reason": format!("{title}を推す理由"),
        "on_answer": format!("{title}の答えの後の動き"),
        "deadline_at": "2027-01-20T00:00:00Z",
        "on_no_answer": "hold",
        "urgency": urgency,
        "web_path": format!("/tasks/{}", task.id),
    })
}

/// `cos_chat::fallback::fallback_body` が書く行（選択肢は文字列の列。CoS の必須欄は無い）。
fn fallback(task: &Task, summary: &str, urgency: &str) -> Value {
    json!({
        "route": "fallback",
        "urgency": urgency,
        "headline": "CoS 不在のため直接通知",
        "unavailable_reason": "quota 切れ",
        "title": task.title,
        "summary": summary,
        "options": ["承認する", "断る"],
        "recommended": "承認する",
        "recommendation_text": "承認する（元の待ちの提示。CoS の推奨ではない）",
        "web_path": format!("/tasks/{}", task.id),
    })
}

impl Env {
    fn db(&self) -> std::path::PathBuf {
        self.dir.path().join("celeris.db")
    }

    /// CoS が人に回した質問 1 件を `created` の行として outbox に置く。
    fn ask(&self, title: &str, body: impl Fn(&Task) -> Value, created: OffsetDateTime) -> Asked {
        let task = question_task(&self.store, title);
        let item = ingest(&self.store, &self.db(), &task, title);
        let row = self
            .claim(&item, "escalation", &body(&task), created)
            .expect("claimed");
        Asked { task, item, row }
    }

    /// dispatcher と CoS の resolve と同じ順: 経路を取り、item の state を進める。
    fn claim(&self, item: &str, route: &str, body: &Value, now: OffsetDateTime) -> Option<String> {
        let row = self
            .store
            .cos_triage_outbox_claim(item, route, &body.to_string(), now)
            .expect("outbox")?;
        let state = if route == "fallback" {
            "fallback"
        } else {
            "escalated"
        };
        assert!(
            self.store
                .cos_triage_resolve(item, state, None, None, now)
                .expect("resolve")
        );
        Some(row)
    }

    fn root_done(&self, key: &str, body: &str, created: OffsetDateTime) -> String {
        self.store
            .notification_upsert_pending(
                NotificationKind::RootDoneSummary,
                key,
                body,
                None,
                created,
            )
            .expect("insert")
            .expect("new")
            .id
            .to_string()
    }

    async fn tick(&self, now: OffsetDateTime) -> Option<SendBatch> {
        let view = view(self.dir.path());
        let notifier = Notifier {
            store: &self.store,
            db: &self.db(),
            view: &view,
            config: &config(),
            url: &self.hook.url,
        };
        let pending = self.store.notification_pending().expect("pending");
        notifier.tick(&pending, now).await
    }

    /// webhook が受けた各 POST の `content`。
    fn posts(&self) -> Vec<String> {
        let bodies = self.hook.bodies.lock().expect("bodies");
        bodies
            .iter()
            .map(|b| {
                let payload: Value = serde_json::from_str(b).expect("json");
                payload["content"].as_str().expect("content").to_owned()
            })
            .collect()
    }

    /// 行の `(attempts, ok, error)`。
    fn row(&self, id: &str) -> (u32, Option<bool>, Option<String>) {
        let rows = self.store.notification_recent(100).expect("recent");
        let row = rows.iter().find(|n| n.id.to_string() == id).expect("row");
        (row.attempts, row.ok, row.error.clone())
    }
}

fn ids(batch: &SendBatch) -> Vec<String> {
    batch.ids.iter().map(ToString::to_string).collect()
}

fn link(task: &Task) -> String {
    format!("http://127.0.0.1:7720/tasks/{}", task.id)
}

/// 不変条件: daily の件は集約の時刻まで 1 通も送らず、過ぎた最初の tick で 1 通にまとめ、目的ごとに並べて必須欄を出す。
/// 既存の送信の試験は「pending の行は次の tick で 1 件ずつ送る」だけを見るので、早すぎる送信を検出できない。
#[tokio::test]
async fn decision_loop_question_digest_waits_until_schedule() {
    let env = env().await;
    let b = env.ask("公開B", |t| packet(t, "outcome:b", "daily"), at());
    let a = env.ask(
        "公開A",
        |t| packet(t, "incident:a", "daily"),
        at() + Duration::hours(1),
    );
    for now in [
        at() + Duration::seconds(30),
        at() + Duration::hours(2),
        fire() - Duration::seconds(1),
    ] {
        assert_eq!(env.tick(now).await, None, "sent before the digest: {now}");
    }
    assert!(env.posts().is_empty());

    let sent = env.tick(fire()).await.expect("the digest");
    assert_eq!(ids(&sent), vec![a.row, b.row]);
    let posts = env.posts();
    assert_eq!(posts.len(), 1, "{posts:?}");
    let text = &posts[0];
    let (first, second) = text
        .split_once("## outcome:b")
        .expect("the second objective");
    for (part, key, asked, title) in [
        (first, "## incident:a", &a.task, "公開A"),
        (second, "", &b.task, "公開B"),
    ] {
        for required in [
            key.to_owned(),
            format!("{title}の可否"),
            format!("{title}の経緯と根拠"),
            format!("{title}を今決める理由"),
            format!("go: 進める — {title}が進む"),
            format!("stop: やめる — {title}が止まる"),
            format!("go（{title}を推す理由）"),
            format!("{title}の答えの後の動き"),
            "2027-01-20T00:00:00Z".to_owned(),
            "保留のまま待つ".to_owned(),
            link(asked),
        ] {
            assert!(part.contains(&required), "missing {required}: {part}");
        }
        assert!(!part.contains("記載なし"), "{part}");
    }
    assert!(!text.contains("意味"), "detail is not shown: {text}");
}

/// 不変条件: immediate の件は次の tick で 1 件で届き、先に作られた daily の件を連れて行かない。
#[tokio::test]
async fn decision_loop_question_immediate_sent_before_digest() {
    let env = env().await;
    let daily = env.ask("通常", |t| packet(t, "outcome:a", "daily"), at());
    let urgent = env.ask(
        "期限切迫",
        |t| packet(t, "outcome:a", "immediate"),
        at() + Duration::minutes(1),
    );
    let sent = env
        .tick(at() + Duration::seconds(90))
        .await
        .expect("the immediate item");
    assert_eq!(ids(&sent), vec![urgent.row]);
    assert!(sent.content.contains("期限切迫の可否"), "{}", sent.content);
    assert!(!sent.content.contains("通常"), "{}", sent.content);
    assert_eq!(env.tick(at() + Duration::minutes(2)).await, None);
    let digest = env.tick(fire()).await.expect("the digest");
    assert_eq!(ids(&digest), vec![daily.row]);
    assert_eq!(env.posts().len(), 2);
}

/// 不変条件: 集約で送った行は sent になり、後の tick・次の日の集約の時刻でも再送しない。
#[tokio::test]
async fn decision_loop_question_digest_not_resent() {
    let env = env().await;
    let rows = ["一件目", "二件目"].map(|title| {
        env.ask(title, |t| packet(t, "outcome:a", "daily"), at())
            .row
    });
    let sent = env.tick(fire()).await.expect("the digest");
    assert_eq!(ids(&sent).len(), 2, "one message carries both");
    for later in [
        Duration::seconds(30),
        Duration::hours(1),
        Duration::days(1),
        Duration::days(2),
    ] {
        assert_eq!(env.tick(fire() + later).await, None, "{later}");
    }
    assert_eq!(env.posts().len(), 1);
    assert!(
        env.store
            .notification_pending()
            .expect("pending")
            .is_empty()
    );
    for row in &rows {
        assert_eq!(env.row(row), (1, Some(true), None), "sent once");
    }
}

/// 不変条件: 同じ件は fallback と escalation で 2 回届かない。集約を待つ間に CoS が判断したら CoS の文だけが届き、
/// 送った後の経路の取り直しは行を作らない。
#[tokio::test]
async fn decision_loop_question_same_item_not_sent_twice() {
    let env = env().await;
    // (1) fallback が経路を取り、集約の前に CoS が人に回す: CoS の文が 1 回。
    let judged = question_task(&env.store, "先に退避");
    let item = ingest(&env.store, &env.db(), &judged, "先に退避");
    let withdrawn = env
        .claim(
            &item,
            "fallback",
            &fallback(&judged, "元の待ちの文", "daily"),
            at(),
        )
        .expect("fallback");
    assert_eq!(env.tick(at() + Duration::seconds(30)).await, None);
    let taken = env
        .claim(
            &item,
            "escalation",
            &packet(&judged, "outcome:a", "daily"),
            at() + Duration::hours(1),
        )
        .expect("CoS takes the unsent fallback's route");
    // (2) escalation が先: fallback は行を作らない。
    let asked = env.ask("先に質問", |t| packet(t, "outcome:a", "daily"), at());
    assert_eq!(
        env.claim(
            &asked.item,
            "fallback",
            &fallback(&asked.task, "x", "daily"),
            at()
        ),
        None
    );
    // (3) fallback だけの件: 選択肢・不在理由が出て、CoS が書いていない欄は「記載なし」と出る。
    let alone = question_task(&env.store, "退避だけ");
    let alone_item = ingest(&env.store, &env.db(), &alone, "退避だけ");
    let alone_row = env
        .claim(
            &alone_item,
            "fallback",
            &fallback(&alone, "退避の文", "daily"),
            at(),
        )
        .expect("fallback");

    let sent = env.tick(fire()).await.expect("the digest");
    let mut got = ids(&sent);
    got.sort();
    let mut want = vec![taken, asked.row, alone_row];
    want.sort();
    assert_eq!(got, want);
    let text = &sent.content;
    assert!(!text.contains("元の待ちの文"), "{text}");
    assert_eq!(env.row(&withdrawn).1, Some(false));
    let (_, last) = text.split_once("## （目的なし）").expect("no objective");
    for required in [
        "CoS 不在のため直接通知",
        "quota 切れ",
        "退避の文",
        "承認する",
        "断る",
        "CoS の推奨ではない",
        "記載なし: 今決める理由・期限・無回答時",
        &link(&alone),
    ] {
        assert!(last.contains(required), "missing {required}: {last}");
    }

    // 送った後は、どちらの件も経路を取り直せず、次の集約でも届かない。
    for (item, task) in [(&item, &judged), (&alone_item, &alone)] {
        for (route, body) in [
            ("fallback", fallback(task, "again", "daily")),
            ("escalation", packet(task, "outcome:a", "daily")),
        ] {
            let again = env
                .store
                .cos_triage_outbox_claim(item, route, &body.to_string(), fire())
                .expect("outbox");
            assert_eq!(again, None, "{route}");
        }
    }
    assert_eq!(env.tick(fire() + Duration::days(1)).await, None);
    assert_eq!(env.posts().len(), 1);
}

/// 不変条件: CoS の停止の知らせ（urgency = immediate の fallback の行）は集約を待たず、待っている daily の件より先に届く。
#[tokio::test]
async fn decision_loop_question_cos_stop_notice_stays_immediate() {
    let env = env().await;
    let daily = env.ask("通常", |t| packet(t, "outcome:a", "daily"), at());
    let stop = question_task(&env.store, "CoS の停止");
    let item = ingest(&env.store, &env.db(), &stop, "CoS の停止");
    let row = env
        .claim(
            &item,
            "fallback",
            &fallback(&stop, "CoS が止まっている", "immediate"),
            at() + Duration::minutes(1),
        )
        .expect("fallback");
    let sent = env
        .tick(at() + Duration::minutes(2))
        .await
        .expect("the stop notice");
    assert_eq!(ids(&sent), vec![row]);
    for required in [
        "CoS 不在のため直接通知",
        "CoS が止まっている",
        "選択肢: 承認する / 断る",
        "不在理由: quota 切れ",
        &link(&stop),
    ] {
        assert!(
            sent.content.contains(required),
            "missing {required}: {}",
            sent.content
        );
    }
    let digest = env.tick(fire()).await.expect("the digest");
    assert_eq!(ids(&digest), vec![daily.row]);
}

/// 不変条件: root の完了の要約は 1 root ごとに即時に送らず、質問と同じ集約の 1 通に、本文を変えずに入る。
#[tokio::test]
async fn decision_loop_question_root_done_summary_joins_digest() {
    let env = env().await;
    let body = |n: u32| {
        format!(
            "完了: 仕事{n}\nまとめ{n}\nスレッド: http://web/?thread={n}\ntask: http://web/tasks/{n}"
        )
    };
    let one = env.root_done("t1:1", &body(1), at());
    let two = env.root_done("t2:1", &body(2), at() + Duration::hours(3));
    let asked = env.ask(
        "質問",
        |t| packet(t, "outcome:a", "daily"),
        at() + Duration::hours(4),
    );
    for now in [at() + Duration::seconds(30), at() + Duration::hours(5)] {
        assert_eq!(env.tick(now).await, None, "{now}");
    }
    let sent = env.tick(fire()).await.expect("the digest");
    assert_eq!(ids(&sent), vec![asked.row, one, two]);
    let (_, last) = sent
        .content
        .split_once("## （目的なし）")
        .expect("no objective");
    assert!(last.contains(&body(1)) && last.contains(&body(2)), "{last}");
    assert_eq!(env.tick(fire() + Duration::seconds(30)).await, None);
    assert_eq!(env.posts().len(), 1);
}

/// 不変条件: 1 通は上限を超えず、1 tick に 1 通で、件を跨いで切らず、どの件も 1 回だけ link つきで届く。1 件で上限を
/// 超える件も link を残して 1 通に収まる。
#[tokio::test]
async fn decision_loop_question_digest_splits_one_message_per_tick() {
    let env = env().await;
    let mut asked: Vec<Asked> = (0..5)
        .map(|n| {
            let long = |t: &Task| {
                let mut p = packet(t, &format!("outcome:o{n}"), "daily");
                p["background"] = json!("経".repeat(280));
                p["decide_now_reason"] = json!("理".repeat(180));
                p
            };
            env.ask(&format!("件{n}"), long, at())
        })
        .collect();
    let huge = |t: &Task| {
        let mut p = packet(t, "outcome:z", "daily");
        for field in ["summary", "background", "decide_now_reason", "on_answer"] {
            p[field] = json!("長".repeat(4000));
        }
        p["options"] = json!(
            (0..8)
                .map(|k| json!({"key": format!("k{k}"), "label": "札".repeat(200), "consequence": "果".repeat(200)}))
                .collect::<Vec<_>>()
        );
        p
    };
    asked.push(env.ask("巨大", huge, at()));

    let mut sent = Vec::new();
    for tick in 0..20 {
        let now = fire() + Duration::seconds(30 * tick);
        let Some(batch) = env.tick(now).await else {
            break;
        };
        sent.push(batch);
        assert_eq!(env.posts().len(), sent.len(), "one message per tick");
    }
    assert!((2..=asked.len()).contains(&sent.len()), "{}", sent.len());
    assert!(sent[0].ids.len() > 1, "short items share a message");
    let mut seen = Vec::new();
    let mut rest = asked.len();
    for batch in &sent {
        assert!(batch.content.chars().count() <= 1900, "{}", batch.content);
        rest -= batch.ids.len();
        assert_eq!(
            batch.content.contains(&format!("続きの {rest} 件")),
            rest > 0,
            "{}",
            batch.content
        );
        for a in &asked {
            assert_eq!(
                batch.content.contains(&link(&a.task)),
                ids(batch).contains(&a.row),
                "the link goes with its item"
            );
        }
        seen.extend(ids(batch));
    }
    let want: Vec<String> = asked.into_iter().map(|a| a.row).collect();
    assert_eq!(seen, want, "each item once, in objective order");
}

/// 不変条件: 集約の時刻の後に来た件は、集約の残りを送っている間でも次の集約まで待つ（日次に 1 回）。
#[tokio::test]
async fn decision_loop_question_digest_row_after_fire_waits_for_next() {
    let env = env().await;
    let before = env.ask("前", |t| packet(t, "outcome:a", "daily"), at());
    let after = env.ask(
        "後",
        |t| packet(t, "outcome:a", "daily"),
        fire() + Duration::seconds(10),
    );
    let sent = env
        .tick(fire() + Duration::seconds(30))
        .await
        .expect("the digest");
    assert_eq!(ids(&sent), vec![before.row]);
    assert_eq!(env.tick(fire() + Duration::minutes(1)).await, None);
    let next = env
        .tick(fire() + Duration::days(1))
        .await
        .expect("the next digest");
    assert_eq!(ids(&next), vec![after.row]);
}

/// 不変条件: 集約を待つ間に人が web で答えた件は、送信の直前の確認で取り下げて入れない。残りの件は送る。
#[tokio::test]
async fn decision_loop_question_digest_withdraws_resolved_items() {
    let env = env().await;
    let answered = env.ask("回答済み", |t| packet(t, "outcome:a", "daily"), at());
    let open = env.ask("未回答", |t| packet(t, "outcome:a", "daily"), at());
    assert_eq!(env.tick(at() + Duration::seconds(30)).await, None);
    task_ops::gate::answer(
        &env.store,
        answered.task.id,
        "web で答えた".into(),
        "human:test",
        None,
    )
    .expect("human answer");
    let sent = env.tick(fire()).await.expect("the digest");
    assert_eq!(ids(&sent), vec![open.row]);
    assert!(!sent.content.contains("回答済み"), "{}", sent.content);
    assert_eq!(
        env.row(&answered.row),
        (0, Some(false), Some("superseded".into()))
    );
}

/// 不変条件: 文面を作れない件（link が不正）は失敗として記録し、同じ集約の他の件を止めない。
#[tokio::test]
async fn decision_loop_question_digest_bad_item_does_not_block_others() {
    let env = env().await;
    let bad = |t: &Task| {
        let mut p = packet(t, "outcome:a", "daily");
        p["web_path"] = json!("//evil.example/x");
        p
    };
    let bad = env.ask("壊れた件", bad, at());
    let good = env.ask("正しい件", |t| packet(t, "outcome:a", "daily"), at());
    let sent = env.tick(fire()).await.expect("the digest");
    assert_eq!(ids(&sent), vec![good.row]);
    assert!(!sent.content.contains("evil"), "{}", sent.content);
    assert_eq!(
        env.row(&bad.row),
        (1, None, Some("invalid CoS web path".into()))
    );
}
