"""Cut the User Guide pictures out of the screenshots in images/shots.

The screenshots come from `lwasm-editor --doc-shots` (makeshots.bat) at a
1200 x 740 window. Boxes are given for that size and scaled if the Windows
display scaling made the pictures larger.
"""
from pathlib import Path

from PIL import Image

HERE = Path(__file__).resolve().parent.parent
SHOTS = HERE / "images" / "shots"
OUT = HERE / "images"

# name: (source shot, (left, top, right, bottom) at 1200 x 740)
CROPS = {
    "help-instruction": ("help-instruction", (0, 590, 740, 716)),
    "help-directive": ("help-directive", (0, 590, 740, 716)),
    "help-6309": ("cpu-6309", (0, 590, 740, 716)),
    "gutter-tooltip": ("gutter-tooltip", (0, 60, 740, 260)),
    "toolbar": ("main-window", (0, 0, 1200, 54)),
    "status-bar": ("errors", (0, 714, 1200, 740)),
    "problems": ("errors", (0, 60, 1200, 440)),
    "tab-listing": ("listing", (740, 56, 1200, 716)),
    "tab-symbols": ("symbols", (740, 56, 1200, 420)),
    "tab-memory": ("memory", (740, 56, 1200, 300)),
    "tab-lwasm": ("lwasm-tab", (740, 56, 1200, 420)),
    "options": ("options", (310, 140, 892, 600)),
    "keys": ("keys", (328, 110, 872, 636)),
    "pragma-6309": ("cpu-6309", (0, 26, 740, 260)),
}


def main() -> None:
    for name, (shot, box) in CROPS.items():
        image = Image.open(SHOTS / f"{shot}.png")
        scale = image.width / 1200
        image.crop(tuple(round(v * scale) for v in box)).save(OUT / f"{name}.png")
    for name in ("main-window", "light-theme"):
        Image.open(SHOTS / f"{name}.png").save(OUT / f"{name}.png")
    print(f"{len(CROPS) + 2} pictures written to {OUT}")


if __name__ == "__main__":
    main()
