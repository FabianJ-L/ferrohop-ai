"""Shows how well a network plays level files it may never have seen.

    python -m ferrohop_ai.evaluate runs/x/nets/last.pt levels/*.txt
"""

import argparse
from pathlib import Path

import torch

from . import core
from .model import load
from .play import play


def main():
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("net", type=Path)
    p.add_argument("levels", type=Path, nargs="+")
    p.add_argument("--tries", type=int, default=0, help="also play so many times with some chance")
    p.add_argument("--device", default="cuda" if torch.cuda.is_available() else "cpu")
    args = p.parse_args()
    net, _ = load(args.net, args.device)
    levels = [core.read_level(str(f)) for f in args.levels]
    once = play(net, levels, device=args.device)
    many = play(net, levels, args.tries, False, device=args.device) if args.tries else []
    for i, (file, a) in enumerate(zip(args.levels, once)):
        text = f"{file.stem:>12}  {'█' * int(a.progress * 30):<30} {a.progress:6.1%}"
        if many:
            own = many[i * args.tries : (i + 1) * args.tries]
            text += f"   best {max(x.progress for x in own):6.1%}"
            text += f"   beaten {sum(x.finished for x in own)}/{args.tries}"
        print(text + ("   BEATEN" if a.finished else ""))
    print(f"{'average':>12}  {sum(a.progress for a in once) / len(once):.1%}, "
          f"{sum(a.finished for a in once)} of {len(once)} beaten")


if __name__ == "__main__":
    main()
