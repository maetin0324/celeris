//! run の文脈の組み立て（run_extras・session・knowledge・skills・milestone）。ADR-0082 の L1。

use super::*;

/// 付記 (b): worker と planner の run の作業場所の情報（review 方針）。file は size の制約で `health_review/` に置く。
#[path = "../health_review/worker_profile.rs"]
pub(super) mod worker_profile;

/// 試行の作業場所の中の試行用 KB（campaign runner の `build_seed` が置く `kb/`）。
const TRIAL_KB_DIR: &str = "kb";
/// worker の `celerisctl knowledge` が最優先で読む根の env（ADR-0047 D3。`--root` の次）。
pub(super) const TRIAL_KB_ENV: &str = "CELERIS_KNOWLEDGE_ROOT";
/// 試行の根 task を探す `parent_id` の鎖の上限（循環の保険。木の深さの上限より十分大きい）。
const TRIAL_ROOT_DEPTH_LIMIT: usize = 64;

/// campaign 試行に属する task の文脈の範囲（ADR 2026-10-17-mlsys-trial-context-isolation）。
pub(super) struct TrialScope {
    /// 試行用 KB（試行の根 task の作業場所の `kb/`）。根がローカルでなければ `None`。
    pub(super) kb: Option<PathBuf>,
}

impl Dispatcher {
    /// ADR-0016 D1 / D3, ADR-0027 D1: run 開始時にワーカーへ渡す役割の指示文、委譲できる run なら使える
    /// 分野の一覧、集約 run なら子の要約。
    ///
    /// ADR 2026-11-21-strategy-evidence-contract 付記 2026-12-05: `lineage` は祖先と案件の依頼（子の要約は空）。dispatch_one が
    /// admit の `AdmissionFact::ProjectRow` で `prompt_ancestors::lineage_fact` から集めた値で、ここは読み直さずに子の要約だけを
    /// 足す。
    pub(super) fn run_extras(
        &self,
        task: &Task,
        worktree: Option<&task_worker::TaskWorkspaces>,
        // ADR-0054 D1（Phase 67）: 選んだアカウントとアダプタ id。CoS の対話・部門長のレビュー run の
        // 継続セッション（`session` / `session_diff`）を決めるのに要る。他の全ての値の計算には使わない。
        account: Option<&str>,
        adapter_id: &str,
        mut lineage: task_worker::protocol::TaskLineageContext,
        knowledge: Option<task_worker::protocol::KnowledgeContext>,
    ) -> Result<RunExtras, DispatchError> {
        let role = task.role.as_deref().map(|id| RoleContext {
            id: id.to_string(),
            instructions: RoleSpec::find(&self.config.roles, id)
                .and_then(|r| r.instructions.clone())
                .unwrap_or_default(),
        });
        // ADR-0027 D1 / ADR-0028 D3: 委譲の指示文を出す run（Execute/Approval）と、子の分野を選べる
        // Plan run（`build_plan_prompt` も同じ節を出す）にだけ使える分野の一覧を渡す
        // （プロンプト側の条件と同じ。`claude_code::build_prompt` 参照）。
        // ADR-0033 D4 / Phase 28: 対話 run は委譲できないので渡さない（`delegate.json` を書かせない）。
        let is_conv = task_core::is_conversation(task);
        // ADR-0079 D4 (4)（Phase R1b）: 木の節点（計画の unit から作った子 task）の run は委譲できない
        // （子を作る入口は計画の kind task の unit だけ）。
        let available_genres = if !is_conv
            && task.tree.is_none()
            && matches!(
                task.kind,
                TaskKind::Execute | TaskKind::Approval | TaskKind::Plan
            ) {
            self.config
                .genres
                .iter()
                .map(|g| GenreContext::from_spec(g, &self.config.roles))
                .collect()
        } else {
            Vec::new()
        };
        // ADR-0033 D4 / D6（Phase 24）: この run をする「人」（担当のノード）、その記憶、この案件での
        // 直近のやり取り、そして分解・委譲できる run には組織図。全てストアとファイルの読み取りだけで、
        // LLM は使わない（DESIGN 原則 1）。
        let org = if task.assignee.is_some() || !available_genres.is_empty() {
            self.store.org_list()?
        } else {
            Vec::new()
        };
        let assigned = task
            .assignee
            .as_deref()
            .and_then(|id| org.iter().find(|n| n.id == id));
        let node = assigned.map(|n| NodeContext {
            id: n.id.clone(),
            name: n.name.clone(),
            brief: n.brief.clone(),
        });
        // ADR-0033 D5（Phase 26）: 担当がいる run にだけ、その担当宛て + 全員向けの永続の認可を注入する
        // （担当がいない run に、たまたま同じ id を持つ他ノード宛ての規則を混ぜないため。memory/conversation
        // と同じ条件）。
        // ADR 2026-10-17-mlsys-trial-context-isolation D1: campaign 試行に属する task（自身か祖先が
        // campaign 識別を持つ。ADR 2026-10-16-campaign-identity-propagation の解決をそのまま使う）。
        let trial = self.trial_scope(task)?;
        let standing_rules = match assigned {
            Some(n) if trial.is_none() => self
                .store
                .standing_rule_list(Some(&n.id))?
                .into_iter()
                .map(|r| r.rule)
                .collect(),
            _ => Vec::new(),
        };
        // 試行 task には担当の記憶・会話履歴を載せない（D2。他 arm・他反復・通常運用の痕跡を混ぜない）。
        let memory = match (&self.config.memory_dir, assigned) {
            (Some(dir), Some(n)) if trial.is_none() => Some(
                MemoryDir::new(dir).load(&n.id, task.project_id.map(|p| p.to_string()).as_deref()),
            ),
            _ => None,
        };
        let conversation = match assigned {
            Some(n) if trial.is_none() => {
                let mut turns: Vec<ConversationTurn> = self
                    .store
                    .message_list(
                        &n.id,
                        task.project_id,
                        task_ops::conversation::CONVERSATION_HISTORY,
                    )?
                    .iter()
                    .map(|m| ConversationTurn {
                        role: m.role,
                        text: m.text.clone(),
                    })
                    .collect();
                // 監査 L-6: 今回の本文（`objective`）と同じ最後の `user` の行は落とす（二重に載せない）。
                if let Some(last) = turns.last()
                    && last.role == task_core::MessageRole::User
                    && last.text == task.objective
                {
                    turns.pop();
                }
                turns
            }
            _ => Vec::new(),
        };
        // ADR-0033 D4 / Phase 28: 対話 run にだけ、相手が秘書（ADR-0046 D6 の CoS）かそれ以外かを渡す
        // （`preamble` が「作業を始めるな、返事だけ書け」の指示文を出し分けるためだけの印。担当が組織に
        // 無ければ CoS 以外扱いにする。判定は決定的で LLM は使わない）。
        let conversation_addressee = if is_conv {
            Some(match assigned {
                Some(n) if n.kind == OrgKind::Secretary => ConversationAddressee::Secretary,
                _ => ConversationAddressee::Other,
            })
        } else {
            None
        };
        // 分解・委譲できる run（`available_genres` を渡す run と同じ条件）にだけ組織図を渡す。
        // ADR-0046 D6: **CoS の対話 run** にも渡す（誰が何をできるかを見せる。人選はしない）。
        let is_cos_conversation = conversation_addressee == Some(ConversationAddressee::Secretary);
        // ADR-0054 D1（Phase 67）: CoS の対話は継続セッション（全体で 1 本。`project_id` は常に `None`。案件を開いていても同じ）。
        // 対応しないアダプタ（claude-code/codex/acp 以外）では継続しない（前置きは Phase 66 までと同じ）。run は lease と
        // WorkerStarted で確定済みなので新規の行はここで書く（ADR 2026-12-15-node-session-open-at-launch D1）。organization /
        // node / memory / conversation はこの直後で、継続中（`resume = true`）なら差分だけにする（D1「前置きは継続中は差分だけ」）。
        let (session, session_diff) = if is_cos_conversation {
            self.resolve_node_session(
                task_core::COS_ID,
                task_core::SessionKind::Conversation,
                None,
                adapter_id,
                account,
                OffsetDateTime::now_utc(),
            )?
            .opened()?
        } else {
            (None, Vec::new())
        };
        // ADR-0054 D1: 継続中（`resume = true`）の CoS 対話 run だけ、この後の brief・記憶・組織の一覧・
        // 直近のやり取り・進行中の案件を差分に置き換える（省く）。新規セッション（`resume = false`。
        // rollover・アカウント変更・resume 失敗の後を含む）では、これまでどおり全量を渡す。
        let continuing = is_cos_conversation && session.as_ref().is_some_and(|s| s.resume);
        let node = if continuing { None } else { node };
        let memory = if continuing { None } else { memory };
        let conversation = if continuing { Vec::new() } else { conversation };
        let organization = if (available_genres.is_empty() && !is_cos_conversation) || continuing {
            Vec::new()
        } else {
            org.iter()
                .map(|n| OrgNodeContext::with_profile(n, &task_core::resolve_profile(&org, &n.id)))
                .collect()
        };
        // ADR-0046 D1（Phase 59）: 担当ノードの実効 profile（根→葉の merge ＋ タスクの上書き）。
        // profile を 1 つも書いていない組織では `None`（前置きは Phase 58 までとバイト単位で同じ）。
        let profile = assigned.and_then(|n| {
            let mut effective = task_core::resolve_profile(&org, &n.id);
            // 試行 task: 組織が継がせる知識・skills の mount は使わない（D1/D3）ので前置きにも出さない。
            if trial.is_some() {
                effective.knowledge.clear();
                effective.skills_mounts.clear();
            }
            if effective.is_trivial() {
                None
            } else {
                Some(effective.with_task(task))
            }
        });
        // ADR-0046 D4（Phase 59）: 既定（`production`）の進め方は渡さない（前置きを変えない）。
        let mode = if task.mode == task_core::TaskMode::Production {
            None
        } else {
            Some(task.mode)
        };
        // Phase 30（ADR-0033 D4 追記）: 対話は常に対話用分野で走る（`task.genre`）。その人が自分の仕事で
        // 何を使うかを知って答えられるように、対話 run にだけ、担当ノード**自身**の分野
        // （`node.genre`。対話用分野とは別物）を「仕事で使う道具」として渡す。決定的（`[[genres]]` の
        // manifest を引くだけ）。
        let work_genre = if is_conv {
            assigned
                .and_then(|n| n.genre.as_deref())
                .and_then(|id| GenreSpec::find(&self.config.genres, id))
                .map(|g| GenreContext::from_spec(g, &self.config.roles))
        } else {
            None
        };
        // Phase 33（ADR-0033 D4 追記。実機の事故 — 担当が自分の直近の失敗を知らずに「対象タスク ID が
        // 必要です」と聞き返した — の再発防止）: 対話 run にだけ、担当の直近の仕事を渡す。
        let recent_work = if is_conv {
            match assigned {
                Some(n) => self.recent_work_of(&n.id, task.project_id)?,
                None => Vec::new(),
            }
        } else {
            Vec::new()
        };
        // Phase 41（ADR-0038 D1）: 途中目標レビューの対話 run にだけ、その途中目標とそこまでの仕事の成果を
        // 渡す（集めるのは決定的: ストアのタスク・イベントと成果物ファイルを読むだけ）。
        let milestone_review = match task_core::milestone_review_of(task) {
            Some(milestone_id) => self.milestone_review_of(task.project_id, milestone_id)?,
            None => None,
        };
        // Phase 43（ADR-0039 D3）: 案件が作業場所を決めていれば、その場所を前置きに出す（決定的:
        // `projects.workspace` を引いて 1 行にするだけ）。対話 run（秘書との会話・途中目標のレビュー）には
        // 出さない（会話は編集をしないので、人のリポジトリの中で走らせる理由が無い。ADR-0039 D2）。
        let mut workspace_note = match conversation_addressee {
            Some(_) => None,
            None => task_ops::delegate::project_workspace(self.store.as_ref(), task)
                .map_err(ops_to_store)?
                .as_ref()
                .map(task_worker::preamble::workspace_note),
        };
        // ADR-0041 D1 / ADR-0043 D2 / D8: 作業ツリーを切る run には、リポジトリ一覧（ブランチ・base）、
        // 検査コマンド、成果物の置き場を足す。
        if conversation_addressee.is_none()
            && let Some(ws) = worktree
        {
            let mut line = task_worker::preamble::repos_note(&self.repo_notes(ws));
            // ADR-0066 D1（Phase 110b）: 共有ビルドキャッシュが有効で、かつ git のリポジトリが
            // 1 つでもあれば「`target/` は共有キャッシュにある」の 1 行を足す。
            if self.config.shared_build_cache && ws.repos.iter().any(|r| r.is_git()) {
                line.push_str(task_worker::preamble::shared_build_cache_note());
            }
            workspace_note = Some(match workspace_note {
                Some(note) => format!("{note}\n{line}"),
                None => line,
            });
        }
        // ADR-0043 D2: 計画 run には**案件のリポジトリの一覧**（名前 / 種類 / 説明）を渡す。
        // プランナーは子タスクごとに `repos: ["benchfs"]` と名前で指定する。
        if task.kind == TaskKind::Plan && conversation_addressee.is_none() {
            let listing =
                task_worker::preamble::project_repos_note(&self.project_repo_notes(task)?);
            if !listing.is_empty() {
                workspace_note = Some(match workspace_note {
                    Some(note) => format!("{note}\n{listing}"),
                    None => listing,
                });
            }
        }
        let events = self.store.events_for(task.id)?;
        // 集約 run（ADR-0016 D3）と、子の失敗によるやり直し run（ADR-0021 D1）は、子の結果を見て判断する。
        if (task.aggregate && has_aggregate_transition(&events))
            || has_child_failed_transition(&events)
            // ADR 2026-10-18: 子を起票できる run には既存の子（done・running・ready…）を示し、重複起票を避けさせる。
            || !available_genres.is_empty()
        {
            for child in self.store.children(task.id)? {
                if child.kind == TaskKind::Approval {
                    continue;
                }
                let child_events = self.store.events_for(child.id)?;
                let outcome = child_events.iter().rev().find_map(|(_, e)| match e {
                    Event::WorkerFinished {
                        outcome,
                        role: None,
                        ..
                    } => Some(outcome.clone()),
                    _ => None,
                });
                let artifacts = child_events
                    .iter()
                    .filter_map(|(_, e)| match e {
                        Event::ArtifactProduced { artifact, .. } => Some(artifact.clone()),
                        _ => None,
                    })
                    .collect();
                // ADR-0041 D1: 子は親の作業場所を継ぐので、子ごとに別の worktree になる。親が成果を
                // 統合するときは子のブランチを merge する（統合は LLM の仕事）。
                let child_worktree = self.task_workspaces_for(&child);
                lineage.children.push(ChildSummary {
                    id: child.id,
                    title: child.title.clone(),
                    role: child.role.clone(),
                    status: child.status,
                    outcome,
                    artifacts,
                    workspace: child_worktree
                        .as_ref()
                        .map(|ws| ws.task_dir.clone())
                        .or_else(|| self.task_dir(&child)),
                    branch: child_worktree.and_then(|ws| {
                        ws.repos
                            .first()
                            .and_then(|r| r.branch().map(str::to_string))
                    }),
                });
            }
        }
        // ADR-0044 D2（Phase 53）: コメントの糸（最新 20 件、古い順）と、直前の run を止めた人のコメント。
        // どちらも決定的に引くだけ（LLM は関与しない）。
        let all_comments = self.store.comments_for(task.id)?;
        // ADR-0140 付記 comment-resume: resume を拒否された run は前置きを受け取っていないので、割り込みの
        // 消化に数えない（session が無くて checkpoint の fresh に倒れた run にもコメントを載せる）。
        let interrupt = task_ops::comment::interrupting_comment(
            &super::continuation_session::without_resume_rejected_finishes(&events),
            &all_comments,
        )
        .map(|c| c.body.clone());
        let comments: Vec<CommentContext> = all_comments
            .iter()
            .skip(
                all_comments
                    .len()
                    .saturating_sub(task_core::PREAMBLE_COMMENTS),
            )
            .map(CommentContext::from)
            .collect();
        // ADR-0056 D3（Phase 79）: 担当ノードの実効 profile が継いだ skills mount を KB から解決する。
        // 決定的（ファイルを読むだけ。LLM は関与しない）。見つからない名前は run を落とさず、呼び出し元
        // （`dispatch_ready`）が `status` の進行イベントを 1 行出す。
        // 試行 task には skills を渡さない（D3。根は通常の KB で、A arm は skills を受けない）。
        let profile_skills_mounts: Vec<String> = assigned
            .filter(|_| trial.is_none())
            .map(|n| task_core::resolve_profile(&org, &n.id).skills_mounts)
            .unwrap_or_default();
        let (skills, missing_skills) =
            self.skills_context(&profile_skills_mounts, task_ops::knowledge::SkillUse::Work);
        // ADR-0048 D3（Phase 60b）: CoS の対話 run にだけ、進行中の案件とその途中目標を渡す
        // （`actions` の `create_task.project` を選ぶ材料。決定的にストアを
        // 読むだけ。CoS 以外の run・継続中の run（ADR-0054 D1: 差分に「新しい案件」が乗る）では常に空）。
        let active_projects = if is_cos_conversation && !continuing {
            self.active_projects_context()?
        } else {
            Vec::new()
        };
        // ADR-0059 D6（Phase 99）/ Phase 99b 追記: CoS が `create_task.workspace` を組む材料として、
        // 既知のクラスタとその実効 work_dir を渡す（未登録なら `work_dir: null` なので、CoS は `path`
        // を省略すべきと分かる。D4 の指示文と対）。`recent_work` / `knowledge` / `profile` / `role` と
        // 同じく、継続中の run でも毎回渡す（1 回渡してもクラスタの登録・接続状態は変わりうる「いまの
        // 状態」であり、`active_projects` のような「前回からの差分」で足りるものとは性質が違う）。
        let clusters = if is_cos_conversation {
            self.cluster_context()
        } else {
            Vec::new()
        };
        Ok(RunExtras {
            auto_leaf: None,
            token_budget: None,
            role,
            lineage,
            available_genres,
            node,
            memory,
            conversation,
            standing_rules,
            organization,
            conversation_addressee,
            work_genre,
            recent_work,
            milestone_review,
            workspace: self.run_workspace(task, workspace_note, conversation_addressee.is_none()),
            profile,
            mode,
            comments,
            interrupt,
            knowledge,
            active_projects,
            clusters,
            // ADR-0052 D2: フォールバックの判断は `dispatch_ready` がする（ここは run ごとの文脈だけ）。
            knowledge_fallback: None,
            session,
            session_diff,
            skills,
            missing_skills,
            // ADR-0072 D9/D21（Phase E2）: WU の run かどうかは `dispatch_ready` が判断し、
            // ここ（`run_extras`）の返り値を上書きする（ここでは常に `None`）。
            work_unit: None,
            continuation_override: None,
            // ADR-0140 D2・付記 session-container: WU と atomic task の worker run だけ `dispatch_ready` が
            // `resolve_continuation_session` で書く。
            continuation_session: None,
            // ADR-0072 D13/D14（Phase E3）: planner run かどうかも `dispatch_ready` が判断し、
            // ここの返り値を上書きする（ここでは常に `None`）。
            execution_planner: None,
            // ADR-0072 D14（Phase E4b 項目3）: 同上、`dispatch_ready` が planner run のときだけ
            // 上書きする（ここでは常に `None`）。
            planner_permission_mode: None,
            artifacts_dir_override: None,
            cargo_target_work_unit: None,
            cargo_target_fallback: None,
            work_unit_env: None,
            // D4: 試行 task の worker の `celerisctl knowledge` の根を試行の `kb/` に固定する。
            trial_env: trial
                .and_then(|t| t.kb)
                .map(|kb| vec![(TRIAL_KB_ENV.to_string(), kb.display().to_string())]),
            // ADR-0079 D7（Phase R3a）・付記（2026-12-05）: 決定を受け付ける worker の run だけ `dispatch_ready` が上書きする。
            decision_requests: false,
            direct_route: None,
            // ADR-0074「R7-11」: 呼び出し元（`dispatch_ready_task`）が spawn の直前に実効の予算を入れる。
            budget: None,
            // 多目的 routing Phase 3: `dispatch_one` が spawn の直前に registry へ登録して埋める。
            routing_context_ref: None,
            // ADR 2026-10-05 cos-chat-home D4: `spawn_worker` が planner でない run にだけ入れる。
            input_attachment_source: None,
            llm_route: None,
            campaign: None,
        })
    }

