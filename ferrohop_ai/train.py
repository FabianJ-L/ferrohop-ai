"""Trains a network with PPO and writes down everything on the way.

    python -m ferrohop_ai.train runs/first --one-level demo.txt
    python -m ferrohop_ai.train runs/general --modes csbuw --decisions 1500
"""

import argparse
import csv
import json
import shutil
import subprocess
import time
from collections import deque
from datetime import datetime
from pathlib import Path

import numpy as np
import torch
from torch.nn import functional as F

from . import core
from .model import Net, load, save
from .play import Senses, play, summary

TEST_SEED = 1 << 50
TEST_HARD = [0.2, 0.5, 0.8, 1.0]


def arguments():
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("run", type=Path)
    p.add_argument("--one-level", type=Path, help="learn only this level")
    p.add_argument("--fine-tune", type=Path, nargs="+", help="learn these level files")
    p.add_argument("--start", type=Path, help="continue with this network")
    p.add_argument("--net", choices=["conv", "mlp"], default="conv")
    p.add_argument("--modes", default="csbuw")
    p.add_argument("--hard", type=float, default=0.0, help="difficulty at the start")
    p.add_argument("--decisions", type=float, default=300, help="length in millions")
    p.add_argument("--players", type=int, default=2048)
    p.add_argument("--length", type=int, default=64, help="decisions between updates")
    p.add_argument("--batch", type=int, default=8192)
    p.add_argument("--epochs", type=int, default=2)
    p.add_argument("--rate", type=float, default=5e-4)
    p.add_argument("--entropy", type=float, default=0.004)
    p.add_argument("--gamma", type=float, default=0.99)
    p.add_argument("--reach", type=float, default=0.95,
                   help="how far consequences are passed back, below 1")
    p.add_argument("--back", type=float, default=0.3)
    p.add_argument("--seed", type=int, default=1)
    p.add_argument("--stop", type=float, help="stop once this share of attempts succeeds")
    return p.parse_args()


class Diary:
    """Settings, numbers, networks and milestones of one run."""

    def __init__(self, args):
        self.folder = args.run
        if self.folder.exists():
            raise SystemExit(f"{self.folder} exists already, choose another name")
        (self.folder / "nets").mkdir(parents=True)
        self.start = time.time()
        self.seen = set()
        engine = subprocess.run(
            ["cargo", "tree", "--offline", "-i", "ferrohop-game", "--depth", "0"],
            capture_output=True, text=True, check=False,
        ).stdout.strip()
        settings = {k: str(v) if isinstance(v, Path) else v for k, v in vars(args).items()}
        for name in ("fine_tune",):
            settings[name] = [str(x) for x in settings[name] or []]
        settings |= {"started": datetime.now().isoformat(timespec="seconds"), "engine": engine}
        (self.folder / "settings.json").write_text(json.dumps(settings, indent=2))
        self.file = open(self.folder / "metrics.csv", "w", newline="")
        self.table = None
        (self.folder / "diary.md").write_text(f"# {self.folder.name}\n\n")

    def row(self, **values):
        if self.table is None:
            self.table = csv.DictWriter(self.file, list(values))
            self.table.writeheader()
        self.table.writerow(values)
        self.file.flush()

    def milestone(self, key, text, decisions):
        if key in self.seen:
            return
        self.seen.add(key)
        minutes = (time.time() - self.start) / 60
        line = f"- {minutes:.1f} min, {decisions / 1e6:.1f} M decisions: {text}"
        with open(self.folder / "diary.md", "a") as f:
            f.write(line + "\n")
        print("\r\033[K" + line, flush=True)


def progress_bar(part, start, text):
    """One line that keeps updating: how far the training is and what it can do."""
    room = shutil.get_terminal_size((110, 20)).columns
    left = (time.time() - start) * (1 - part) / max(part, 1e-6)
    full = 24
    bar = "█" * int(part * full) + "░" * (full - int(part * full))
    line = f"{bar} {part:6.1%}  {int(left // 60):3d}:{int(left % 60):02d} left  {text}"
    print("\r\033[K" + line[: room - 1], end="", flush=True)


