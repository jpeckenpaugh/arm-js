"""Compare the seed-42 ARM transcript to Python rules using the guest RNG draws.

Usage: python3 scripts/world-maker-oracle.py /path/to/lokarta
"""
import itertools
import json
from pathlib import Path
import re
import subprocess
import sys
from unittest.mock import patch

source = Path(sys.argv[1]).resolve()
sys.path.insert(0, str(source))
from app.combat import cast_spell
from app.models import Player
from app.data_access.opponents_data import OpponentsData
from app.shop import purchase_item

mask = (1 << 64) - 1
rng = 42

def draw(low, high):
    global rng
    rng = (rng + 0x9e3779b97f4a7c15) & mask
    x = rng
    x = ((x ^ (x >> 30)) * 0xbf58476d1ce4e5b9) & mask
    x = ((x ^ (x >> 27)) * 0x94d049bb133111eb) & mask
    return low + (x ^ (x >> 31)) % (high - low + 1)

def pack(name):
    return json.loads((source / "data" / (name + ".json")).read_text())

def stats(player):
    return (player.hp, player.max_hp, player.mp, player.max_mp, player.atk,
            player.defense, player.gold, player.xp, player.level)

p = Player.from_dict({})
expected = [stats(p)]
items = pack("items")
purchase_item(p, items, "rations")
expected.append(stats(p))
opponents = OpponentsData(str(source / "data/opponents.json"))
with patch("random.choice", lambda xs: xs[draw(0, len(xs)-1)]), patch(
    "random.random", lambda: draw(0, 99) / 100
), patch("random.randint", draw):
    enemies = opponents.spawn(p.level, "")
    loot = {"gold": 0, "xp": 0}
    cast_spell(p, enemies, "spark", True, loot, pack("spells"), 0)
    assert all(e.hp == 0 for e in enemies)
    p.gold += loot["gold"]
    p.gain_xp(loot["xp"])
expected.append(stats(p))
p = Player.from_dict(p.to_dict())
p.use_item("rations", items)
expected.append(stats(p))
root = Path(__file__).resolve().parents[1]
result = subprocess.run(["node", "scripts/game-app-check.mjs", "--wasm", "web/arm-machine.wasm",
                         "--elf", "web/game-appliance.elf"], cwd=root, check=True,
                        stdout=subprocess.PIPE, text=True)
pattern = r"^HP (\d+)/(\d+)  MP (\d+)/(\d+)  ATK (\d+)  DEF (\d+)  GP (\d+)  XP (\d+)  Level (\d+)$"
states = [tuple(map(int, row)) for row in re.findall(pattern, result.stdout, re.MULTILINE)]
observed = [state for state, group in itertools.groupby(states)]
if observed != expected:
    raise SystemExit(f"World Maker mismatch: expected {expected}, observed {observed}")
print(f"Python and ARM agree at all {len(expected)} player-state checkpoints.")
