---
title: tick の中の同期の git が NFS で止まると heartbeat・handoff・dispatch が止まるのを直す
tasks: [01M9R6N4KZH4GBNCC9F5RAY3WN]
status: running
updated: 2026-12-13
---
# tick の中の同期の git が NFS で止まると heartbeat・handoff・dispatch が止まるのを直す

## 止まった git 呼び出しの呼び出し元
詳細と根拠は [trace.md](2026-12-13-tick-git-nfs-stall/trace.md)。

- 本番の log では、heartbeat が止まった間の tick は 201.8 s と 131.7 s。そのうち 176.0 s と 126.0 s が `dispatch_ready.workspaces.worktree_base`（`delivery::tick` はこの計時に含まれない）。
- 経路は `Dispatcher::tick` → `dispatch_ready` → `dispatch_one` → `task_workspaces_for` → `worktree_base`（`crates/task-dispatch/src/dispatcher/workspaces.rs:518-524`）→ `resolve_base`（`crates/task-worker/src/local_worktree.rs:388-415`）。tick の thread で同期に走り、git に時間の上限が無い。
- 観測した `merge-base --is-ancestor` は `local_worktree.rs:400-403` の形と一致する。第 1 が main の HEAD、第 2 が current release の sha。`delivery.rs` の候補は合わない。
- `stranded.rs:135` の `release_contains` も同じ command line になるが、spawn_blocking の上なので tick を塞がない。観測した process がどちらのものかは未確認。
- tick の中のほかの同期の git（dispatcher と配送）の一覧は trace.md の (d)。

## 未解決
- 計画の `claim`・`repro`・`offtick` は配送の pass が対象で、今回止まった `resolve_base` を含まない。対象を広げる必要がある。
- 同時刻に D だった別の `git merge-base` の呼び出し元、NFS で D の git が SIGKILL で終了するかは未確認。

## 提案
