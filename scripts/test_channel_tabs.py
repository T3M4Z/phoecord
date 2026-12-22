"""Offline diagnostic tests. Run with python -m unittest discover -s scripts -p test_channel_tabs.py."""

import contextlib
import io
import tempfile
import unittest
from pathlib import Path

import check_channel_tabs as check


class Diagnostics(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.path = Path(tmp.name) / "report"
        self.output = io.StringIO()
        redirect = contextlib.redirect_stdout(self.output)
        redirect.__enter__()
        self.addCleanup(redirect.__exit__, None, None, None)

    def test_menu_pipeline_keeps_pre_registration_hooks_and_never_echoes_labels(self):
        messages = [
            "client build: version 2",
            "context menu: hooked (message, user, channel); plugin entries show there",
            "channel tabs: registered paired chat renders",
            "settings page: hooked (sidebar section)",
            "context menu: user menu: the Vec holds no anchor record (private label)",
            "channel tabs: native entries registered (source=local fallback)",
            "channel tabs: channel menu entry appended",
            "channel tabs: native entry clicked private label",
        ]
        lines = [f"[1.000] [pid 9] {m}\n" for m in messages]
        counts = check.events(lines)
        for key in ("user hook", "channel hook", "settings hook", "user anchor missing",
                    "native entries registered (source=local fallback)", "channel menu entry appended"):
            self.assertEqual(counts[key], 1)
        self.assertEqual(counts["native entry clicked"], 0)
        self.assertEqual(counts["user menu entry appended"], 0)
        self.assertEqual(check.events(lines + ["[2.000] [pid 4] client build: version 3"])["user hook"], 0)
        self.path.write_text("".join(lines), encoding="utf-8")
        check.report_log(self.path, False)
        self.assertNotIn("private label", self.output.getvalue())

    def test_build_marker_is_strict_and_local_to_launch(self):
        marker = "[1.000] [pid 1] channel tabs: build "
        build = "1.0.0-rc.11+g123456abcdef"
        self.assertEqual(check.events([marker+build])["build"], build)
        self.assertNotIn("build", check.events([marker+build+" username"]))
        self.assertNotIn("build", check.events([marker+build, "[2.000] [pid 2] client build: version 2"]))

    def test_diagnostics_mode_is_explicit_and_per_launch(self):
        def read(*labels):
            return check.events([f"[1.000] [pid 1] channel tabs: {label}" for label in labels])
        self.assertEqual(read("mounted on app content")["diagnostics"], 0)
        self.assertEqual(read("diagnostics disabled")["diagnostics"], -1)
        counts = read("diagnostics disabled", "diagnostics enabled", "menu opened")
        self.assertEqual(counts["diagnostics"], 1)
        self.assertEqual(counts["menu opened"], 1)
        self.assertEqual(counts["handed off"], 0)

    def test_selection_transfer_and_strokes_are_distinct(self):
        events = ["selection changed", "selection changed", "brush started", "art undo", "art redo", "folders restored", "drop submitted",
                  "transfer applied", "transfer applied private-name"]
        counts = check.events([f"[1.000] [pid 1] channel tabs: {event}" for event in events])
        self.assertEqual(counts["selection changed"], 2)
        for key in ("brush started", "art undo", "art redo", "folders restored", "drop submitted", "transfer applied"):
            self.assertEqual(counts[key], 1)
        self.assertFalse(any("private-name" in key for key in counts))
        self.assertEqual(counts["navigation requested"], 0)

    def test_mouse_stages_do_not_imply_navigation(self):
        counts = check.events([f"[1.000] [pid 1] channel tabs: {label}" for label in check.INPUT_EVENTS])
        self.assertEqual(counts["mouse down on strip"], 1)
        self.assertEqual(counts["tab handler accepted"], 1)
        self.assertFalse(any(counts[k] for k in check.ROUTES))

    def test_app_mount_is_distinct_from_fallback(self):
        counts = check.events(["[1.010] [pid 9] channel tabs: mounted on app content"])
        self.assertEqual(counts["mounted"], 1)
        self.assertEqual(counts["mounted on app content"], 1)
        self.assertEqual(counts["mounted on chat pane"], 0)

    def test_both_targets_required_in_all_languages(self):
        for status, encoding in [("found", "utf-8"), ("найдена", "utf-16"), ("znaleziono", "utf-8-sig")]:
            lines = [f"  {name}  {status}" for name in check.TARGETS]
            self.path.write_text("\n".join(lines), encoding=encoding)
            self.assertTrue(check.report_targets(self.path))
            self.path.write_text(lines[0] + "\n  chat_pane_element_render  не найдена", encoding=encoding)
            self.assertFalse(check.report_targets(self.path))

    def test_early_failure_or_an_uninstalled_hook_prevents_a_stale_success(self):
        lines = [
            "[1.000] [pid 9] channel tabs: registered paired chat renders",
            "[1.010] [pid 9] channel tabs: mounted on chat pane",
        ]
        for name in check.TARGETS:
            failed = f"[1.011] [pid 9] view wrap: {name} off (incompatible)"
            self.assertEqual(check.events(lines + [failed])["off"], 1)
        lines.append("[2.000] [pid 12] phoecord-loader 1.3.8 started in example")
        self.assertEqual(check.events(lines)["mounted"], 0)

    def test_a_spawn_alone_and_a_confirm_without_a_spawn_do_not_count(self):
        lines = [
            "[1.000] [pid 23] channel tabs: registered paired chat renders",
            "[1.002] [pid 23] channel tabs: mounted on chat pane",
            "[1.003] [pid 23] channel tabs: pane observed (initial server)",
            "[1.004] [pid 23] private sample that must stay local",
            "[1.005] [pid 23] channel tabs: navigation confirmed (same server)",
            "[1.006] [pid 23] channel tabs: navigation handed off",
            "[1.007] [pid 24] channel tabs: navigation confirmed (same server)",
            "[1.008] [pid 23] channel tabs: navigation failed or timed out",
        ]
        counts = check.events(lines)
        self.assertEqual(counts["same server"], 0)
        self.assertEqual(counts["other pane changes"], 0)
        self.assertEqual(counts["unconfirmed"], 1)
        for route in check.ROUTES:
            lines += [
                "[2.001] [pid 23] channel tabs: navigation handed off",
                f"[2.002] [pid 23] channel tabs: navigation confirmed ({route})",
            ]
        self.path.write_text("\n".join(lines), encoding="utf-8")
        self.assertFalse(check.report_log(self.path, True))
        lines.append("[3.000] [pid 23] channel tabs: pane observed (same server)")
        self.path.write_text("\n".join(lines), encoding="utf-8")
        self.assertTrue(check.report_log(self.path, True))
        self.assertNotIn("private sample", self.output.getvalue())
        lines.append("[4.000] [pid 29] client build: version 2.0.1")
        self.path.write_text("\n".join(lines), encoding="utf-8")
        self.assertFalse(check.report_log(self.path, False))
