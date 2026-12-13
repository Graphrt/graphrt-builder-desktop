#!/bin/bash
# Item 378 rerun 5 (owner: only changed use cases, remaining router-e2e balance ~Rp 43,000): uc04 uc08 uc02 uc03 uc10 uc07,
# economy mode, router. Proxy total cap Rp 40,000 (margin included, leaves >= Rp 3,000), Rp 16,000 per case from its start;
# no new case when wallet < Rp 19,000 (a case must end with >= Rp 3,000 left).
D=$HOME/.cache/graphrt-rounds/round-item378-rerun5; cd $D
R=1000000
wallet() { TOKEN=$(~/.config/graphrt-secrets/router-e2e-token.sh); curl -s --max-time 20 -H "Authorization: Bearer $TOKEN" https://api.graphrt.com/v1/wallet | python3 -c 'import json,sys;print(json.load(sys.stdin)["personal"]["available_micro"])'; }
W0=$(wallet); echo "$W0" > wallet-start.txt
TOTAL=40000
echo uc04 > phase.txt; echo $((16000*R)) > cap.txt
PX_PORT=18375 PX_UPSTREAM=https://api.graphrt.com PX_LOG=$D/proxy.jsonl PX_W0=$W0 PX_CAP_MICRO=$((TOTAL*R)) PX_CAP_FILE=$D/cap.txt \
  PX_MARGIN_MICRO=$((3000*R)) PX_MARGIN_BIG_MICRO=$((6000*R)) PX_TAG_FILE=$D/phase.txt \
  python3 -I $D/proxy.py > $D/proxy.log 2>&1 &
PXPID=$!; echo $PXPID > proxy.pid; sleep 1
for UC in uc04 uc08 uc02 uc03 uc10 uc07; do
  WC=$(wallet); SPENT=$(( (W0-WC)/R ))
  if [ "$WC" -lt $((19000*R)) ]; then echo "wallet Rp $((WC/R)) under Rp 19,000, stop before $UC" | tee -a round.log; break; fi
  CAPC=$(( SPENT+16000 )); [ $CAPC -gt $TOTAL ] && CAPC=$TOTAL
  echo $UC > phase.txt; echo $((CAPC*R)) > cap.txt
  echo "$WC" > wallet-before-$UC.txt
  ./run.sh $UC $((W0-TOTAL*R)) $((WC-14000*R)) $((WC-15500*R))
  sleep 20; WA=$(wallet); echo "$WA" > wallet-after-$UC.txt
  CASE=$(( (WC-WA)/R )); echo "$UC spent Rp $CASE, round Rp $(( (W0-WA)/R )), wallet Rp $((WA/R))" | tee -a round.log
done
kill $PXPID; echo done > round.end
