#!/usr/bin/env bash
# find.sh [first seed] [last seed]: the whole search, from the published 2020 movie to one of at most LIMIT frames. 100 seeds by default.
# The default is one frame less than the movie in this repository; LIMIT=10581 looks for one of the same length.
# Run it in Git Bash from the project root after tools/setup.py and `cargo build --release` in search/. One seed took 20 to 40 minutes on
# a 16-thread PC. The opening is searched once and kept: delete work/open.mov.all after changing the search program.
set -eo pipefail
X=${X:-search/target/release/tcgsearch.exe}; P=${P:-python}
LIMIT=${LIMIT:-10580}
export PHASE=1 LIST=1
FIRST=${1:-1}; LAST=${2:-$((FIRST + 99))}
if [ "$FIRST" -gt "$LAST" ]; then echo "no seeds from $FIRST to $LAST"; exit 1; fi
# Windows' own bash (WSL) does not hand these settings on to a Windows program
if grep -qi microsoft /proc/version 2>/dev/null; then echo "run this in Git Bash, not in WSL"; exit 1; fi

# the 2020 movie has to work in this program first, or every seed would find nothing
if ! $X phase record | grep "credits true"; then echo "the 2020 movie does not reach the credits here: run tools/setup.py again"; exit 1; fi

# play the movies named in a log from power-on, with the other program
confirm() { grep CREDITS "$1" | sed 's/.*: \(.*\.mov\).*/\1/' | tr '\n' '\0' | xargs -0 $P tools/check.py; }

# a set without movies is just its count, four bytes
empty() { [ "$(wc -c < "$1")" -le 4 ]; }

# the opening: title, name and the walk to the first duel
{ [ -s work/open.mov.all ] && ! empty work/open.mov.all; } || SALT=1 MULTI=12 EXTRA=2 SLOT=3 $X race 500 3780 100 4 work/open.mov > work/open.log
if empty work/open.mov.all; then echo "the opening found nothing, see work/open.log"; exit 1; fi

for s in $(seq "$FIRST" "$LAST"); do
  N=work/r$s; export SALT=$s
  # many small races per stage instead of one big one, so that the runs stay different from each other
  MULTI=20 STARTS=8  EXTRA=2 SLOT=3  START=work/open.mov.all             $X race 3780 7390  100 5 ${N}t.mov > ${N}t.log   # practice duel
  if empty ${N}t.mov.all; then echo "seed $s: nothing (practice duel)"; continue; fi
  MULTI=20 STARTS=10 EXTRA=2 SLOT=3  SETT=1 START=${N}t.mov.all          $X race 7390 9900  100 6 ${N}a.mov > ${N}a.log   # talk
  if empty ${N}a.mov.all; then echo "seed $s: nothing (talk)"; continue; fi
  MULTI=40 STARTS=20 EXTRA=2 SLOT=10 SETT=1 EDIT=1 CARDS=1 SURPLUS=2 START=${N}a.mov.all $X race 9900 10371 300 5 ${N}h.mov > ${N}h.log   # deck, final deal
  $P tools/sets.py ${N}h.mov.all ${N}s.all 10370
  # every distinct arrival at the deal (same cards, another frame or timer position): race the ending and fire the glitch
  JITTER=10575 SLOT=8 EXTRA=2 $X enders ${N}s.all 120 4 $LIMIT ${N}k_ > ${N}k.txt
  if grep CREDITS ${N}k.txt; then confirm ${N}k.txt; echo "seed $s: done"; exit; fi
  # near misses: push the timer into the window with harmless buttons
  if [ -s ${N}k_.all ]; then
    $P tools/sets.py ${N}k_.all ${N}n.all 99999 8   # without the 8 closing presses, which tune adds itself
    LIMIT=$LIMIT FROM=10371 CAP=300 $X tune ${N}n.all 60 4 ${N}w_ | tee ${N}w.txt
    # the lines name the movies written by this run; older ones may still lie around in work/
    if grep CREDITS ${N}w.txt; then confirm ${N}w.txt; echo "seed $s: done"; exit; fi
  fi
  echo "seed $s: nothing"
done
