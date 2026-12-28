#!/usr/bin/env python3
"""Convert one RC18 version 9 session to ChannelTabs bookmark settings."""

import argparse
import json
from pathlib import Path
import sys
import tomllib


MAX_BOOKMARKS = 96
MAX_GROUPS = 32
MAX_EXPORT_BYTES = 768 * 1024
# Limits of PhoeCord's plugin-list importer (phoecord-installer/src/plugin_list.rs).
MAX_IMPORT_BYTES = 1 << 20
MAX_IMPORT_TEXT = 4096
MAX_IMPORT_LIST = 1000
DISCORD_CHANNEL_PREFIXES = (
    "https://discord.com/channels/",
    "https://ptb.discord.com/channels/",
    "https://canary.discord.com/channels/",
    "https://discordapp.com/channels/",
    "discord://-/channels/",
)


def snowflake(value):
    if type(value) is not int or not 0 < value < 2**64:
        raise ValueError("Invalid channel or server ID in the RC18 session.")
    return value


def parse_id(text):
    part = text.strip().removeprefix("+").lstrip("0")
    if part.isascii() and part.isdecimal() and len(part) <= 20:
        value = int(part)
        if 0 < value < 2**64:
            return value
    return None


def channel_from_link(text):
    """Recognize the same Discord channel and message URLs as the bookmark settings."""
    for prefix in DISCORD_CHANNEL_PREFIXES:
        if text.startswith(prefix):
            parts = text.removeprefix(prefix).removesuffix("/").split("/")
            if len(parts) not in (2, 3):
                return None
            start = 1 if parts[0] == "@me" else 0
            if all(part.isascii() and part.isdecimal() and parse_id(part)
                   for part in parts[start:]):
                return parse_id(parts[1])
            return None
    return None


def member_ids(text):
    ids = (parse_id(member) or channel_from_link(member.strip())
           for member in text.split(","))
    return tuple(dict.fromkeys(i for i in ids if i))


def import_values(settings):
    """Keep long lists of pasted member links within the importer's size limits."""
    groups = []
    for entry in settings["bookmarkGroups"]:
        if len(entry) > MAX_IMPORT_TEXT and "=" in entry:
            name, members = entry.rsplit("=", 1)
            ids = ", ".join(map(str, member_ids(members)[:MAX_BOOKMARKS]))
            entry = f"{name.strip()} = {ids}"
        groups.append(entry)
    result = {**settings, "bookmarkGroups": groups}
    for key, value in result.items():
        items = value if isinstance(value, list) else [value]
        if len(items) > MAX_IMPORT_LIST or any(len(item) > MAX_IMPORT_TEXT for item in items):
            raise ValueError(f"{key} exceeds the PhoeCord plugin-list import limit.")
    return result


