# ferrohop-ai

**A neural network learns to play [ferrohop](https://github.com/FabianJ-L/ferrohop)**,
a rhythm platformer engine in Rust, by trial and error. It trains on random
levels and is then tested on levels it has never seen.

> Unofficial fan project. Not affiliated with, endorsed or sponsored by RobTop
> Games. The network plays ferrohop, not the original game. This repository
> contains no game files and no levels by other people. Please do not add any.

## How it works

- **What it sees:** a coarse picture of the next 13 blocks (solid, deadly, orbs
  and pads by strength, gravity, portal) and 21 numbers about itself, such as its speed and mode.
  No pixels, no level number and no position in the level, so that it has to
  react instead of learning a level by heart.
- **What it does:** hold or release the button, 60 times per second.
- **How it learns:** PPO. Staying alive gives a small reward, crashing costs a
  lot. 2048 games run at the same time.
- **Levels:** built at random from our own patterns. A search bot checks that
  each one can be beaten. They get harder as the network gets better.
- **Test:** random levels from another seed that are never trained with, and
  level files of your own.

## Use it

You need [Rust](https://rustup.rs), [uv](https://docs.astral.sh/uv/) and, to train
in reasonable time, an NVIDIA GPU.

```sh
uv venv --python 3.13 && uv pip install maturin matplotlib numpy torch
.venv/bin/maturin develop --release

# Train. Shows a progress bar and writes everything to runs/first
.venv/bin/python -m ferrohop_ai.train runs/first --decisions 400

# How well does it play these levels?
.venv/bin/python -m ferrohop_ai.evaluate runs/first/nets/last.pt my-level.gmd
```

## Watch it learn

Every run keeps its settings, numbers (`metrics.csv`), milestones (`diary.md`)
and networks from many stages. The game always does the same for the same
inputs, so videos can be made at any time later. This needs `ffmpeg` and
ferrohop from its branch `vision-film`; set `FERROHOP` to the program.

```sh
# One attempt, with what the network sees
.venv/bin/python -m ferrohop_ai.record runs/first/nets/last.pt level.txt out.mp4 --vision
# 100 attempts at once
.venv/bin/python -m ferrohop_ai.record runs/first/nets/0050.pt level.txt out.mp4 --ghosts 100
# The same level at 8 stages of the training
.venv/bin/python -m ferrohop_ai.record runs/first level.txt folder --history 8 --ghosts 100
# Learning curve, as a picture or a video
.venv/bin/python -m ferrohop_ai.chart runs/first chart.mp4
```

Videos that show graphics or music of the original game are not covered by the
license of this project.

Written with the help of AI (Claude). License: [MIT](LICENSE).
