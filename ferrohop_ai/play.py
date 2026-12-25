"""Lets a network play levels once and reports how it went."""

import numpy as np
import torch

from . import core


class Senses:
    """The arrays that are shared with the game, and their way to the GPU."""

    def __init__(self, count, device):
        pin = device != "cpu"
        self.device = device
        self.pictures = torch.zeros((count, core.PICTURE), dtype=torch.uint8, pin_memory=pin)
        self.numbers = torch.zeros((count, core.NUMBERS), pin_memory=pin)
        self.rewards = np.zeros(count, np.float32)
        self.done = np.zeros(count, np.uint8)

    def look(self, arena):
        arena.look(self.pictures.numpy(), self.numbers.numpy())

    def step(self, arena, hold):
        out = (self.pictures.numpy(), self.numbers.numpy(), self.rewards, self.done)
        return arena.step(hold, *out)

    def tensors(self):
        return (
            self.pictures.to(self.device, non_blocking=True),
            self.numbers.to(self.device, non_blocking=True),
        )


@torch.no_grad()
def play(net, levels, tries=1, greedy=True, sure=False, limit=60 * 240, seed=0, device="cuda"):
    """Plays every level `tries` times. Returns the attempts in order, and with
    `sure` how much the network wanted to hold at every decision."""
    levels = [level for level in levels for _ in range(tries)]
    count = len(levels)
    arena = core.Arena(count, levels, record=True, once=True)
    senses = Senses(count, device)
    senses.look(arena)
    random = torch.Generator(device).manual_seed(seed)
    attempts, sureness = [None] * count, []
    for _ in range(limit):
        with torch.autocast(device, torch.bfloat16):
            wish, _ = net(*senses.tensors())
        wish = wish.sigmoid()
        if sure:
            sureness.append(wish.cpu().numpy())
        chance = 0.5 if greedy else torch.rand(count, device=device, generator=random)
        for a in senses.step(arena, (wish > chance).byte().cpu().numpy()):
            attempts[a.slot] = a
        if arena.running() == 0:
            break
    if sure:
        return attempts, np.array(sureness)
    return attempts


def summary(attempts):
    """Share of beaten levels and average progress."""
    done = [a for a in attempts if a is not None]
    n = max(len(attempts), 1)
    return sum(a.finished for a in done) / n, sum(a.progress for a in done) / n
