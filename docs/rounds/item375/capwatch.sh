#!/bin/bash
# the proxy's margin for an unpinned call is Rp 12,000: a per-case cap of Rp 20,000 refused chat calls at Rp 8,238 (uc02).
# Per case cap Rp 28,000 from the case's start (the round's own cap of Rp 150,000 stays in the proxy).
D=$HOME/.cache/graphrt-rounds/round-item375-usecases; cd $D; W0=$(cat wallet-start.txt)
while [ ! -f round.end ]; do
  UC=$(cat phase.txt); if [ -f wallet-before-$UC.txt ]; then WC=$(cat wallet-before-$UC.txt); echo $(( (W0-WC)/1000000*1000000 + 28000*1000000 )) > cap.txt; fi
  sleep 5
done
