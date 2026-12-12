#!/bin/bash
# Item 378 rerun 4 (owner approved Rp 150,000): uc02..uc10, then uc01 (report p2), economy mode, router. Proxy cap Rp 140,000 in all
# (margin included), Rp 22,000 for one case from its start; no new case when Rp 118,000 are spent.
D=$HOME/.cache/graphrt-rounds/round-item378-rerun4; cd $D
R=1000000
wallet() { TOKEN=$(~/.config/graphrt-secrets/router-e2e-token.sh); curl -s --max-time 20 -H "Authorization: Bearer $TOKEN" https://api.graphrt.com/v1/wallet | python3 -c 'import json,sys;print(json.load(sys.stdin)["personal"]["available_micro"])'; }
W0=$(wallet); echo "$W0" > wallet-start.txt
echo uc02 > phase.txt; echo $((22000*R)) > cap.txt
PX_PORT=18375 PX_UPSTREAM=https://api.graphrt.com PX_LOG=$D/proxy.jsonl PX_W0=$W0 PX_CAP_MICRO=$((140000*R)) PX_CAP_FILE=$D/cap.txt \
  PX_MARGIN_MICRO=$((3000*R)) PX_MARGIN_BIG_MICRO=$((6000*R)) PX_TAG_FILE=$D/phase.txt \
  python3 -I $D/proxy.py > $D/proxy.log 2>&1 &
PXPID=$!; echo $PXPID > proxy.pid; sleep 1
for UC in uc02 uc03 uc04 uc05 uc06 uc07 uc08 uc09 uc10 uc01; do
  WC=$(wallet); SPENT=$(( (W0-WC)/R ))
  if [ "$SPENT" -ge 118000 ]; then echo "round near the cap (Rp $SPENT), stop before $UC" | tee -a round.log; break; fi
  echo $UC > phase.txt; echo $(( (SPENT+22000)*R )) > cap.txt
  echo "$WC" > wallet-before-$UC.txt
  ./run.sh $UC $((W0-140000*R)) $((WC-19000*R)) $((WC-20500*R))
  sleep 20; WA=$(wallet); echo "$WA" > wallet-after-$UC.txt
  CASE=$(( (WC-WA)/R )); echo "$UC spent Rp $CASE, round Rp $(( (W0-WA)/R ))" | tee -a round.log
done
kill $PXPID; echo done > round.end
