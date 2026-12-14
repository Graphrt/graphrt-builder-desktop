#!/bin/bash
# Item 378 rerun 10 (hard limit Rp 60,000 = the grant): uc08 uc03 uc07 uc04, economy mode, router.
D=/home/bima-pangestu/.cache/graphrt-rounds/round-item378-rerun10; cd $D
R=1000000
TOTAL=57000
wallet() { TOKEN=$(~/.config/graphrt-secrets/router-e2e-token.sh); curl -s --max-time 20 -H "Authorization: Bearer $TOKEN" https://api.graphrt.com/v1/wallet | python3 -c 'import json,sys;print(json.load(sys.stdin)["personal"]["available_micro"])'; }
W0=$(wallet); echo "$W0" > wallet-start.txt
echo uc08 > phase.txt; echo $((22000*R)) > cap.txt
PX_PORT=18378 PX_UPSTREAM=https://api.graphrt.com PX_LOG=$D/proxy.jsonl PX_W0=$W0 PX_CAP_MICRO=$((TOTAL*R)) PX_CAP_FILE=$D/cap.txt \
  PX_MARGIN_MICRO=$((3000*R)) PX_MARGIN_BIG_MICRO=$((6000*R)) PX_TAG_FILE=$D/phase.txt \
  python3 -I $D/proxy.py > $D/proxy.log 2>&1 &
PXPID=$!; echo $PXPID > proxy.pid; sleep 1
for UC in uc08 uc03 uc07 uc04; do
  WC=$(wallet); SPENT=$(( (W0-WC)/R ))
  if [ "$SPENT" -ge 37000 ]; then echo "round near the cap (Rp $SPENT), stop before $UC" | tee -a round.log; break; fi
  PERCASE=22000
  CAPC=$(( SPENT+PERCASE )); [ $CAPC -gt $TOTAL ] && CAPC=$TOTAL
  echo $UC > phase.txt; echo $((CAPC*R)) > cap.txt
  echo "$WC" > wallet-before-$UC.txt
  ./run.sh $UC $((W0-TOTAL*R)) $((WC-(PERCASE-3000)*R)) $((WC-(PERCASE-1500)*R))
  sleep 20; WA=$(wallet); echo "$WA" > wallet-after-$UC.txt
  CASE=$(( (WC-WA)/R )); echo "$UC spent Rp $CASE, round Rp $(( (W0-WA)/R )), wallet Rp $((WA/R))" | tee -a round.log
done
kill $PXPID; echo done > round.end
