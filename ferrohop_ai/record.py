"""Lets saved networks play and makes videos of it with ferrohop.

    python -m ferrohop_ai.record runs/x/nets/last.pt level.txt out.mp4 --vision
    python -m ferrohop_ai.record runs/x/nets/0050.pt level.txt out.mp4 --ghosts 100
    python -m ferrohop_ai.record runs/x level.txt folder --history 8
"""

import argparse
import os
import subprocess
import tempfile
from pathlib import Path

import numpy as np

from . import core
from .model import load
from .play import play

FERROHOP = os.environ.get(
    "FERROHOP", str(Path(__file__).parents[2] / "ferrohop/target/release/ferrohop")
)


def script(attempts, title, notes, bar, vision=False, song=None, sure=None):
    """The text that `ferrohop film-tries` reads."""
    lines = [f"#title {title}"] + [f"#note {note}" for note in notes]
    if bar:
        lines.append(f"#bar {bar[0]:.4f} {bar[1]}")
    if vision:
        lines.append("#vision")
    if song:
        lines.append(f"#song {song}")
    for i, a in enumerate(attempts):
        runs = " ".join(map(str, a.runs))
        if sure is not None:
            digits = np.clip(sure[: sum(a.runs), i] * 9.99, 0, 9).astype(int)
            runs += "\t" + "".join(map(str, digits))
        lines.append(runs)
    return "\n".join(lines) + "\n"


def film(net_file, level_file, video, ghosts=0, vision=False, title=None, song=None, total=None):
    net, info = load(net_file)
    level = core.read_level(str(level_file))
    if ghosts:
        # With some chance in every decision, the way it plays during training.
        attempts, sure = play(net, [level], tries=ghosts, greedy=False, limit=60 * 200), None
    else:
        attempts, sure = play(net, [level], sure=True, limit=60 * 200)
    attempts = [a for a in attempts if a is not None]
    best = max(a.progress for a in attempts)
    notes = [
        f"{info['attempts']:,} attempts so far",
        f"{info['minutes']:.0f} min of training" if info["minutes"] >= 1
        else f"{info['minutes'] * 60:.0f} s of training",
    ]
    bar = (info["decisions"] / total, "Training") if total else None
    text = script(attempts, title or "Neural network", notes, bar, vision, song, sure)
    Path(video).parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile("w", suffix=".tries") as f:
        f.write(text)
        f.flush()
        subprocess.run([FERROHOP, "film-tries", str(level_file), f.name, str(video)], check=True)
    return best


def last_decisions(run):
    return load(run / "nets/last.pt", "cpu")[1]["decisions"]


def main():
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("net", type=Path, help="a saved network, or a whole run with --history")
    p.add_argument("level", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--ghosts", type=int, default=0, help="many attempts at the same time")
    p.add_argument("--vision", action="store_true", help="show what the network sees")
    p.add_argument("--history", type=int, help="one video for each of so many stages")
    p.add_argument("--title")
    p.add_argument("--song")
    args = p.parse_args()
    more = {"ghosts": args.ghosts, "vision": args.vision, "title": args.title, "song": args.song}
    run = args.net if args.history else args.net.parent.parent
    total = last_decisions(run) if (run / "nets/last.pt").exists() else None
    if not args.history:
        film(args.net, args.level, args.out, total=total, **more)
        return
    nets = sorted(f for f in (run / "nets").glob("*.pt") if f.stem.isdigit())
    # Closer together in the beginning, when it learns the most.
    picks = np.unique((np.linspace(0, 1, args.history) ** 1.5 * (len(nets) - 1)).round().astype(int))
    for i, pick in enumerate(picks):
        film(nets[pick], args.level, args.out / f"{i:02d}.mp4", total=total, **more)


if __name__ == "__main__":
    main()
