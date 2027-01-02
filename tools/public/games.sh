#!/usr/bin/env bash
# games.sh KEY...: brings the games that another computer of this run builds for MOD to GAMES/in, see tools/workshop/games.py.
# Whatever goes wrong here only costs time: a computer that gets no game builds it itself.
# It asks seldom, because GitHub answers a whole repository a thousand times an hour.
wanted=("$@"); mkdir -p "$GAMES/in"
sleep "${FIRST:-130}"
more=0  # a sound play can take ten minutes, so later it asks less and less often
[[ " $* " == *" sound-"* ]] && turns=30 || turns=25
[ "$MOD" != pack ] || turns=80  # a game with every mod in it takes longer
for turn in $(seq $turns); do
  there=
  for page in 1 2 3; do  # each group leaves two of its own there, and one page holds a hundred
    some=$(gh api "repos/$GITHUB_REPOSITORY/actions/runs/$GITHUB_RUN_ID/artifacts?per_page=100&page=$page" --jq '.artifacts[] | "\(.name) \(.id)"') || break
    there+=$some$'\n'
    [ "$(wc -l <<< "$some")" -ge 100 ] || break
  done
  left=()
  for key in "${wanted[@]}"; do
    id=$(awk -v name="game-$MOD-$key" '$1 == name { print $2; exit }' <<< "$there")
    half=$GAMES/half-$key
    if [ -n "$id" ] && rm -rf "$half" && mkdir -p "$half" && timeout 60 gh api "repos/$GITHUB_REPOSITORY/actions/artifacts/$id/zip" > "$half.zip" &&
       unzip -p "$half.zip" | tar --zstd -xf - -C "$half" && mv "$half/$key" "$GAMES/in/$key"; then
      echo "$(date +%T) got the game for $key"
    else
      left+=("$key")
    fi
    rm -rf "$half" "$half.zip"
  done
  wanted=("${left[@]}"); [ ${#wanted[@]} -gt 0 ] || exit 0
  [ "$turn" -lt 8 ] || [ "$turns" -eq 25 ] || more=$((more + 5))
  sleep $((${AGAIN:-15} + more))
done