def convert(session, existing, include_tabs, start_with_tabs=False):
    if session.get("version") != 9:
        raise ValueError("Expected a version 9 session from RC18.")

    bookmarks = existing.get("bookmarks", [])
    groups = existing.get("bookmarkGroups", existing.get("bookmark_groups", []))
    if any(not isinstance(items, list) or not all(isinstance(item, str) for item in items)
           for items in (bookmarks, groups)):
        raise ValueError("Existing bookmarks and bookmark groups must be lists of strings.")
    bookmarks = bookmarks.copy()
    groups = groups.copy()

    channels = set()
    for bookmark in bookmarks:
        channel = channel_from_link(bookmark.partition("|")[0].strip())
        if channel is not None:
            channels.add(channel)
            continue
        parts = bookmark.split("/", 2)
        if len(parts) >= 2 and (parts[0].strip() == "@me" or parse_id(parts[0]) is not None):
            channel = parse_id(parts[1])
            if channel is not None:
                channels.add(channel)
    membership = {}
    for group in groups:
        if "=" in group:
            name, members = group.rsplit("=", 1)
            membership.setdefault(name.strip(), member_ids(members)[:MAX_BOOKMARKS])

    def save(route):
        channel = snowflake(route["channel"])
        guild = "@me" if route["guild"] is None else snowflake(route["guild"])
        if channel not in channels:
            bookmarks.append(f"{guild}/{channel}")
            channels.add(channel)
        return channel

    def add_group(name, members):
        # A flattened path can be longer than a single RC18 group name.
        name = name.strip() or "Bookmarks"
        suffix = ""
        index = 1
        ordered_ids = tuple(dict.fromkeys(members))
        while True:
            capped = name.encode()[:96 - len(suffix)].decode(errors="ignore").rstrip() + suffix
            if capped not in membership:
                break
            if membership[capped] == ordered_ids:
                return capped
            index += 1
            suffix = f" ({index})"
        membership[capped] = ordered_ids
        ids = ", ".join(map(str, ordered_ids))
        groups.append(f"{capped} = {ids}")
        return capped

    favorites = session.get("favorites", [])
    folders = session.get("groups", [])
    if len(folders) > MAX_GROUPS:
        raise ValueError(f"The RC18 session exceeds the bar's capacity of {MAX_GROUPS} groups.")
    visited = set()
    flattened = []

    def save_favorite(slot):
        if type(slot) is not int or not 0 <= slot < len(favorites):
            raise ValueError("Invalid bookmark reference in the RC18 session.")
        return save(favorites[slot])

    def visit(index, parent):
        if type(index) is not int or not 0 <= index < len(folders) or index in visited:
            raise ValueError("Invalid group reference in the RC18 session.")
        visited.add(index)
        folder = folders[index]
        name = " / ".join([*parent, folder["name"]])
        members = []
        flattened.append((name, members))
        for item in folder["members"]:
            if "Bookmark" in item:
                members.append(save_favorite(item["Bookmark"]))
            elif "Group" in item:
                members.extend(visit(item["Group"], [*parent, folder["name"]]))
        return members

    for item in session.get("order", []):
        if "Group" in item:
            visit(item["Group"], [])
        elif "Bookmark" in item:
            save_favorite(item["Bookmark"])
    children = {
        item["Group"] for folder in folders for item in folder["members"] if "Group" in item
    }
    for index in range(len(folders)):
        if index not in visited and index not in children:
            visit(index, [])
    if len(visited) != len(folders):
        raise ValueError("The RC18 session contains groups outside its ordered tree.")
    for route in favorites:
        save(route)
    for name, members in flattened:
        add_group(name, members)

    startup_group = None
    if start_with_tabs and not session["tabs"]:
        raise ValueError("The active RC18 workspace has no tabs to show at startup.")
    if include_tabs or start_with_tabs:
        spaces = [(session.get("desk", {}), session["tabs"])]
        spaces.extend((space["style"], space["tabs"]) for space in session.get("others", []))
        # RC18 stores the active workspace's tabs at the top level, even when its index is later.
        for index, (style, tabs) in enumerate(spaces):
            if tabs:
                name = style.get("name") or "Open tabs"
                group = add_group(name, [save(tab["route"]) for tab in tabs])
                if index == 0 and start_with_tabs:
                    startup_group = group

    if len(channels) > MAX_BOOKMARKS or len(membership) > MAX_GROUPS:
        raise ValueError(
            f"The result exceeds the bar's capacity of {MAX_BOOKMARKS} bookmarks "
            f"or {MAX_GROUPS} groups. No settings were generated."
        )
    settings = {"bookmarks": bookmarks, "bookmarkGroups": groups}
    if startup_group is not None:
        settings["bookmarkGroupOnStart"] = startup_group
    return settings


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("session", type=Path, help="RC18 session or export JSON")
    parser.add_argument("--config", type=Path, help="Current PhoeCord config.toml to merge from")
    parser.add_argument("--include-tabs", action="store_true", help="Save old tabs as bookmarks")
    parser.add_argument(
        "--start-with-tabs", action="store_true",
        help="Save old tabs and select the active workspace's group when the bookmark bar opens",
    )
    parser.add_argument(
        "--plugin-list", action="store_true",
        help="Print a file for PhoeCord's plugin-list import instead of two config settings",
    )
    parser.add_argument("--output", type=Path, help="Write UTF-8 output to a new file")
    args = parser.parse_args()
    try:
        with args.session.open("rb") as file:
            payload = file.read(MAX_EXPORT_BYTES + 1)
        if len(payload) > MAX_EXPORT_BYTES:
            raise ValueError("The RC18 session exceeds the export size limit.")
        session = json.loads(payload)
        existing = {}
        if args.config is not None:
            with args.config.open("rb") as file:
                existing = tomllib.load(file).get("plugins", {}).get("channel_tabs", {})
        values = convert(session, existing, args.include_tabs, args.start_with_tabs)
        lines = []
        if args.plugin_list:
            lines.extend(["phoecord_plugins = 1", "", "[plugins.channel_tabs]"])
            values = import_values(values)
        for key, items in values.items():
            literal = json.dumps(items, ensure_ascii=False).replace("\x7f", r"\u007f")
            lines.append(f"{key} = {literal}")
        text = "\n".join(lines) + "\n"
        if args.plugin_list and len(text.encode("utf-8")) > MAX_IMPORT_BYTES:
            raise ValueError("The generated settings exceed the PhoeCord plugin-list file size limit.")
        if args.output is None:
            sys.stdout.reconfigure(encoding="utf-8")
            sys.stdout.write(text)
        else:
            with args.output.open("x", encoding="utf-8") as file:
                file.write(text)
    except (OSError, ValueError, KeyError, TypeError, AttributeError) as error:
        parser.exit(1, f"Could not convert ChannelTabs settings: {error}\n")


if __name__ == "__main__":
    main()
