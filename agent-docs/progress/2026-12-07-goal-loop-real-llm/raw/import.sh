#!/bin/sh
# 実 LLM の pilot の --out を raw/ に取り込む（unit real-eval、ADR 2026-12-07-goal-loop-real-llm-loop D4・D6 と付記 review-fix）。
# 使い方: sh raw/import.sh <--out の dir>（repo の根で実行）。作業 tree（trials/<trial>/repo）は out/ と file ごとの sha256（TREE.sha256）だけを写す。
# 試行は arm-map の arm で lh/（new）と lh-old/（old.passive）に分ける（negative.py の --lh-raw が読む形）。
set -eu
src=$1
dst=agent-docs/progress/2026-12-07-goal-loop-real-llm/raw
rm -rf "$dst/lh" "$dst/lh-old" "$dst/grade"
mkdir -p "$dst/grade"
cp "$src/pilot-budget.json" "$dst/"
cp "$src/grade/grades.jsonl" "$src/grade/summary.json" "$src/grade/pilot-gate.json" "$src/grade/pilot-facts.json" "$dst/grade/"
(cd "$src" && find . -type f | LC_ALL=C sort | sed 's|^\./||' | xargs -d '\n' sha256sum) > "$dst/MANIFEST.sha256"
for f in "$src"/arm-map/*.json; do
  t=$(basename "$f" .json)
  arm=$(python3 -I -c 'import json,sys;print(json.load(open(sys.argv[1]))["arm"])' "$f")
  case=$(python3 -I -c 'import json,sys;print(json.load(open(sys.argv[1]))["case"])' "$f")
  seed=$(python3 -I -c 'import json,sys;print(json.load(open(sys.argv[1]))["seed"])' "$f")
  case "$arm" in new) d="$dst/lh" ;; old.passive) d="$dst/lh-old" ;; *) echo "unknown arm $arm" >&2; exit 1 ;; esac
  mkdir -p "$d/ops" "$d/facts" "$d/arm-map" "$d/grade" "$d/trials/$t/repo"
  cp "$src/ops/$t.json" "$src/ops/$case-$arm-s$seed.log" "$d/ops/"
  cp "$src/facts/$t.json" "$d/facts/"
  cp "$src/arm-map/$t.json" "$d/arm-map/"
  grep -F "\"trial\":\"$t\"" "$src/grade/grades.jsonl" >> "$d/grade/grades.jsonl"
  if [ -d "$src/trials/$t/repo/out" ]; then cp -r "$src/trials/$t/repo/out" "$d/trials/$t/repo/"; fi
  (cd "$src/trials/$t/repo" && find . -type f | LC_ALL=C sort | sed 's|^\./||' | xargs -d '\n' sha256sum) > "$d/trials/$t/repo/TREE.sha256"
  if [ -d "$src/trials/$t/goal-grader" ]; then cp -r "$src/trials/$t/goal-grader" "$d/trials/$t/"; fi
done