class Levels:
    """The levels to train with. They get harder as the network gets better."""

    def __init__(self, args):
        self.args = args
        self.fixed = args.one_level is not None or args.fine_tune is not None
        self.hard = args.hard
        self.random = np.random.default_rng(args.seed)
        if self.fixed:
            files = [args.one_level] if args.one_level else args.fine_tune
            self.pool = [core.read_level(str(f)) for f in files]
            self.kind = [0.0] * len(self.pool)
            return
        self.pool, self.kind, self.turn = [], [], 0
        for _ in range(4):
            self.renew()

    def renew(self):
        """Exchanges a quarter: most levels are at the limit, some are easier."""
        fresh, kind = [], []
        for count, hard in ((56, self.hard), (28, self.hard * 0.9), (28, None), (16, None)):
            hard = self.hard * self.random.random() if hard is None else hard
            seed = int(self.random.integers(1 << 48))
            parts = int(self.random.integers(1, 5))
            levels, _ = core.generate_levels(count, seed, hard, self.args.modes, parts)
            fresh += levels
            kind += [hard] * len(levels)
        if len(self.pool) >= 4 * 128:
            at = self.turn * 128
            self.pool[at : at + len(fresh)] = fresh
            self.kind[at : at + len(fresh)] = kind
            self.turn = (self.turn + 1) % 4
        else:
            self.pool += fresh
            self.kind += kind


def test_levels(args):
    """Levels that are never trained with, one group for every difficulty."""
    if args.one_level or args.fine_tune:
        return {}
    return {
        f"test_{hard}": core.generate_levels(96, TEST_SEED + i, hard, args.modes, 3)[0]
        for i, hard in enumerate(TEST_HARD)
    }