    /// ADR 2026-10-17-mlsys-trial-context-isolation D1: campaign 試行に属する task なら `Some`。
    /// 判定は campaign 識別の解決（自身か最も近い祖先。ADR 2026-10-16-campaign-identity-propagation D2）
    /// だけを使う。試行の KB は木の根 task（runner が `POST /tasks` で作った試行の task）の作業場所の
    /// `kb/`（runner の `build_seed` が置く）。根がローカルの作業場所でなければ `kb: None`（試行用 KB も
    /// 通常の KB も載せない側に倒す）。
    pub(super) fn trial_scope(&self, task: &Task) -> Result<Option<TrialScope>, DispatchError> {
        if self
            .store
            .task_campaign_resolve(&task.id.to_string())?
            .is_none()
        {
            return Ok(None);
        }
        let mut root = task.clone();
        for _ in 0..TRIAL_ROOT_DEPTH_LIMIT {
            let Some(parent) = root.parent_id else {
                break;
            };
            match self.store.get(parent)? {
                Some(p) => root = p,
                None => break,
            }
        }
        let kb = match &root.workspace {
            task_core::WorkspaceSpec::Local { path, .. } => Some(
                task_core::expand_home(path, task_core::home_dir().as_deref()).join(TRIAL_KB_DIR),
            ),
            task_core::WorkspaceSpec::Remote { .. } => None,
        };
        Ok(Some(TrialScope { kb }))
    }

