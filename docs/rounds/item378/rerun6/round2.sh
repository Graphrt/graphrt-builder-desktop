#!/bin/bash
# Item 378 rerun 6, retry of uc02 and uc07 (first try: router 429 provider_rate_limited at call 1, cost Rp 0). Same total cap Rp 140,000 from wallet-start.
D=$HOME/.cache/graphrt-rounds/round-item378-rerun6; cd $D
R=1000000; TOTAL=140000
wallet() { TOKEN=$(~/.config/graphrt-secrets/router-e2e-token.sh); curl -s --max-time 20 -H "Authorization: Bearer $TOKEN" https://api.graphrt.com/v1/wallet | python3 -c 'import json,sys;print(json.load(sys.stdin)["personal"]["available_micro"])'; }
W0=$(cat wallet-start.txt)
echo uc02-retry > phase.txt; echo $((TOTAL*R)) > cap.txt
PX_PORT=18375 PX_UPSTREAM=https://api.graphrt.com PX_LOG=$D/proxy.jsonl PX_W0=$W0 PX_CAP_MICRO=$((TOTAL*R)) PX_CAP_FILE=$D/cap.txt \
  PX_MARGIN_MICRO=$((3000*R)) PX_MARGIN_BIG_MICRO=$((6000*R)) PX_TAG_FILE=$D/phase.txt python3 -I $D/proxy.py > $D/proxy2.log 2>&1 &
PXPID=$!; echo $PXPID > proxy.pid; sleep 1
for UC in uc02 uc07; do
  WC=$(wallet); SPENT=$(( (W0-WC)/R ))
  if [ "$SPENT" -ge 118000 ]; then echo "near cap, stop before $UC" | tee -a round.log; break; fi
  echo $UC-retry > phase.txt; echo $(( (SPENT+22000)*R )) > cap.txt
  echo "$WC" > wallet-before-$UC.txt
  ./run.sh $UC $((W0-TOTAL*R)) $((WC-19000*R)) $((WC-20500*R))
  sleep 20; WA=$(wallet); echo "$WA" > wallet-after-$UC.txt
  echo "$UC retry spent Rp $(( (WC-WA)/R )), round Rp $(( (W0-WA)/R )), wallet Rp $((WA/R))" | tee -a round.log
done
kill $PXPID; echo done > round2.end
