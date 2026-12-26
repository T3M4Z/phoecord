"""Summarise RC18 loader evidence for one Windows process. Never emit raw log data."""

import argparse
import os
import re
from collections import Counter
from pathlib import Path

LINE = re.compile(r"^\[\d+\.\d+\] \[pid (\d+)\] (.*)$")
BUILD = "channel tabs: build 1.0.0-rc.18+g29e4da728594"
KINDS = ("message", "user", "channel", "server")
MARKERS = {
    "settings hooked": "settings page: hooked (",
    "settings list error": "settings page: no plugin list from the proxy (",
    "settings draw error": "settings page: nothing drawn (",
    "user builder entered": "context menu: first user menu built (",
    "menu sites reported": "context menu: hook sites as the code is now:",
    "tabs mounted": "channel tabs: mounted on ",
    "tabs menu click": "context menu: first click (channel_tabs/",
    "tabs popup": "channel tabs: native menu opened",
    "tabs action": "channel tabs: native action accepted",
}


def summarize(lines, pid):
    counts = Counter()
    awaiting_build = False
    for line in lines:
        match = LINE.fullmatch(line.rstrip("\r\n"))
        if not match or match[1] != str(pid):
            continue
        msg = match[2]
        if msg.startswith("phoecord-loader ") and " started in " in msg:
            counts.clear()
            counts["start marker"] = 1
            awaiting_build = True
        elif msg.startswith("client build: version "):
            if not awaiting_build:
                counts.clear()
            awaiting_build = False
            counts["client build marker"] = 1
        elif msg in ("launched with transport proxy", "launched with transport in-process"):
            counts["requested " + msg.split()[-1]] = 1
        elif msg.startswith("in-process: send, poll, gateway inflate and gateway "):
            counts["in-process installed"] = 1
        if msg == BUILD:
            counts["RC18 build"] += 1
        for key, prefix in MARKERS.items():
            if msg.startswith(prefix):
                counts[key] += 1
        if msg.startswith("context menu: hooked"):
            names = re.fullmatch(r"context menu: hooked \(([^()]+)\); plugin entries show there", msg)
            kinds = names[1].split(", ") if names else []
            if not kinds or not set(kinds).issubset(KINDS):
                counts["hook list unparsed"] += 1
            else:
                for kind in kinds:
                    counts[kind + " hooked"] += 1
        for kind in KINDS:
            if msg.startswith(f"context menu: {kind} menu off ("):
                counts[kind + " off"] += 1
            if msg.startswith(f"context menu: {kind} menu: a finished Vec ") and "got no PhoeCord entries:" in msg:
                counts[kind + " skipped"] += 1
            # Detailed and first-append lines can describe the same build.
            # Report presence only, never infer which plugin was appended.
            appended = re.match(rf"context menu: {kind} menu: (\d+) entr\(y/ies\) appended ", msg)
            first = re.match(rf"context menu: (\d+) PhoeCord entr\(y/ies\) appended to a {kind} menu section ", msg)
            if appended or first:
                n = (appended or first)[1]
                counts[kind + (" zero rows" if n == "0" else " some rows")] = 1
        if msg.startswith("ui check after "):
            snapshot = re.search(r"; menu hooks entered: message build (\d+), user builder (\d+), rows passes (\d+), MenuItem grow (\d+), push helpers (\d+), server record pass (\d+)$", msg)
            if snapshot:
                counts["UI sample"] = 1
                for name, value in zip(("message build", "user builder", "rows", "grow", "push", "server pass"), snapshot.groups()):
                    counts["sample " + name] = int(value)
    return counts


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pid", required=True, type=int)
    parser.add_argument("--log", type=Path, default=Path(os.getenv("LOCALAPPDATA", ".")) / "PhoeCord" / "loader.log")
    args = parser.parse_args()
    try:
        with args.log.open(encoding="utf-8-sig", errors="replace") as log:
            counts = summarize(log, args.pid)
    except OSError:
        parser.error("Cannot read loader.log. Check --log.")
    print("Observed markers only. Missing markers are unknown. Rows can belong to any plugin.")
    for key in sorted(counts):
        print(f"{key}: {counts[key]}")
    if not counts["RC18 build"]:
        print("RC18 build not confirmed for this PID.")
        return 1
    print("Live verification of ChannelTabs in both menus is still required.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
