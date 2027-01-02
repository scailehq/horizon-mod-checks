#!/usr/bin/env bash
# What one of GitHub's computers does with its group: it plays, and puts in RUNNER_TEMP/part what the last job needs. See checks.yml.
set -e
mkdir -p "$TWIN_RECORDED"; touch "$RUNNER_TEMP/begin"
export BUILDS=$PWD/builds CHECKS_SAVED=$RUNNER_TEMP/saved
printf '%s' "$PIECES" > "$RUNNER_TEMP/pieces.json"
# The whole pack: every mod in one game, see tools/pack/apart.py
if [ "$MOD" = pack ]; then
  mkdir -p "$RUNNER_TEMP/part" "$RUNNER_TEMP/recorded"
  exec python3 tools/pack/apart.py play "$RUNNER_TEMP/pieces.json" "$RUNNER_TEMP/part"
fi
code=0
lscpu | grep 'Model name' > "$RUNNER_TEMP/busy" || true  # GitHub has several kinds, and some things only show on one
vmstat -t 10 >> "$RUNNER_TEMP/busy" & busy=$!
python3 tools/workshop/checks.py "$MOD" --pieces "$RUNNER_TEMP/pieces.json" || code=$?
kill "$busy"
# Where the time went: which server waited and played when, and how busy the computer was
echo "::group::What the computer did"; sort "/tmp/twin-room-$(id -u)/timeline" 2>/dev/null || true; cat "$RUNNER_TEMP/busy"; echo "::endgroup::"
# Which situations noticed each planted mistake, to compare one run with another
python3 -c 'import json, sys; [print("noticed", json.dumps([b["name"], b["took"], sorted(b["noticed"])])) for f in sys.argv[1:] for b in json.load(open(f))]' $(ls "$HZ"/checks/*/"$MOD"/mistakes-*/breaks.json 2>/dev/null) || true
df -h /
cat "$HZ"/checks/*/setup.log || true
mkdir -p "$RUNNER_TEMP/part"
cp "$HZ"/checks/*/"$MOD"/report.json "$RUNNER_TEMP/part/"
cp "$HZ"/checks/*/"$MOD"/speed/speed.json "$HZ"/checks/*/"$MOD"/hour/hour.json "$RUNNER_TEMP/part/" 2>/dev/null || true
python3 tools/public/answers.py gather "$HZ"/checks/*/"$MOD" "$RUNNER_TEMP/part/answers.json"
python3 tools/workshop/split.py "$MOD" --learn "$HZ"/checks/*/"$MOD" && cp "tools/workshop/times/$MOD.json" "$RUNNER_TEMP/part/times.json" && cp "tools/workshop/times/ours/$MOD.json" "$RUNNER_TEMP/part/ours.json" && cp "tools/workshop/times/alone/$MOD.json" "$RUNNER_TEMP/part/alone.json"
mkdir "$RUNNER_TEMP/recorded"; find "$TWIN_RECORDED" -name used -newer "$RUNNER_TEMP/begin" -printf '%h\0' | xargs -0 -r cp -rt "$RUNNER_TEMP/recorded"
# What was different is easier to understand with the log beside it
python3 -c 'import json, sys; [print(c["check"]) for c in json.load(open(sys.argv[1]))["checks"] if c["status"] in ("FAIL", "NOT TESTED")]' "$RUNNER_TEMP/part/report.json" |
  while read -r check; do echo "::group::The end of $check.log"; tail -c 15000 "$HZ"/checks/*/"$MOD/$check.log" 2>/dev/null || true; echo "::endgroup::"; done
# 1 and 2 are answers of the checks (FAIL, NOT TESTED), which the last job reads
[ "$code" -le 2 ]