    /// ADR-0059 D6（Phase 99）: `[[clusters]]` の id（決定的な順、昇順）と、接続状態・実効
    /// work_dir（DB の上書き `cluster_settings` > 設定ファイルの `work_dir`）。CoS の対話 run にだけ渡す。
    pub(super) fn cluster_context(&self) -> Vec<task_worker::ClusterContext> {
        let mut ids: Vec<&String> = self.config.clusters.keys().collect();
        ids.sort();
        ids.into_iter()
            .map(|id| {
                let spec = &self.config.clusters[id];
                let work_dir = self
                    .store
                    .cluster_settings_get(id)
                    .ok()
                    .flatten()
                    .and_then(|s| s.work_dir)
                    .or_else(|| {
                        spec.work_dir
                            .as_ref()
                            .map(|p| p.to_string_lossy().into_owned())
                    });
                task_worker::ClusterContext {
                    id: id.clone(),
                    connected: self.cluster.connected(id).unwrap_or(false),
                    work_dir,
                }
            })
            .collect()
    }

    /// ADR-0054 D1（Phase 67）: `(node_id, kind, project_id)` の継続セッションを決める（判断は `crate::sessions::decide`）。
    /// 新規の行は書かず `open` で返す（ADR 2026-12-15-node-session-open-at-launch D1: run の process を起こす直前に書く）。
    /// 対応しないアダプタでは空を返す（このノード・kind は継続セッションを持たない）。
    pub(super) fn resolve_node_session(
        &self,
        node_id: &str,
        kind: SessionKind,
        project_id: Option<ProjectId>,
        adapter_id: &str,
        account: Option<&str>,
        now: OffsetDateTime,
    ) -> Result<crate::sessions::NodeSessionChoice, DispatchError> {
        if !crate::sessions::adapter_supports_sessions(adapter_id) {
            return Ok(Default::default());
        }
        let active = self.store.node_session_active(node_id, kind, project_id)?;
        let rollover = self.config.session_rollover_tokens;
        let action = crate::sessions::decide(active.as_ref(), adapter_id, account, rollover);
        let (session_id, resume, diff, open) = match (action, active) {
            (crate::sessions::SessionAction::Resume, Some(active)) => {
                let diff = self.session_diff_since(node_id, active.last_used_at)?;
                (active.session_id, true, diff, None)
            }
            (crate::sessions::SessionAction::Resume, None) => {
                return Err(
                    StoreError::Invalid("session resume without an active row".into()).into(),
                );
            }
            (crate::sessions::SessionAction::Fresh(reason), stale) => {
                // ADR-0054 Phase 67b 追記: 本番の自己修復（P-67b-1）。`claude-code` の `session_id` が UUID でない行
                // （Phase 67 が ULID を渡していた事故）を置き換えるときは、次の障害調査のためにも必ずログへ残す。
                if let (Some(stale), crate::sessions::FreshReason::InvalidSessionId) =
                    (&stale, reason)
                {
                    tracing::warn!(
                        node_id,
                        kind = kind.as_str(),
                        adapter = adapter_id,
                        old_session_id = %stale.session_id,
                        "node_sessions.session_id はこのアダプタでは使えない形式（claude-code は UUID が必要）。\
                         run の起動時に retire して新しいセッションを作る（ADR-0054 Phase 67b）"
                    );
                }
                // claude-code は celeris が id を前もって決める（`--session-id`）。codex / acp はアダプタが run の途中で
                // 初めて確定させるので、確定するまでは空文字（ADR-0054 D1。発行は `crate::sessions::new_session_id`）。
                let session_id = crate::sessions::new_session_id(adapter_id);
                let row = NodeSession::new(
                    node_id,
                    kind,
                    project_id,
                    adapter_id,
                    account.map(str::to_string),
                    session_id.clone(),
                    now,
                );
                let summary = if reason.needs_summary() {
                    self.session_summary(node_id)?
                } else {
                    Vec::new()
                };
                let open = crate::sessions::SessionOpen::new(self.store.clone(), row);
                (session_id, false, summary, Some(open))
            }
        };
        let adapter = adapter_id.to_string();
        Ok(crate::sessions::NodeSessionChoice {
            handle: Some(task_worker::protocol::SessionHandle {
                adapter,
                session_id,
                resume,
            }),
            diff,
            open,
        })
    }

