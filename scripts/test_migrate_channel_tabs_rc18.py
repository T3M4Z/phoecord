#!/usr/bin/env python3

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import tomllib
import unittest

from migrate_channel_tabs_rc18 import convert, MAX_BOOKMARKS


class Migration(unittest.TestCase):
    def test_merge_a_nested_group_and_tabs_with_an_existing_config(self):
        source = {
            "version": 9,
            "favorites": [
                {"guild": 1, "channel": 2},
                {"guild": None, "channel": 3},
                {"guild": 1, "channel": 5},
            ],
            "groups": [
                {"name": "Проект 🎨", "members": [{"Bookmark": 0}, {"Group": 1}, {"Bookmark": 2}]},
                {"name": "DMs", "members": [{"Divider": 2}, {"Bookmark": 1}]},
            ],
            "order": [{"Group": 0}],
            "tabs": [{"route": {"guild": None, "channel": 4}}],
        }
        with tempfile.TemporaryDirectory() as directory:
            export = Path(directory) / "rc18.json"
            export.write_text(json.dumps(source), encoding="utf-8")
            config = Path(directory) / "config.toml"
            config.write_text(
                '[plugins.channel_tabs]\nbookmarkBar = false\n'
                'bookmarks = ["https://discord.com/channels/1/2 | Keep this name"]\n'
                'bookmark_groups = ["Existing = 2"]\n',
                encoding="utf-8",
            )
            tool = Path(__file__).with_name("migrate_channel_tabs_rc18.py")
            result = subprocess.run(
                [sys.executable, str(tool), str(export), "--config", str(config), "--include-tabs"],
                check=True, capture_output=True, encoding="utf-8",
            )
            settings = tomllib.loads(result.stdout)
            output = Path(directory) / "channel-tabs-import.toml"
            command = [
                sys.executable, str(tool), str(export), "--config", str(config),
                "--include-tabs", "--plugin-list", "--output", str(output),
            ]
            subprocess.run(command, check=True, capture_output=True)
            saved = output.read_text(encoding="utf-8")
            self.assertEqual(tomllib.loads(saved), {
                "phoecord_plugins": 1,
                "plugins": {"channel_tabs": settings},
            })
            retry = subprocess.run(command, capture_output=True)
            self.assertNotEqual(retry.returncode, 0)
            self.assertEqual(output.read_text(encoding="utf-8"), saved)
        self.assertEqual(settings["bookmarks"], [
            "https://discord.com/channels/1/2 | Keep this name", "@me/3", "1/5", "@me/4",
        ])
        self.assertEqual(
            settings["bookmarkGroups"],
            ["Existing = 2", "Проект 🎨 = 2, 3, 5", "Проект 🎨 / DMs = 3", "Open tabs = 4"],
        )
        self.assertEqual(convert(source, settings, True), settings)
        settings["bookmarkGroups"][1] = "Проект 🎨 = discord://-/channels/1/2, 3, 5"
        self.assertEqual(convert(source, settings, True), settings)

    def test_refuse_to_truncate_data(self):
        session = {
            "version": 9,
            "favorites": [{"guild": 1, "channel": n} for n in range(1, MAX_BOOKMARKS + 2)],
        }
        with self.assertRaisesRegex(ValueError, "exceeds the bar's capacity"):
            convert(session, {}, False)

    def test_refuse_a_dangling_favorite_reference(self):
        session = {
            "version": 9,
            "groups": [{"name": "Invalid", "members": [{"Bookmark": -1}]}],
            "order": [{"Group": 0}],
        }
        with self.assertRaisesRegex(ValueError, "Invalid bookmark reference"):
            convert(session, {}, False)

    def test_refuse_a_cycle_in_nested_groups(self):
        session = {
            "version": 9,
            "groups": [
                {"name": "A", "members": [{"Group": 1}]},
                {"name": "B", "members": [{"Group": 0}]},
            ],
            "order": [{"Group": 0}],
        }
        with self.assertRaisesRegex(ValueError, "Invalid group reference"):
            convert(session, {}, False)


if __name__ == "__main__":
    unittest.main()
