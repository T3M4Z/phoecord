#!/usr/bin/env python3

import json
import os
from pathlib import Path
import select
import subprocess
import sys
import tempfile
import time
import tomllib
import unittest

from migrate_channel_tabs_rc18 import convert, import_values, MAX_BOOKMARKS, MAX_GROUPS, MAX_RC18_GROUPS


PHOECORD_CLI = os.environ.get("PHOECORD_TEST_CLI")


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

    def test_group_capacity_counts_only_names_the_bar_can_show(self):
        source = {
            "version": 9,
            "groups": [{"name": "New", "members": []}],
        }
        unusable = [f"{'Long' * 25} {i} = 2" for i in range(MAX_GROUPS)]
        settings = convert(source, {"bookmarkGroups": unusable}, False)
        self.assertEqual(settings["bookmarkGroups"], [*unusable, "New = "])

        source["groups"][0]["name"] = "Broken\x01Name"
        with self.assertRaisesRegex(ValueError, "contains a control character"):
            convert(source, {}, False)

    def test_refuse_conflicting_routes_for_the_same_channel(self):
        source = {"version": 9, "favorites": [{"guild": 1, "channel": 2}]}
        for bookmark in ("8/2/Old server", "https://discord.com/channels/@me/2/7 | Friend"):
            with self.subTest(bookmark=bookmark):
                with self.assertRaisesRegex(ValueError, "Channel 2 has conflicting"):
                    convert(source, {"bookmarks": [bookmark]}, False)
        source["favorites"].append({"guild": None, "channel": 2})
        with self.assertRaisesRegex(ValueError, "Channel 2 has conflicting"):
            convert(source, {}, False)

    def test_long_groups_of_pasted_links_fit_in_the_import_file(self):
        first = 1000000000000000000
        channels = range(first, first + MAX_BOOKMARKS)
        links = [f"https://discord.com/channels/1/{channel}" for channel in channels]
        existing = {
            "bookmarks": links,
            "bookmarkGroups": [f"Work = {', '.join(links)}"],
        }
        source = {"version": 9}
        settings = convert(source, existing, False)
        compacted = import_values(settings)
        self.assertEqual(compacted["bookmarks"], links)
        self.assertEqual(compacted["bookmarkGroups"], [
            f"Work = {', '.join(map(str, channels))}",
        ])
        self.assertEqual(settings["bookmarkGroups"], existing["bookmarkGroups"])

    def test_import_the_edited_bookmark_order_and_append_unlisted_roots(self):
        source = {
            "version": 9,
            "favorites": [{"guild": 1, "channel": n} for n in (2, 3, 4)],
            "groups": [{"name": "Design", "members": [{"Bookmark": 1}]}],
            "order": [{"Bookmark": 2}, {"Divider": 2}, {"Group": 0}],
        }
        settings = convert(source, {}, False)
        self.assertEqual(settings["bookmarks"], ["1/4", "1/3", "1/2"])
        self.assertEqual(settings["bookmarkGroups"], ["Design = 3"])

    def test_select_the_active_workspace_group_after_resolving_a_name_collision(self):
        source = {
            "version": 9,
            "current": 1,
            "desk": {"name": "Work"},
            "tabs": [{"route": {"guild": 1, "channel": 2}}],
            "others": [{"style": {"name": "Chat"}, "tabs": [{"route": {"guild": None, "channel": 3}}]}],
        }
        existing = {
            "bookmarks": ["@me/4/Friend"],
            "bookmarkGroups": ["Work = 4"],
            "bookmarkGroupOnStart": "Work",
        }
        self.assertNotIn("bookmarkGroupOnStart", convert(source, existing, True))
        converted = convert(source, existing, False, start_with_tabs=True)
        self.assertEqual(converted["bookmarkGroupOnStart"], "Work (2)")
        self.assertEqual(converted["bookmarkGroups"], ["Work = 4", "Work (2) = 2", "Chat = 3"])
        self.assertEqual(convert(source, converted, False, start_with_tabs=True), converted)

    def test_import_shelves_in_logical_workspace_and_bookmark_order(self):
        source = {
            "version": 9,
            "current": 1,
            "desk": {"name": "Work"},
            "others": [{"style": {"name": "Studio"}}, {"style": {"name": "Chat"}}],
            "favorites": [{"guild": 1, "channel": n} for n in range(2, 8)],
            "groups": [
                {"name": "Project", "members": [{"Bookmark": 1}, {"Group": 1}]},
                {"name": "Details", "members": [{"Bookmark": 2}]},
            ],
            "order": [{"Bookmark": 4}, {"Group": 0}, {"Divider": 7}, {"Bookmark": 0}, {"Bookmark": 3}],
            "local": [
                [{"Bookmark": 0}, 0], [{"Group": 0}, 1], [{"Bookmark": 4}, 1],
                [{"Divider": 7}, 0], [{"Bookmark": 5}, 2],
            ],
        }
        base = convert(source, {}, False)
        settings = convert(source, {}, False, include_shelves=True)
        self.assertEqual(settings["bookmarks"], ["1/6", "1/3", "1/4", "1/2", "1/5", "1/7"])
        self.assertEqual(base["bookmarkGroups"], ["Project = 3, 4", "Project / Details = 4"])
        self.assertEqual(settings["bookmarkGroups"], [
            *base["bookmarkGroups"], "Shared bookmarks = 5", "Bookmarks / Studio = 2",
            "Bookmarks / Work = 6, 3, 4", "Bookmarks / Chat = 7",
        ])
        self.assertEqual(convert(source, settings, False, include_shelves=True), settings)
        full = {"bookmarkGroups": [f"Existing {i} = 2" for i in range(MAX_GROUPS)]}
        with self.assertRaisesRegex(ValueError, "exceeds the bar's capacity"):
            convert(source, full, False, include_shelves=True)
        source["local"].append([{"Bookmark": 1}, 0])
        with self.assertRaisesRegex(ValueError, "Invalid owner"):
            convert(source, {}, False, include_shelves=True)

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

    def test_select_the_active_rc18_shelf_on_startup(self):
        source = {
            "version": 9,
            "current": 1,
            "desk": {"name": "Work"},
            "others": [{"style": {"name": "Studio"}}],
            "shelf": "Shared",
            "favorites": [{"guild": 1, "channel": n} for n in (2, 3, 4)],
            "order": [{"Bookmark": 2}, {"Bookmark": 1}, {"Bookmark": 0}],
            "local": [[{"Bookmark": 0}, 0], [{"Bookmark": 2}, 1]],
        }
        cases = [
            (None, "Shared bookmarks", "3"),
            ("Local", "Bookmarks / Work", "4"),
            ("Combined", "Shared and local / Work", "4, 3"),
        ]
        for mode, name, members in cases:
            with self.subTest(mode=mode):
                settings = convert(
                    {**source, "prefs": {"mode": mode}}, {}, False, start_with_shelf=True,
                )
                self.assertEqual(settings["bookmarkGroupOnStart"], name)
                self.assertIn(f"{name} = {members}", settings["bookmarkGroups"])
        empty = convert(
            {**source, "local": [], "prefs": {"mode": "Local"}},
            {}, False, start_with_shelf=True,
        )
        self.assertIn("Bookmarks / Work = ", empty["bookmarkGroups"])
        with self.assertRaisesRegex(ValueError, "Choose one startup group option"):
            convert(source, {}, False, start_with_tabs=True, start_with_shelf=True)

    def test_import_shelves_and_tabs_alongside_all_rc18_groups(self):
        workspaces = [
            {"style": {"name": f"Workspace {i + 1}"},
             "tabs": [{"route": {"guild": 1, "channel": 100 + i}}]}
            for i in range(12)
        ]
        session = {
            "version": 9,
            "desk": workspaces[0]["style"],
            "tabs": workspaces[0]["tabs"],
            "others": workspaces[1:],
            "favorites": [{"guild": 1, "channel": i + 2} for i in range(MAX_RC18_GROUPS)],
            "groups": [{"name": f"Group {i + 1}", "members": [{"Bookmark": i}]}
                       for i in range(MAX_RC18_GROUPS)],
            "local": [[{"Group": i}, i] for i in range(len(workspaces))],
        }
        settings = convert(session, {}, True, include_shelves=True)
        self.assertEqual(len(settings["bookmarkGroups"]), MAX_RC18_GROUPS + 2 * len(workspaces) + 1)
        self.assertIn("Bookmarks / Workspace 12 = 13", settings["bookmarkGroups"])
        self.assertIn("Workspace 12 = 111", settings["bookmarkGroups"])

    @unittest.skipUnless(PHOECORD_CLI, "set PHOECORD_TEST_CLI to test the real importer")
    def test_import_the_converted_file_with_phoecord(self):
        source = {
            "version": 9,
            "desk": {"name": "Work"},
            "shelf": "Combined",
            "tabs": [{"route": {"guild": 1, "channel": 2}}],
            "favorites": [{"guild": 1, "channel": 5}, {"guild": 1, "channel": 6}],
            "local": [[{"Bookmark": 0}, 0]],
        }
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            session = root / "rc18.json"
            session.write_text(json.dumps(source), encoding="utf-8")
            config = root / "config.toml"
            config.write_text(
                '[plugins.channel_tabs]\nenabled = false\nbookmarkBar = false\n'
                'bookmarks = ["@me/4/Friend"]\nbookmark_groups = ["Work = 4"]\n'
                'bookmark_group_on_start = "Work"\n'
                '[plugins.clear_urls]\nenabled = true\n',
                encoding="utf-8",
            )
            saved_config = config.read_bytes()
            plugin_list = root / "channel-tabs-import.toml"
            converter = Path(__file__).with_name("migrate_channel_tabs_rc18.py")
            subprocess.run(
                [
                    sys.executable, converter, session, "--config", config,
                    "--start-with-tabs", "--include-shelves", "--plugin-list", "--output", plugin_list,
                ],
                check=True, capture_output=True,
            )
            command = [Path(PHOECORD_CLI).resolve(), "plugins", "import"]
            env = {**os.environ, "PHOECORD_CONFIG": str(config), "PHOECORD_DATA": str(root / "data")}
            declined = subprocess.run([*command, plugin_list], env=env, input=b"", capture_output=True)
            self.assertNotEqual(declined.returncode, 0)
            self.assertEqual(config.read_bytes(), saved_config)

            subprocess.run([*command, plugin_list, "--yes"], env=env, check=True, capture_output=True)
            applied_config = config.read_bytes()
            subprocess.run([*command, plugin_list, "--yes"], env=env, check=True, capture_output=True)
            self.assertEqual(config.read_bytes(), applied_config)
            plugins = tomllib.loads(config.read_text(encoding="utf-8"))["plugins"]

            shelf_list = root / "rc18-startup-shelf.toml"
            subprocess.run(
                [
                    sys.executable, converter, session, "--config", config,
                    "--start-with-shelf", "--plugin-list", "--output", shelf_list,
                ],
                check=True, capture_output=True,
            )
            subprocess.run(
                [*command, shelf_list, "--yes"], env=env, check=True, capture_output=True,
            )
            with_shelf = tomllib.loads(config.read_text(encoding="utf-8"))["plugins"]

        self.assertTrue(plugins["clear_urls"]["enabled"])
        self.assertEqual(plugins["channel_tabs"], {
            "enabled": False,
            "bookmarkBar": False,
            "bookmarks": ["@me/4/Friend", "1/5", "1/6", "1/2"],
            "bookmarkGroups": [
                "Work = 4", "Shared bookmarks = 6", "Bookmarks / Work = 5", "Work (2) = 2",
            ],
            "bookmarkGroupOnStart": "Work (2)",
        })
        self.assertEqual(with_shelf["clear_urls"], plugins["clear_urls"])
        self.assertEqual(with_shelf["channel_tabs"], {
            **plugins["channel_tabs"],
            "bookmarkGroups": [
                *plugins["channel_tabs"]["bookmarkGroups"], "Shared and local / Work = 5, 6",
            ],
            "bookmarkGroupOnStart": "Shared and local / Work",
        })

    @unittest.skipUnless(PHOECORD_CLI and os.name == "posix", "requires the real CLI and a terminal")
    def test_import_reads_settings_again_after_interactive_confirmation(self):
        import pty

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            config = root / "config.toml"
            plugin_list = root / "channel-tabs-import.toml"
            plugin_list.write_text(
                'phoecord_plugins = 1\n[plugins.channel_tabs]\nbookmarkGroups = ["Work = 2"]\n',
                encoding="utf-8",
            )
            command = [Path(PHOECORD_CLI).resolve(), "--lang", "en", "plugins", "import", plugin_list]
            env = {**os.environ, "PHOECORD_CONFIG": str(config), "PHOECORD_DATA": str(root / "data")}
            for group in ("Old = 2", "Edited = 2", "Work = 2"):
                with self.subTest(group=group):
                    config.write_text(
                        '[plugins.channel_tabs]\nbookmarkGroups = ["Old = 2"]\n',
                        encoding="utf-8",
                    )
                    updated = (
                        f'[plugins.channel_tabs]\nbookmarkGroups = ["{group}"]\n'
                        '[plugins.clear_urls]\nenabled = true\n'
                    ).encode("utf-8")
                    terminal, stdin = pty.openpty()
                    try:
                        with subprocess.Popen(command, env=env, stdin=stdin, stdout=subprocess.PIPE,
                                              stderr=subprocess.STDOUT) as process:
                            try:
                                output = b""
                                deadline = time.monotonic() + 10
                                while b"[y/N]" not in output:
                                    remaining = max(0, deadline - time.monotonic())
                                    readable, _, _ = select.select([process.stdout], [], [], remaining)
                                    self.assertTrue(readable, output)
                                    chunk = os.read(process.stdout.fileno(), 4096)
                                    self.assertTrue(chunk, output)
                                    output += chunk
                                config.write_bytes(updated)
                                os.write(terminal, b"y\n")
                                rest, _ = process.communicate(timeout=10)
                            finally:
                                if process.poll() is None:
                                    process.kill()
                    finally:
                        os.close(terminal)
                        os.close(stdin)
                    output += rest
                    if group == "Edited = 2":
                        self.assertNotEqual(process.returncode, 0, output)
                        self.assertIn(b"Plugin settings changed during confirmation", output)
                    else:
                        self.assertEqual(process.returncode, 0, output)
                    if group == "Old = 2":
                        plugins = tomllib.loads(config.read_text(encoding="utf-8"))["plugins"]
                        self.assertEqual(plugins["channel_tabs"]["bookmarkGroups"], ["Work = 2"])
                        self.assertTrue(plugins["clear_urls"]["enabled"])
                    else:
                        self.assertEqual(config.read_bytes(), updated)


if __name__ == "__main__":
    unittest.main()
