#!/bin/bash
# Item 378 rerun 8 (owner: balance Rp 149,971, total limit Rp 140,000): uc01 (report p2), then uc02..uc10, economy mode, router.
# Proxy cap Rp 140,000 in all (margin included), Rp 22,000 (uc01 Rp 25,000) for one case from its start; no new case when Rp 118,000 are spent.
D=$HOME/.cache/graphrt-rounds/round-item378-rerun8; cd $D
R=1000000
TOTAL=140000
wallet() { TOKEN=$(~/.config/graphrt-secrets/router-e2e-token.sh); curl -s --max-time 20 -H "Authorization: Bearer $TOKEN" https://api.graphrt.com/v1/wallet | python3 -c 'import json,sys;print(json.load(sys.stdin)["personal"]["available_micro"])'; }
W0=$(wallet); echo "$W0" > wallet-start.txt
echo uc09 > phase.txt; echo $((22000*R)) > cap.txt
PX_PORT=18377 PX_UPSTREAM=https://api.graphrt.com PX_LOG=$D/proxy.jsonl PX_W0=$W0 PX_CAP_MICRO=$((TOTAL*R)) PX_CAP_FILE=$D/cap.txt \
  PX_MARGIN_MICRO=$((3000*R)) PX_MARGIN_BIG_MICRO=$((6000*R)) PX_TAG_FILE=$D/phase.txt \
  python3 -I $D/proxy.py > $D/proxy.log 2>&1 &
PXPID=$!; echo $PXPID > proxy.pid; sleep 1
for UC in uc09 uc02 uc03 uc08 uc07 uc04 uc05 uc10 uc06 uc01; do
  WC=$(wallet); SPENT=$(( (W0-WC)/R ))
  if [ "$SPENT" -ge 118000 ]; then echo "round near the cap (Rp $SPENT), stop before $UC" | tee -a round.log; break; fi
  PERCASE=22000; [ $UC = uc01 ] && PERCASE=25000
  CAPC=$(( SPENT+PERCASE )); [ $CAPC -gt $TOTAL ] && CAPC=$TOTAL
  echo $UC > phase.txt; echo $((CAPC*R)) > cap.txt
  echo "$WC" > wallet-before-$UC.txt
  ./run.sh $UC $((W0-TOTAL*R)) $((WC-(PERCASE-3000)*R)) $((WC-(PERCASE-1500)*R))
  sleep 20; WA=$(wallet); echo "$WA" > wallet-after-$UC.txt
  CASE=$(( (WC-WA)/R )); echo "$UC spent Rp $CASE, round Rp $(( (W0-WA)/R )), wallet Rp $((WA/R))" | tee -a round.log
done
kill $PXPID; echo done > round.end
