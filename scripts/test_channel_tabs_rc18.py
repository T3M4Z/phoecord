"""Offline checks for the RC18 evidence summary."""
import unittest

from check_channel_tabs_rc18 import BUILD, summarize


def line(message, pid=7):
    return f"[10.001] [pid {pid}] {message}\n"


class IntegrationLog(unittest.TestCase):
    def test_transport_precedes_client_build_but_not_a_later_launch(self):
        lines = [line("phoecord-loader 1.4.0 started in private"),
                 line("launched with transport proxy"),
                 line("client build: version 2.0.101989 .text sha256 private"),
                 line(BUILD)]
        self.assertEqual(summarize(lines, 7)["requested proxy"], 1)
        self.assertEqual(summarize(lines + [line("client build: version 2")], 7),
                         {"client build marker": 1})

    def test_registration_before_mount_and_unrelated_server_failure(self):
        counts = summarize([
            line("context menu: server menu off (private)"),
            line("context menu: hooked (message, user, channel); plugin entries show there"),
            line("channel tabs: registered paired chat renders"),
            line(BUILD),
            line("settings page: hooked (sidebar section, not yet live-tested)"),
        ], 7)
        self.assertEqual(counts["RC18 build"], 1)
        self.assertEqual(counts["user hooked"], 1)
        self.assertEqual(counts["channel hooked"], 1)
        self.assertEqual(counts["server off"], 1)
        self.assertEqual(counts["settings hooked"], 1)
        self.assertEqual(counts["tabs mounted"], 0)
        self.assertEqual(counts["channel some rows"], 0)

    def test_pid_reuse_mixed_logs_and_partial_hook_line(self):
        counts = summarize([
            line(BUILD),
            line("context menu: user menu off (old)"),
            line("phoecord-loader 1.4.0 started in private"),
            line("context menu: hooked"),
            line("context menu: hooked (user); plugin entries show there", 9),
            line(BUILD, 9),
        ], 7)
        self.assertEqual(counts, {"start marker": 1, "hook list unparsed": 1})

    def test_rows_are_not_clicks_and_private_fields_do_not_escape(self):
        counts = summarize([
            line("context menu: channel menu: 0 entr(y/ies) appended at a separator into Vec 0x123"),
            line("context menu: 2 PhoeCord entr(y/ies) appended to a user menu section [private]"),
            line("context menu: user menu: a finished Vec 0x123 got no PhoeCord entries: private"),
            line("ui check after 45 s: private; menu hooks entered: message build 1, user builder 2, "
                 "rows passes 3, MenuItem grow 4, push helpers 5, server record pass 0"),
        ], 7)
        self.assertEqual(counts["channel zero rows"], 1)
        self.assertEqual(counts["user some rows"], 1)
        self.assertEqual(counts["user skipped"], 1)
        self.assertEqual(counts["sample user builder"], 2)
        self.assertEqual(counts["tabs menu click"], 0)
        self.assertNotIn("private", str(counts))
        self.assertNotIn("0x123", str(counts))
