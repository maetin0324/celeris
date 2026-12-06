// goal-loop の負の試験（ADR 2026-12-05-goal-loop-eval-harness D1・D3）の最小の runner。
// 標準入力の ProjectSnapshot 1 件を TS の決定器に渡し、proposal を 1 行の JSON で標準出力に書く。
// 状態を持たない。Rust の記録（mark_milestone を Roadmap に書く）は呼び出し側（negative.py）が snapshot に足す。
// 使い方: node scripts/dev/goal-loop-eval/negative/run_decide.ts < snapshot.json
import { readFileSync } from "node:fs";
import { decide, parseInput } from "../../../../control-ts/src/domains/project_controller.ts";

const snapshot: unknown = JSON.parse(readFileSync(0, "utf8"));
process.stdout.write(JSON.stringify(decide(parseInput(snapshot))) + "\n");
