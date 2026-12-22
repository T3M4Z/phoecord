#!/usr/bin/env python3
"""Read-only ChannelTabs checks. Print fixed labels and counts, never input lines."""

import argparse
import os
import re
from collections import Counter
from pathlib import Path

TARGETS = ("chat_pane_render", "chat_pane_element_render")
ROUTES = ("same server", "cross server", "server to dm", "dm to server")
HOST_EVENTS = ("channel hook", "user hook", "settings hook", "menu layout missing",
               "channel anchor missing", "user anchor missing", "user builder missing",
               "channel target missing", "user target missing")
MENU_EVENTS = ("native entries registered (source=local fallback)",
               "native entries registered (source=catalog)",
               "proxy catalog missing or outdated, using local settings",
               "local settings only, proxy unavailable",
               "channel menu entry appended", "user menu entry appended",
               "channel menu skipped (strip ready=false)", "user menu skipped (strip ready=false)",
               "native entry clicked", "settings cog clicked", "menu shortcut saved", "menu shortcut save failed")
INPUT_EVENTS = ("selection changed", "transfer applied", "brush started", "art undo", "art redo", "folders restored",
                "drop submitted", "group editor opened", "menu editor opened", "group style applied", "editor paint refused", "native menu opened", "native action accepted", "shortcut accepted", "menu opened", "menu painted", "menu paint refused", "name form unavailable", "menu action", "window input ready", "window input unavailable", "caption hit on strip",
                "mouse down on strip", "mouse up on strip", "GPUI click callback",
                "input dequeued", "tab handler accepted", "gesture handler accepted",
                "navigation requested")
MARKER = re.compile(r"^\[\d+\.\d+\] \[pid (\d+)\] (.*)$")


def default_log():
    if os.name == "nt":
        return Path(os.getenv("LOCALAPPDATA", ".")) / "PhoeCord" / "loader.log"
    home = Path(os.getenv("XDG_DATA_HOME", Path.home() / ".local/share"))
    return Path(os.getenv("PHOECORD_DATA", home / "phoecord")) / "loader.log"


def report_targets(path):
    # Windows PowerShell may redirect the CLI's Unicode output to UTF-16.
    data = path.read_bytes()
    encoding = "utf-16" if data.startswith((b"\xff\xfe", b"\xfe\xff")) else "utf-8-sig"
    found = set()
    for line in data.decode(encoding, errors="replace").splitlines():
        words = line.split()
        if len(words) >= 2 and words[0] in TARGETS:
            if words[1] in ("found", "найдена", "znaleziono"):
                found.add(words[0])
            else:
                found.discard(words[0])
    for name in TARGETS:
        print(name, "found" if name in found else "missing or unrecognized")
    return len(found) == len(TARGETS)


