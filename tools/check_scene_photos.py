#!/usr/bin/env python3
"""Read SceneAudit PNGs without changing them. Verify host orientation and transparency."""
from pathlib import Path
import argparse
import re
import sys

import numpy as np
from PIL import Image


EXPECTED = {
    "scene_weather": {"dry", "sun", "snow", "cold", "storm", "alert", "nap", "song", "puff"},
    "scene_fish": {"hover", "dive", "contact", "catch", "eat", "forage", "watch", "peck"},
    "scene_guests": {"duet", "gift", "egg", "chick", "pass"},
}
PHOTO = re.compile(r"SCENE PHOTO (\S+) frame=(\S+) origin=(\d+),(\d+) right=(true|false)")


def read_rgba(path, size=None):
    with Image.open(path) as source:
        image = source.convert("RGBA")
        if size is not None:
            image = image.resize(size, Image.Resampling.LANCZOS)
        return np.asarray(image, dtype=np.float32)


def check_frame(path, sprites, frame, x, y, right):
    shot = read_rgba(path)
    crop = shot[y:y + 160, x:x + 160, :]
    if crop.shape != (160, 160, 4):
        raise ValueError("incomplete bird window")
    source = read_rgba(sprites / f"{frame}.png", (160, 160))
    if right:
        source = source[:, ::-1]

    # Foreground RGB only. The rest of each shot may include rain, a guest or the pond.
    def error(reference):
        opaque = reference[:, :, 3] > 235
        if opaque.sum() < 300:
            raise ValueError("no foreground")
        return float(np.abs(crop[:, :, :3] - reference[:, :, :3])[opaque].mean())

    normal, upside_down, mirrored = (error(v) for v in (source, source[::-1], source[:, ::-1]))
    alpha = int(shot[:, :, 3].min())
    # Opaque background must remain intact even where the bird is transparent.
    # If an opaque black square replaced it, alpha alone would not detect that.
    void = source[:, :, 3] < 1
    black_fraction = float((crop[:, :, :3].max(axis=2)[void] < 12).mean())
    ok = (alpha == 255 and black_fraction < 0.01 and normal < 20
          and normal < upside_down and normal < mirrored)
    print(f"{'PASS' if ok else 'FAIL'} {path.name} frame={frame} right={right} "
          f"min_alpha={alpha} black={black_fraction:.3%} "
          f"RGB_MAE(expected,vertical_flip,horizontal_flip)="
          f"{normal:.2f},{upside_down:.2f},{mirrored:.2f}")
    return ok


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("results", type=Path, help="KF_TEST result root containing scene_* directories")
    parser.add_argument("--sprites", type=Path, default=Path(__file__).resolve().parents[1]
                        / "Resources" / "Sprites" / "fluff")
    parser.add_argument("--groups", nargs="+", choices=sorted(EXPECTED), default=list(EXPECTED))
    args = parser.parse_args()
    expected = sum(len(EXPECTED[group]) for group in args.groups)
    passed = 0
    failed = []
    print(f"results={args.results} sprites={args.sprites}")
    for group in args.groups:
        directory = args.results / group
        try:
            log = (directory / "kf_debug.log").read_text()
            if f"TEST {group} PASS " not in log:
                failed.append(f"{group} runtime")
            photos = PHOTO.findall(log)
            if {p[0] for p in photos} != EXPECTED[group] or len(photos) != len(EXPECTED[group]):
                failed.append(f"{group} frame set")
            for label, frame, x, y, right in photos:
                file = directory / f"{group}-{label}.png"
                if check_frame(file, args.sprites, frame, int(x), int(y), right == "true"):
                    passed += 1
                else:
                    failed.append(file.name)
        except (ValueError, OSError) as err:
            failed.append(str(err))
    print(f"Passed {passed}/{expected} images. Errors {failed}")
    return int(bool(failed) or passed != expected)


if __name__ == "__main__":
    sys.exit(main())
