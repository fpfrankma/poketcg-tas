#!/usr/bin/env bash
# find.sh [first seed] [last seed]: the whole search, from the published movie to a faster one.
# Run it from the project root after tools/setup.py and `cargo build --release` in search/. One seed took 20 to 40 minutes on a 16-thread PC.
set -e
X=${X:-search/target/release/tcgsearch.exe}; P=${P:-python}
export PHASE=1 LIST=1

# the opening: title, name and the walk to the first duel
[ -s work/open.mov.all ] || SALT=1 MULTI=12 EXTRA=2 SLOT=3 $X race 500 3780 100 4 work/open.mov > work/open.log

for s in $(seq "${1:-1}" "${2:-100}"); do
  N=work/r$s; export SALT=$s
  # many small races per stage instead of one big one, so that the runs stay different from each other
  MULTI=20 STARTS=8  EXTRA=2 SLOT=3  START=work/open.mov.all             $X race 3780 7390  100 5 ${N}t.mov > ${N}t.log   # practice duel
  MULTI=20 STARTS=10 EXTRA=2 SLOT=3  SETT=1 START=${N}t.mov.all          $X race 7390 9900  100 6 ${N}a.mov > ${N}a.log   # talk
  MULTI=40 STARTS=20 EXTRA=2 SLOT=10 SETT=1 EDIT=1 CARDS=1 SURPLUS=2 START=${N}a.mov.all $X race 9900 10371 300 5 ${N}h.mov > ${N}h.log   # deck, final deal
  $P tools/sets.py ${N}h.mov.all ${N}s.all 10370
  # every distinct deal: race the ending and fire the glitch
  JITTER=10575 SLOT=8 EXTRA=2 $X enders ${N}s.all 120 4 10581 ${N}k_ > ${N}k.txt
  if grep CREDITS ${N}k.txt; then echo "seed $s: done, see ${N}k_*.mov"; exit; fi
  # near misses: push the timer into the window with harmless buttons
  if [ -s ${N}k_.all ]; then
    $P tools/sets.py ${N}k_.all ${N}n.all 99999 8   # without the 8 closing presses, which tune adds itself
    LIMIT=10581 FROM=10371 CAP=300 $X tune ${N}n.all 60 4 ${N}w_ | tee ${N}w.txt
    if ls ${N}w_*.mov > /dev/null 2>&1; then echo "seed $s: done, see ${N}w_*.mov"; exit; fi
  fi
  echo "seed $s: nothing"
done
