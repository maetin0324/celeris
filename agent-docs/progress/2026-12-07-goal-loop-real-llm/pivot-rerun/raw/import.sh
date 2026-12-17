#!/bin/sh
# 実 LLM の C11 の再試行（決定 pivot-rerun）の --out を pivot-rerun/raw/ に取り込む（unit pivot-eval。手順は raw/import.sh と同じで dst だけ違う。unit real-eval、ADR 2026-12-07-goal-loop-real-llm-loop D4・D6 と付記 review-fix）。
# 使い方: sh raw/import.sh <--out の dir>（repo の根で実行）。作業 tree（trials/<trial>/repo）は out/ と file ごとの sha256（TREE.sha256）だけを写す。
# 試行は arm-map の arm で lh/（new）と lh-old/（old.passive）に分ける（negative.py の --lh-raw が読む形）。
# goal-grader の束の code の出典は、試行の作業 tree の写し（<--out>/trials/<trial>/repo/<path>）の sha256 が束の宣言と一致するものだけを
# trials/<trial>/goal-grader/<o>/sources/<出典の id> に写す（ADR 2026-12-09-goal-grader-source-copies D1、unit real-eval-b）。作業 tree の写しに
# .git が無いので commit の照合はしない（同 ADR D4）。raw の出典（試行の /tmp の file）は --out に無いので写さない。写せない出典は stderr に書く。
# pivot-eval: driver が既に sources/ に写した出典は上書きせず、sha256 が束の宣言と一致するかだけを stderr に書く（raw/import.sh は driver の写しの前の --out 向け）。
set -eu
src=$1
dst=agent-docs/progress/2026-12-07-goal-loop-real-llm/pivot-rerun/raw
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
  if [ -d "$src/trials/$t/goal-grader" ]; then
    cp -r "$src/trials/$t/goal-grader" "$d/trials/$t/"
    python3 -I - "$src/trials/$t/repo" "$d/trials/$t/goal-grader" scripts/dev/goal-loop-eval <<'PY'
import glob, hashlib, importlib.util, json, os, sys
repo, gg, lib = sys.argv[1:4]
sys.dont_write_bytecode = True
spec = importlib.util.spec_from_file_location("grader_input", os.path.join(lib, "grader_input.py"))
gi = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gi)
for b in sorted(glob.glob(os.path.join(gg, "*", "bundle.json"))):
    dest = os.path.join(os.path.dirname(b), "sources")
    for s in json.load(open(b, encoding="utf-8"))["sources"]:
        if s.get("kind") not in gi.EVIDENCE_KINDS:
            continue
        sid = s.get("id")
        why = None
        have = os.path.join(dest, sid) if isinstance(sid, str) and gi.ID.fullmatch(sid) and ".." not in sid.split("/") else None
        if have and os.path.isfile(have):  # driver が試行の終わりに写した出典（ADR 2026-12-09-goal-grader-source-copies）。上書きせず sha256 だけ照らす
            ok = hashlib.sha256(open(have, "rb").read()).hexdigest() == s.get("sha256")
            print(f"import.sh: driver copy {b} {sid}: {'sha256 ok' if ok else 'sha256 が束の宣言と違う'}", file=sys.stderr)
            continue
        if s["kind"] != "code":
            why = f"{s['kind']} の出典（{s.get('path')}）は --out に無い"
        elif not isinstance(sid, str) or not gi.ID.fullmatch(sid) or ".." in sid.split("/"):
            why = "出典の id の形が違う"
        else:
            src = os.path.join(repo, s["path"])
            data = open(src, "rb").read() if os.path.isfile(src) else None
            if data is None:
                why = f"作業 tree の写しに {s['path']} が無い"
            elif hashlib.sha256(data).hexdigest() != s["sha256"]:
                why = f"作業 tree の写しの {s['path']} の sha256 が束の宣言と違う"
        if why:
            print(f"import.sh: not copied {b} {sid}: {why}", file=sys.stderr)
            continue
        os.makedirs(os.path.dirname(os.path.join(dest, sid)), exist_ok=True)
        with open(os.path.join(dest, sid), "xb") as f:
            f.write(data)
PY
  fi
done