def main():
    args = arguments()
    torch.manual_seed(args.seed)
    torch.set_float32_matmul_precision("high")
    torch.backends.cudnn.benchmark = True
    device = "cuda"
    diary = Diary(args)
    levels, tests = Levels(args), test_levels(args)
    arena = core.Arena(args.players, levels.pool, seed=args.seed, back=args.back)
    # A continued network also goes on counting its attempts.
    before = {"decisions": 0, "attempts": 0, "minutes": 0.0}
    net = Net(args.net).to(device)
    if args.start:
        net, info = load(args.start)
        before = {k: info[k] for k in before}
    optimizer = torch.optim.Adam(net.parameters(), args.rate, eps=1e-5)

    n, t = args.players, args.length
    pictures = torch.zeros((t, n, core.PICTURE), dtype=torch.uint8, device=device)
    numbers = torch.zeros((t, n, core.NUMBERS), device=device)
    holds, logs, values, rewards, dones = (torch.zeros((t, n), device=device) for _ in range(5))
    senses = Senses(n, device)
    senses.look(arena)

    total = int(args.decisions * 1e6)
    decisions = beaten = updates = 0
    attempts = before["attempts"]
    recent = deque(maxlen=3000)
    scores = {name: 0.0 for name in tests}
    next_net, next_test, best = 0, 0, 0.0
    since_harder = 0
    begin = time.time()
    save(net, diary.folder / "nets/0000.pt", **before)
    while decisions < total:
        part = decisions / total
        for group in optimizer.param_groups:
            group["lr"] = args.rate * max(1.0 - part, 0.05)

        # Play.
        with torch.no_grad(), torch.autocast(device, torch.bfloat16):
            for i in range(t):
                pictures[i], numbers[i] = senses.tensors()
                wish, values[i] = net(pictures[i], numbers[i])
                holds[i] = (torch.rand_like(wish) < wish.sigmoid()).float()
                logs[i] = -F.binary_cross_entropy_with_logits(wish, holds[i], reduction="none")
                for a in senses.step(arena, holds[i].byte().cpu().numpy()):
                    if a.whole:
                        recent.append((levels.kind[a.level], a.finished, a.progress))
                        attempts += 1
                        beaten += a.finished
                        best = max(best, a.progress)
                rewards[i] = torch.from_numpy(senses.rewards).to(device)
                dones[i] = torch.from_numpy(senses.done).to(device)
            _, last = net(*senses.tensors())
        decisions += n * t

        # How much better was each decision than expected?
        advantage, ahead = torch.zeros_like(rewards), torch.zeros(n, device=device)
        for i in reversed(range(t)):
            goes_on = 1.0 - dones[i]
            following = last if i == t - 1 else values[i + 1]
            surprise = rewards[i] + args.gamma * following * goes_on - values[i]
            ahead = surprise + args.gamma * args.reach * goes_on * ahead
            advantage[i] = ahead
        goal = (advantage + values).flatten()
        flat = [x.flatten(0, 1) for x in (pictures, numbers, holds, logs, advantage)]

        # Learn.
        for _ in range(args.epochs):
            for pick in torch.randperm(n * t, device=device).split(args.batch):
                see, know, hold, old, gain = (x[pick] for x in flat)
                gain = (gain - gain.mean()) / (gain.std() + 1e-8)
                with torch.autocast(device, torch.bfloat16):
                    wish, value = net(see, know)
                new = -F.binary_cross_entropy_with_logits(wish, hold, reduction="none")
                ratio = (new - old).exp()
                policy = -torch.min(gain * ratio, gain * ratio.clamp(0.8, 1.2)).mean()
                p = wish.sigmoid()
                entropy = (F.softplus(wish) - wish * p).mean()
                loss = policy + 0.5 * F.mse_loss(value, goal[pick]) - args.entropy * entropy
                optimizer.zero_grad(set_to_none=True)
                loss.backward()
                torch.nn.utils.clip_grad_norm_(net.parameters(), 0.5)
                optimizer.step()
        updates += 1
        since_harder += 1

        # Write down.
        at_limit = [f for k, f, _ in recent if levels.fixed or k >= levels.hard * 0.99]
        success = float(np.mean(at_limit)) if at_limit else 0.0
        progress = float(np.mean([p for _, _, p in recent])) if recent else 0.0
        if beaten:
            diary.milestone("first", f"first level beaten, after {attempts} attempts", decisions)
        for goal_part in (0.25, 0.5, 0.75):
            if best >= goal_part:
                diary.milestone(goal_part, f"got {goal_part:.0%} into a level", decisions)
        if not levels.fixed:
            if len(at_limit) >= 300 and success > 0.65 and since_harder >= 8 and levels.hard < 1.0:
                levels.hard = min(levels.hard + 0.04, 1.0)
                since_harder = 0
                recent.clear()
                tenth = int(levels.hard * 10 + 1e-6)
                if tenth > 0:
                    diary.milestone(f"hard {tenth}", f"difficulty reached {tenth * 10}%", decisions)
            if updates % 12 == 0 or since_harder == 0:
                levels.renew()
                arena.set_levels(levels.pool)
            if decisions >= next_test:
                next_test = decisions + total // 60
                for name, group in tests.items():
                    scores[name], _ = summary(play(net, group, limit=60 * 90))
        minutes = (time.time() - begin) / 60
        if decisions >= next_net:
            # Often in the beginning, when much changes, and rarely later on.
            next_net = max(decisions * 1.25, decisions + total / 300)
            save(
                net, diary.folder / f"nets/{updates:04d}.pt",
                decisions=before["decisions"] + decisions, attempts=attempts,
                minutes=before["minutes"] + minutes, hard=levels.hard,
            )
        diary.row(
            minutes=round(minutes, 3), decisions=decisions, attempts=attempts, beaten=beaten,
            hard=round(levels.hard, 3), success=round(success, 4), progress=round(progress, 4),
            entropy=round(entropy.item(), 4), **{k: round(v, 4) for k, v in scores.items()},
        )
        shown = "  ".join(f"{k[5:]}:{v:.0%}" for k, v in scores.items())
        progress_bar(
            decisions / total, begin,
            f"{attempts:,} tries  hard {levels.hard:.0%}  beats {success:.0%}  new levels {shown}",
        )
        if args.stop and len(at_limit) >= 1000 and success >= args.stop:
            diary.milestone("stop", f"beats {success:.0%} of its attempts", decisions)
            break

    save(net, diary.folder / "nets/last.pt", decisions=before["decisions"] + decisions,
         attempts=attempts, minutes=before["minutes"] + (time.time() - begin) / 60,
         hard=levels.hard)
    diary.milestone("end", f"finished after {attempts} attempts", decisions)


if __name__ == "__main__":
    main()