    /// ADR-0054 D1: 継続中セッションの前置きに出す差分（`since` より後に起きたこと。新しい人の発言・
    /// 終端タスクの要約・新しい案件。認可の結果は今回のスコープには含めない — PROGRESS の未解決事項）。
    pub(super) fn session_diff_since(
        &self,
        node_id: &str,
        since: OffsetDateTime,
    ) -> Result<Vec<String>, DispatchError> {
        // `project_id: None` = 絞らない（`message_page` の規約。ADR-0048 D1）。CoS のセッションは
        // どの案件についての発言も同じ 1 本のセッションに乗るため、案件を問わず読む。
        let messages = self.store.message_page(Some(node_id), None, None, 50)?;
        let new_messages: Vec<(OffsetDateTime, task_core::MessageRole, String)> = messages
            .into_iter()
            .map(|m| (m.created_at, m.role, m.text))
            .collect();
        let finished_tasks = self.finished_tasks_since(since)?;
        let new_projects = self.new_projects_since(since)?;
        Ok(crate::sessions::diff_lines(
            &new_messages,
            &finished_tasks,
            &[],
            &new_projects,
            since,
        ))
    }

    /// ADR-0054 D1: 新しいセッションを継ぐときの「これまでの要約」（ADR-0033 D4 の対話履歴の末尾
    /// `CONVERSATION_HISTORY` 件）。
    pub(super) fn session_summary(&self, node_id: &str) -> Result<Vec<String>, DispatchError> {
        let messages = self.store.message_page(
            Some(node_id),
            None,
            None,
            task_ops::conversation::CONVERSATION_HISTORY,
        )?;
        let history: Vec<(task_core::MessageRole, String)> =
            messages.into_iter().map(|m| (m.role, m.text)).collect();
        Ok(crate::sessions::summary_lines(
            &history,
            task_ops::conversation::CONVERSATION_HISTORY,
        ))
    }

