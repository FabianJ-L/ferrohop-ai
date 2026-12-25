"""The network: looks at the picture and the numbers, says how sure it is to hold."""

import torch
from torch import nn

from . import core


def layer(module, gain=2**0.5):
    nn.init.orthogonal_(module.weight, gain)
    nn.init.zeros_(module.bias)
    return module


class Net(nn.Module):
    """`kind` is "conv" (looks for the same shapes everywhere) or "mlp" (faster)."""

    def __init__(self, kind="conv", hidden=384):
        super().__init__()
        self.kind = kind
        self.shape = (core.CHANNELS, core.ROWS, core.COLUMNS)
        if kind == "conv":
            self.eyes = nn.Sequential(
                layer(nn.Conv2d(core.CHANNELS, 32, 4, stride=2, padding=1)), nn.ReLU(),
                layer(nn.Conv2d(32, 64, 3, stride=2, padding=1)), nn.ReLU(),
                nn.Flatten(),
            )
            size = 64 * ((core.ROWS // 2 + 1) // 2) * ((core.COLUMNS // 2 + 1) // 2)
        else:
            self.eyes = nn.Sequential(nn.Flatten(), layer(nn.Linear(core.PICTURE, 512)), nn.ReLU())
            size = 512
        self.body = nn.Sequential(
            layer(nn.Linear(size + core.NUMBERS, hidden)), nn.ReLU(),
            layer(nn.Linear(hidden, hidden)), nn.ReLU(),
        )
        self.hold = layer(nn.Linear(hidden, 1), 0.01)
        self.value = layer(nn.Linear(hidden, 1), 1.0)
        # Start with few presses, otherwise it only ever jumps.
        nn.init.constant_(self.hold.bias, -2.0)

    def forward(self, pictures, numbers):
        x = pictures.view(-1, *self.shape).float().div(255.0)
        x = self.body(torch.cat([self.eyes(x), numbers], 1))
        return self.hold(x).squeeze(1).float(), self.value(x).squeeze(1).float()


def save(net, path, **extra):
    torch.save({"net": net.state_dict(), "kind": net.kind, **extra}, path)


def load(path, device="cuda"):
    data = torch.load(path, map_location=device, weights_only=True)
    net = Net(data.pop("kind")).to(device)
    net.load_state_dict(data.pop("net"))
    return net, data