def events(lines):
    # Do not combine a previous launch's mount with this launch's clicks.
    pid = None
    counts = Counter()
    in_flight = False
    for line in lines:
        match = MARKER.fullmatch(line.rstrip("\r\n"))
        if not match:
            continue
        source, message = match.groups()
        # A failed startup can end before the build or the hooks are logged.
        if (message.startswith("client build: version ")
                or (message.startswith("phoecord-loader ") and " started in " in message)):
            pid, counts, in_flight = source, Counter(), False
            continue
        # Registration precedes the individual detour installation results.
        if source == pid and any(message.startswith(f"view wrap: {name} off (") for name in TARGETS):
            counts["off"] += 1
            in_flight = False
            continue
        # Hook registration precedes the tab worker. Never print raw messages,
        # record labels, addresses or the proxy error text.
        if source == pid:
            hooks = re.match(r"context menu: hooked \(([a-z, ]+)\)", message)
            if hooks:
                for kind in ("channel", "user"):
                    if kind in hooks[1].split(", "):
                        counts[kind + " hook"] += 1
            if message.startswith("settings page: hooked ("):
                counts["settings hook"] += 1
            if message.startswith("context menu: no menu layout"):
                counts["menu layout missing"] += 1
            for kind in ("channel", "user"):
                if message.startswith(f"context menu: {kind} menu"):
                    if "the Vec holds no anchor record" in message:
                        counts[kind + " anchor missing"] += 1
                    if "no user builder ran since" in message:
                        counts["user builder missing"] += 1
                if message.startswith(f"context menu: the {kind} menu's anchor holds no ids"):
                    counts[kind + " target missing"] += 1
        if not message.startswith("channel tabs: "):
            continue
        event = message[len("channel tabs: "):]
        if pid is None:
            pid = source
        if pid != source:
            continue
        if re.fullmatch(r"build [0-9]+\.[0-9]+\.[0-9]+(?:-rc\.[0-9]+)?\+(?:g[a-f0-9]{12}|local)", event):
            counts["build"] = event[6:]
        if event in ("diagnostics enabled", "diagnostics disabled"):
            counts["diagnostics"] = 1 if event.endswith("enabled") else -1
        if event in INPUT_EVENTS or event in MENU_EVENTS:
            counts[event] += 1
        if event == "registered paired chat renders":
            early = {key: counts[key] for key in HOST_EVENTS if counts[key]}
            counts, in_flight = Counter(early, registered=1), False
        elif event in ("mounted on chat pane", "mounted on app content"):
            counts[event] += 1
            counts["mounted"] += 1
        elif event.startswith("off ("):
            counts["off"] += 1
            in_flight = False
        elif event in ("session cleared", "navigation requested"):
            in_flight = False
        elif event == "navigation handed off":
            in_flight = True
            counts["handed off"] += 1
        elif event == "navigation failed or timed out":
            in_flight = False
            counts["unconfirmed"] += 1
        elif event.startswith("cannot save session"):
            counts["save errors"] += 1
        elif event.startswith("waiting for "):
            counts["waiting"] += 1
        elif event.startswith("pane observed (") and not event.startswith("pane observed (initial "):
            counts["other pane changes"] += 1
        elif event.startswith("navigation confirmed (") and in_flight:
            for route in ROUTES:
                if event == f"navigation confirmed ({route})":
                    counts[route] += 1
            in_flight = False
    return counts


def report_log(path, require_routes):
    with path.open(encoding="utf-8-sig", errors="replace") as log:
        counts = events(log)
    print("ChannelTabs", counts.get("build", "unknown"))
    mode = {1: "enabled", -1: "disabled", 0: "unknown (no RC5 marker)"}
    print(f"diagnostics            {mode[counts['diagnostics']]}")
    if counts["diagnostics"] != 1:
        print("Zero input counters cannot establish whether the mouse reached the strip.")
    for key in (*HOST_EVENTS, *MENU_EVENTS):
        print(f"{key:<34} {counts[key]}")
    for key in ("registered", "mounted", "mounted on app content", "mounted on chat pane", "off", "waiting", "save errors", *INPUT_EVENTS, "handed off",
                "unconfirmed", *ROUTES, "other pane changes"):
        print(f"{key:<22} {counts[key]}")
    if not counts["registered"] or not counts["mounted"] or counts["off"] or counts["save errors"]:
        print("Check the active build, plugin switch, chat pane and session files.")
        return False
    if require_routes and not all(counts[k] for k in (*ROUTES, "other pane changes")):
        print("Enable diagnostics and complete the route checklist in one launch.")
        return False
    print("Inspect layout, selection and session recovery in the client separately.")
    return True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sigs", type=Path, help="saved output of phoecord sigs EXE --no-addresses")
    parser.add_argument("--log", type=Path, help="loader.log from this build")
    parser.add_argument("--require-routes", action="store_true", help="require the four tab transitions and a separate pane change")
    args = parser.parse_args()
    try:
        ok = not args.sigs or report_targets(args.sigs)
        if args.log or not args.sigs or args.require_routes:
            ok = report_log(args.log or default_log(), args.require_routes) and ok
    except OSError:
        parser.error("could not read the report or loader log, check the file path")
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