    /// ADR-0054 D1: 前回の run 以降に終端になったタスク（支援タスクは除く）の 1 行要約。
    pub(super) fn finished_tasks_since(
        &self,
        since: OffsetDateTime,
    ) -> Result<Vec<(OffsetDateTime, String)>, DispatchError> {
        let filter = ListFilter {
            statuses: vec![Status::Done, Status::Failed, Status::Blocked],
            ..ListFilter::default()
        };
        let page = self
            .store
            .list_page(&filter, ListOrder::UpdatedDesc, None, RECENT_WORK_SCAN)?;
        let mut out = Vec::new();
        for task in page.items {
            if support_kind(&task).is_some() || task.updated_at <= since {
                continue;
            }
            let events = self.store.events_for(task.id)?;
            let outcome = recent_work_outcome(&task, &events).unwrap_or_default();
            out.push((task.updated_at, format!("{} — {outcome}", task.title)));
        }
        Ok(out)
    }

    /// ADR-0054 D1: `since` より後に作られた案件（`proposed`/`active`。人が新しく開いたもの）。
    pub(super) fn new_projects_since(
        &self,
        since: OffsetDateTime,
    ) -> Result<Vec<(OffsetDateTime, String)>, DispatchError> {
        let projects = self.store.project_list()?;
        Ok(projects
            .into_iter()
            .filter(|p| p.created_at > since)
            .map(|p| (p.created_at, p.title))
            .collect())
    }

