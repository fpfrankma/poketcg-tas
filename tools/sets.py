"""sets.py <in.all> <out.all> [longest] [cut]: keep the movies of a set that are at most <longest> frames, without their last <cut> frames.

Movies of <cut> frames or fewer are dropped."""
import sys

import gb

longest = int(sys.argv[3]) if len(sys.argv) > 3 else 10**9
cut = int(sys.argv[4]) if len(sys.argv) > 4 else 0
movies = [m[:len(m) - cut] for m in gb.load_set(sys.argv[1]) if cut < len(m) <= longest]
gb.save_set(sys.argv[2], movies)
print(len(movies), "movies kept")
