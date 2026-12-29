"""Makes crates/rf-ui/assets/hugeicons.txt, the second set of interface icons, from the npm package
@hugeicons/core-free-icons (MIT). Its free set only: the Pro icons may not be in an open-source project.

    python -I scripts/hugeicons.py core-free-icons-4.5.2.tgz

One line per icon: its path for GPUI, a tab, and what stands inside the <svg>. The <svg> itself is the same for all of them and is
in assets.rs. An icon without a line here is drawn as Lucide has it, so a new icon needs nothing.
"""
import os, re, sys, tarfile

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "crates", "rf-ui", "assets")

# Our name -> the Hugeicons name where it is another one, or where the same name is another picture there (their "maximize01" is a
# hand, their "panel-left-open" points the other way). None: Lucide's stays.
OTHER = {
    "activity": "pulse01",
    "arrow-down": "arrow-down02",
    "arrow-down-up": "arrow-up-down",
    "arrow-left": "arrow-left02",
    "arrow-right": "arrow-right02",
    "arrow-up": "arrow-up02",
    "arrow-up-right": "arrow-up-right01",
    "battery-charging": "battery-charging01",
    "battery-medium": "battery-medium01",
    "battery-plugged": "battery-charging02",
    "bookmark": "bookmark02",
    "calendar": "calendar04",
    "camera": "camera01",
    "chart-pie": "pie-chart",
    "chevrons-up-down": "unfold-more",
    "circle-alert": "alert-circle",
    "clock": "clock01",
    "cloud-moon": "moon-cloud",
    "cloud-sun": "sun-cloud02",
    "coffee": "coffee02",
    "columns-2": "layout-two-column",
    "columns-3": "layout-three-column",
    "disc-3": "cd",
    "download": "download01",
    "eject": None,
    "face-grinning": "smile",
    "file": "file-empty02",
    "files": "files01",
    "flag": "flag02",
    "folder": "folder01",
    "globe": "globe02",
    "grid-2x2": "grid2x2",
    "house": "home09",
    "image": "image01",
    "layers": "layers01",
    "layout-grid": "grid-view",
    "leaf": "leaf01",
    "link": "link04",
    "lock": "square-lock02",
    "lock-open": "square-unlock02",
    "map-pin": "location01",
    "maximize": "full-screen",
    "maximize-2": "arrow-expand01",
    "menu": "menu01",
    "mic": "mic01",
    "mic-off": "mic-off01",
    "minimize-2": "arrow-shrink02",
    "moon": "moon02",
    "mouse": "mouse01",
    "move-right": "arrow-right02",
    "music": "music-note03",
    "panel-left-close": "panel-left-open",
    "panel-left-open": "panel-left-close",
    "pen-tool": "pen-tool03",
    "pencil": "edit03",
    "picture-in-picture-2": "picture-in-picture-on",
    "redo-2": "redo03",
    "rotate-ccw": "undo",
    "rotate-cw": "redo",
    "rows-2": "rows2",
    "rows-3": "rows3",
    "search": "search01",
    "settings": "settings01",
    "settings-2": "preference-horizontal",
    "share": "share03",
    "share-2": "share08",
    "square-menu": "menu",
    "sun": "sun03",
    "tag": "tag01",
    "text-align-justify": "menu01",
    "text-cursor-input": "input-cursor-text",
    "timer": "stop-watch",
    "trash-full": None,
    "trash-off": None,
    "undo-2": "undo03",
    "upload": "upload01",
    "video": "video01",
    "volume-1": "volume-low",
    "volume-2": "volume-high",
    "wifi": "wifi01",
    "wifi-off": "wifi-off01",
    "window-close": None,
    "window-maximize": None,
    "window-minimize": None,
    "window-restore": None,
    "wrench": "wrench01",
}

SAME = {"stroke": "currentColor", "stroke-width": "1.5", "stroke-linecap": "round", "stroke-linejoin": "round", "fill": "none"}


def short(text):
    """Two digits after the point: a hundredth of a 24 px icon."""
    def one(m):
        n = f"{float(m[0]):.2f}".rstrip("0").rstrip(".")
        return "0" if n in ("-0", "") else re.sub(r"^(-?)0\.", r"\1.", n)
    return re.sub(r"-?\d*\.\d+", one, text)


def body(js):
    out = []
    for tag, attrs in re.findall(r'\["(\w+)", \{(.*?)\}\]', js, re.S):
        a = {re.sub("([A-Z])", lambda m: "-" + m[1].lower(), k): v for k, v in re.findall(r'(\w+): "([^"]*)"', attrs) if k != "key"}
        parts = [f'{k}="{short(v)}"' for k, v in a.items() if SAME.get(k) != v]
        # (what the <svg> says for every part, and this part does not)
        missing = {"stroke": "none"} if "stroke" not in a else {"stroke-width": "1", "stroke-linecap": "butt", "stroke-linejoin": "miter"}
        parts += [f'{k}="{v}"' for k, v in missing.items() if k not in a]
        out.append(f"<{tag} {' '.join(parts)}/>")
    assert out, js
    return "".join(out)


def main():
    theirs = {}
    with tarfile.open(sys.argv[1]) as t:
        for m in t:
            if g := re.fullmatch(r"package/dist/esm/(\w+)Icon\.js", m.name):
                name = re.sub(r"(?<=[a-z0-9])(?=[A-Z])|(?<=[A-Z])(?=[A-Z][a-z])", "-", g[1]).lower()
                theirs[name] = t.extractfile(m).read().decode()
            elif m.name == "package/LICENSE.md":
                licence = t.extractfile(m).read()
    ours = sorted(f[:-4] for f in os.listdir(os.path.join(ROOT, "icons")) if f.endswith(".svg"))
    lines = []
    for name in ours:
        pick = OTHER.get(name, name)
        if pick in theirs:
            lines.append((f"hugeicons/{name}.svg", body(theirs[pick])))
        else:
            assert OTHER.get(name) is None, f"{pick} is not in the package"
            print("Lucide's stays:", name)
    with open(os.path.join(ROOT, "hugeicons.txt"), "w", encoding="utf-8", newline="\n") as f:
        f.writelines(f"{path}\t{svg}\n" for path, svg in sorted(lines))
    with open(os.path.join(ROOT, "LICENSE-HUGEICONS"), "wb") as f:
        f.write(licence.replace(b"\r\n", b"\n"))


main()