    /// ADR-0048 D3（Phase 60b）: CoS の対話 run に渡す「進行中の案件」（`proposed` / `active` の案件だけ。
    /// 決定的にストアを読むだけ。LLM も判断も無い）。ADR-0079 D12 / D13（Phase R5a）: 途中目標は凍結したので
    /// CoS には渡さない（`milestones` は常に空。CoS は案件〈方向〉だけを選び、段階は `stages_hint` に書く）。
    pub(super) fn active_projects_context(
        &self,
    ) -> Result<Vec<ActiveProjectContext>, DispatchError> {
        let mut projects = self.store.project_list()?;
        projects.retain(|p| matches!(p.status, ProjectStatus::Proposed | ProjectStatus::Active));
        projects.sort_by_key(|p| p.id);
        let mut out = Vec::new();
        for project in projects.into_iter().take(ACTIVE_PROJECTS_SCAN) {
            out.push(ActiveProjectContext {
                repos: self
                    .store
                    .repo_list(project.id)?
                    .into_iter()
                    .map(|repo| repo.name)
                    .collect(),
                id: project.id.to_string(),
                title: project.title.clone(),
                status: project.status.as_str().to_string(),
                milestones: Vec::new(),
            });
        }
        Ok(out)
    }

    /// ADR-0047 D2（Phase 61）: この run が読める知識の**索引だけ**を組む（純粋に近い: 設定・DB・
    /// `index.json`・ファイル名を読むだけ。本文は入れない）。
    ///
    /// 実効マウント = `[knowledge] default_mounts` ＋ 案件の `projects/<slug>`（自動）
    /// ＋ タスクの明示（Phase 61 では無い。Phase 59 の実効 profile がここに合流する）。
    /// ADR-0046 D1（Phase 59 追記）: `profile_knowledge` は担当ノードの**実効 profile**が継いだ
    /// マウント（`task_core::resolve_profile(..).knowledge`）。組織の和 → 設定の既定 → 案件の順で
    /// `merge_mounts` に渡す（先に出てきたものが前置きの索引で先頭に来る）。
    pub(super) fn run_knowledge_input(
        &self,
        task: &Task,
    ) -> Result<crate::run_prepare::KnowledgeInput, DispatchError> {
        let org = self.store.org_list()?;
        let profile = task
            .assignee
            .as_deref()
            .map(|id| task_core::resolve_profile(&org, id).knowledge)
            .unwrap_or_default();
        let mounts = if let Some(trial) = self.trial_scope(task)? {
            trial
                .kb
                .iter()
                .map(|kb| task_core::KnowledgeMount::dir(kb.clone()))
                .collect()
        } else {
            let project_mounts: Vec<_> = task
                .project_id
                .and_then(|id| self.store.project_get(id).ok().flatten())
                .map(|p| task_core::KnowledgeMount::kb(format!("projects/{}", p.kb_slug())))
                .into_iter()
                .collect();
            task_core::knowledge::merge_mounts(&[
                &profile,
                &self.config.knowledge.default_mounts,
                &project_mounts,
            ])
        };
        let repos = task
            .project_id
            .and_then(|id| self.store.repo_list(id).ok())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|r| match r.location {
                task_core::WorkspaceSpec::Local { path, .. } => Some(crate::run_prepare::DocRepo {
                    name: r.name,
                    path,
                    branch: r.default_branch,
                }),
                _ => None,
            })
            .collect();
        // KB 索引の再生成は index.json を書くため、同じ tick の中で直列に保つ。
        let root = &self.config.knowledge.root;
        let kb_index = if mounts.iter().any(|m| m.kind == task_core::MountKind::Kb)
            && task_ops::knowledge::exists(root)
        {
            task_ops::knowledge::ensure_index(root).items
        } else {
            Vec::new()
        };
        Ok(crate::run_prepare::KnowledgeInput {
            mounts,
            repos,
            kb_index,
            memory_dir: self.config.memory_dir.clone(),
            node_id: task
                .assignee
                .as_ref()
                .filter(|id| org.iter().any(|n| &n.id == *id))
                .cloned(),
        })
    }

    /// ADR-0056 D3（Phase 79）: `skills_mounts`（skill 名の一覧）を KB の `skills/<name>/` から解決する
    /// （`SKILL.md` があるかどうかを読むだけ。決定的、LLM は関与しない）。見つかったものは
    /// `RunContext.skills` に乗せる `SkillMount`、見つからなかった名前は 2 つ目の戻り値（呼び出し元が
    /// `status` の進行イベントを 1 行出し、run は落とさない）。
    pub(super) fn skills_context(
        &self,
        mounts: &[String],
        run: task_ops::knowledge::SkillUse,
    ) -> (Vec<task_worker::protocol::SkillMount>, Vec<String>) {
        let root = &self.config.knowledge.root;
        let mut skills = Vec::new();
        let mut missing = Vec::new();
        for name in mounts {
            match task_ops::knowledge::skills_get(root, name) {
                Some(detail) => {
                    if !task_ops::knowledge::skill_applies_to(&detail.skill_md, run) {
                        continue;
                    }
                    let description = task_ops::knowledge::skill_description(&detail.skill_md);
                    let path = root
                        .join(task_core::knowledge::SKILLS_DIR)
                        .join(name)
                        .display()
                        .to_string();
                    skills.push(task_worker::protocol::SkillMount {
                        name: name.clone(),
                        path,
                        description,
                    });
                }
                None => missing.push(name.clone()),
            }
        }
        (skills, missing)
    }

    /// Phase 41（ADR-0038 D1）: レビューの対話 run に渡す「その途中目標のここまで」。
    /// その途中目標に属する仕事（裏方は除く。作られた順に最大 20 件）の title / status / 終端の要約 /
    /// 主な成果物（`answer.md` / `report.md` の先頭 4,000 字）を集める。LLM は使わない（DESIGN 原則 1）。
    pub(super) fn milestone_review_of(
        &self,
        project_id: Option<ProjectId>,
        milestone_id: task_core::MilestoneId,
    ) -> Result<Option<MilestoneReviewContext>, DispatchError> {
        let Some(project_id) = project_id else {
            return Ok(None);
        };
        let Some(milestone) = self
            .store
            .milestone_list(project_id)?
            .into_iter()
            .find(|m| m.id == milestone_id)
        else {
            return Ok(None);
        };
        let filter = ListFilter {
            project_id: Some(project_id),
            ..ListFilter::default()
        };
        let page = self.store.list_page(
            &filter,
            ListOrder::CreatedDesc,
            None,
            MILESTONE_REVIEW_TASK_SCAN,
        )?;
        let mut subjects: Vec<Task> = page
            .items
            .into_iter()
            .filter(|t| t.milestone_id == Some(milestone_id) && support_kind(t).is_none())
            .collect();
        subjects.sort_by_key(|t| (t.created_at, t.id));
        let mut tasks = Vec::new();
        for task in subjects.into_iter().take(MILESTONE_REVIEW_TASK_LIMIT) {
            let events = self.store.events_for(task.id)?;
            tasks.push(MilestoneTaskResult {
                title: task.title.clone(),
                status: task.status,
                outcome: recent_work_outcome(&task, &events),
                artifacts_excerpt: self.milestone_artifacts_excerpt(&task),
            });
        }
        Ok(Some(MilestoneReviewContext {
            milestone: MilestoneBrief {
                id: milestone.id.to_string(),
                title: milestone.title.clone(),
                description: milestone.description.clone(),
                status: milestone.status.as_str().to_string(),
            },
            tasks,
        }))
    }

    /// Phase 41（ADR-0038 D1）: その仕事が残した `answer.md` / `report.md` の先頭 4,000 字
    /// （両方あれば名前を見出しに付けて繋ぎ、全体を 4,000 字で切る。読めなければ空文字）。
    pub(super) fn milestone_artifacts_excerpt(&self, task: &Task) -> String {
        let Some(workspace) = self.task_dir(task) else {
            return String::new();
        };
        let dir = self.artifacts_dir(task, &workspace);
        let mut out = String::new();
        for name in MILESTONE_REVIEW_ARTIFACTS {
            if let Ok(text) = std::fs::read_to_string(dir.join(name)) {
                out.push_str(&format!("#### {name}\n"));
                out.push_str(text.trim_end());
                out.push('\n');
            }
        }
        truncate_chars(&out, MILESTONE_REVIEW_EXCERPT_CHARS)
    }

    /// Phase 33（ADR-0033 D4 追記）: `node_id` の直近の仕事（対話・まとめ・承認・レビューは除く）を
    /// 更新の新しい順に最大 10 件集める。`current_project` があれば、その案件のものを先に、
    /// 残りは他の案件から（`current_project` の中でも他の案件のものでも、それぞれ更新の新しい順は保つ）。
    /// ストアの読み取りだけで、LLM は使わない（DESIGN 原則 1）。
    pub(super) fn recent_work_of(
        &self,
        node_id: &str,
        current_project: Option<ProjectId>,
    ) -> Result<Vec<RecentWork>, DispatchError> {
        let filter = ListFilter {
            assignee: Some(node_id.to_string()),
            ..ListFilter::default()
        };
        let page = self
            .store
            .list_page(&filter, ListOrder::UpdatedDesc, None, RECENT_WORK_SCAN)?;
        let candidates: Vec<Task> = page
            .items
            .into_iter()
            .filter(|t| support_kind(t).is_none())
            .collect();
        let (same_project, other_project): (Vec<Task>, Vec<Task>) = if current_project.is_some() {
            candidates
                .into_iter()
                .partition(|t| t.project_id == current_project)
        } else {
            (Vec::new(), candidates)
        };
        let mut project_titles: HashMap<ProjectId, Option<String>> = HashMap::new();
        let mut out = Vec::with_capacity(RECENT_WORK_LIMIT);
        for task in same_project
            .into_iter()
            .chain(other_project)
            .take(RECENT_WORK_LIMIT)
        {
            let events = self.store.events_for(task.id)?;
            let artifacts = artifact_names_of(&events);
            let outcome = recent_work_outcome(&task, &events);
            let finished_at =
                if matches!(task.status, Status::Done | Status::Failed | Status::Blocked) {
                    Some(rfc3339(task.updated_at))
                } else {
                    None
                };
            let project_title = match task.project_id {
                Some(pid) => project_titles
                    .entry(pid)
                    .or_insert_with(|| self.store.project_get(pid).ok().flatten().map(|p| p.title))
                    .clone(),
                None => None,
            };
            out.push(RecentWork {
                task_id: task.id,
                title: task.title.clone(),
                project_title,
                status: task.status,
                finished_at,
                outcome,
                artifacts,
            });
        }
        Ok(out)
    }
}

