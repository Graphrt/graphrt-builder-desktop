#!/bin/bash
# Item 375: each use case uc02..uc10 once, economy mode, through the router; the proxy refuses calls past the round cap
# (Rp 150,000 in all) and past Rp 20,000 for one case; the loop stops after a case that cost more than Rp 15,000.
D=$HOME/.cache/graphrt-rounds/round-item375-usecases; cd $D
R=1000000
wallet() { TOKEN=$(~/.config/graphrt-secrets/router-e2e-token.sh); curl -s --max-time 20 -H "Authorization: Bearer $TOKEN" https://api.graphrt.com/v1/wallet | python3 -c 'import json,sys;print(json.load(sys.stdin)["personal"]["available_micro"])'; }
W0=$(wallet); echo "$W0" > wallet-start.txt
echo uc02 > phase.txt; echo $((20000*R)) > cap.txt
PX_PORT=18375 PX_UPSTREAM=https://api.graphrt.com PX_LOG=$D/proxy.jsonl PX_W0=$W0 PX_CAP_MICRO=$((150000*R)) PX_CAP_FILE=$D/cap.txt \
  PX_MARGIN_MICRO=$((4000*R)) PX_MARGIN_BIG_MICRO=$((12000*R)) PX_TAG_FILE=$D/phase.txt \
  python3 -I $D/proxy.py > $D/proxy.log 2>&1 &
PXPID=$!; echo $PXPID > proxy.pid; sleep 1
for UC in uc02 uc03 uc04 uc05 uc06 uc07 uc08 uc09 uc10; do
  WC=$(wallet); SPENT=$(( (W0-WC)/R ))
  if [ "$SPENT" -ge 130000 ]; then echo "round near the cap (Rp $SPENT), stop before $UC" | tee -a round.log; break; fi
  echo $UC > phase.txt; echo $(( (SPENT+20000)*R )) > cap.txt
  echo "$WC" > wallet-before-$UC.txt
  ./run.sh $UC $((W0-146000*R)) $((WC-17000*R)) $((WC-18500*R))
  sleep 20; WA=$(wallet); echo "$WA" > wallet-after-$UC.txt
  CASE=$(( (WC-WA)/R )); echo "$UC spent Rp $CASE, round Rp $(( (W0-WA)/R ))" | tee -a round.log
  if [ "$CASE" -gt 15000 ]; then echo "$UC above Rp 15,000: stop and report" | tee -a round.log; echo "$UC" > stopped-at.txt; break; fi
done
kill $PXPID; echo done > round.end
