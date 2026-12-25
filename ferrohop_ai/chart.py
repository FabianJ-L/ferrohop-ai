"""Draws how a run went, as a picture or as an animation for a video.

    python -m ferrohop_ai.chart runs/x chart.png
    python -m ferrohop_ai.chart runs/x chart.mp4 --seconds 12
"""

import argparse
import csv
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt
from matplotlib.animation import FFMpegWriter, FuncAnimation

COLORS = ["#7dff00", "#ffd933", "#ff9a3c", "#ff5a5a"]


def main():
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("run", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--seconds", type=float, default=12)
    args = p.parse_args()
    with open(args.run / "metrics.csv") as f:
        rows = [{k: float(v) for k, v in row.items()} for row in csv.DictReader(f)]
    names = [k for k in rows[0] if k.startswith("test_")]
    lines = [(k, f"new levels, difficulty {float(k[5:]):.0%}") for k in names]
    lines = lines or [("success", "beaten attempts"), ("progress", "average progress")]

    plt.rcParams.update({"font.size": 20, "text.color": "white", "axes.labelcolor": "white",
                         "xtick.color": "#aab4cc", "ytick.color": "#aab4cc"})
    figure, axes = plt.subplots(figsize=(19.2, 10.8), dpi=100, facecolor="#0d1226")
    axes.set_facecolor("#0d1226")
    axes.set_xlim(0, rows[-1]["minutes"])
    axes.set_ylim(0, 102)
    axes.set_xlabel("minutes of training")
    axes.set_ylabel("%")
    axes.grid(color="#26304f")
    axes.spines[:].set_visible(False)
    axes.set_title("Share of levels beaten that it has never seen" if names else "Learning one level",
                   loc="left", pad=24)
    minutes = [r["minutes"] for r in rows]
    drawn = [axes.plot([], [], lw=5, color=c, label=text)[0]
             for (_, text), c in zip(lines, COLORS)]
    axes.legend(loc="lower right", facecolor="#161d38", edgecolor="none")

    def show(part):
        n = max(int(part * len(rows)), 1)
        for (key, _), line in zip(lines, drawn):
            line.set_data(minutes[:n], [r[key] * 100 for r in rows[:n]])
        return drawn

    if args.out.suffix == ".png":
        show(1.0)
        figure.savefig(args.out)
        return
    frames = int(args.seconds * 60)
    movie = FuncAnimation(figure, lambda i: show(min((i + 1) / (frames * 0.9), 1.0)), frames, blit=True)
    movie.save(args.out, writer=FFMpegWriter(fps=60, codec="libx264", extra_args=["-crf", "17"]))


if __name__ == "__main__":
    main()