/// lease を取る前に、run の文脈と開始 HEAD の読みを起こす。待機中は run を作らない。
pub(super) fn prepare(
    d: &mut Dispatcher,
    task: &Task,
    worktree: Option<&task_worker::TaskWorkspaces>,
    wu: Option<&task_core::WorkUnitRow>,
) -> Result<Option<crate::run_prepare::PreparedRun>, DispatchError> {
    let job = crate::run_prepare::RunInput {
        updated_at: task.updated_at,
        knowledge: d.run_knowledge_input(task)?,
        sites: worktree
            .map(|ws| crate::run_prepare::git_sites(task, ws))
            .unwrap_or_default(),
    };
    // Git を読む入力だけを worker に渡す。dir・memory の読みは従来の起動と同じ tick で足りる。
    if job.sites.is_empty()
        && !job
            .knowledge
            .mounts
            .iter()
            .any(|m| m.kind == task_core::MountKind::Repo)
    {
        return Ok(Some(crate::offtick_answers::OffTickJob::run(&job)));
    }
    let key = (task.id, wu.map(|wu| wu.id.clone()));
    let wait_here = super::clock::git_wait_here(d);
    match d
        .coord
        .processes_mut()
        .run_prepare()
        .take_or_start(&key, job, wait_here)
    {
        Some(Ok(answer)) => Ok(Some(answer)),
        Some(Err(error)) => {
            tracing::warn!(%error, task_id = %task.id, "run input read failed; deferred");
            Ok(None)
        }
        None => Ok(None),
    }
}

/// run 開始後の予算の前置きと、見つからない skill の記録。
pub(super) fn started_extras(
    d: &Dispatcher,
    task: &Task,
    run_id: &str,
    extras: &mut RunExtras,
) -> Result<(), DispatchError> {
    // ADR 2026-10-20-mlsys-main2-fixes D1-3: task 木に token 予算があれば、この run 以外の消費を前置きに
    // 途中の累積 usage を監視する（既に上限なら run は adapter を起こさずに `BudgetExhausted{Tokens}`）。
    extras.token_budget = token_budget::run_watch(d.store.as_ref(), task, Some(run_id))?;
    // ADR-0056 D3（Phase 79）: mount 名にあったが KB に見つからなかった skill を `status` の
    // 進行イベントで 1 行ずつ報告する（run は落とさない）。
    for name in &extras.missing_skills {
        d.store.append_event(
            task.id,
            &Event::worker_progress_with(
                run_id,
                format!("skill {name} not found"),
                task_core::ProgressFields::of(task_core::ProgressKind::Status),
            ),
        )?;
    }
    Ok(())
}
