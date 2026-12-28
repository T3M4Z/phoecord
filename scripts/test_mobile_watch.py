#!/usr/bin/env python3
"""Tests of `mobile_watch.py`: python scripts/test_mobile_watch.py"""

import json
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mobile_watch as watch  # noqa: E402

ANDROID, IOS = watch.PLATFORMS["android"], watch.PLATFORMS["ios"]


class Watch(unittest.TestCase):
    def test_the_version_is_read_from_the_play_store_page(self):
        page = 'x,null,[[["359.24 - Stable"]],[[[36]],[[[24,"7.0"]]]]],null'
        self.assertEqual(watch.android_version(page), "359.24")
        self.assertEqual(watch.android_version('[[["360.5"]]'), "360.5")

    def test_a_page_without_one_clear_version_gives_none(self):
        for page in ["", '[[["Varies with device"]]', '[[["359.24"]] [[["360.1"]]']:
            self.assertIsNone(watch.android_version(page), page)

    def test_the_version_is_read_from_apples_answer(self):
        app = {"bundleId": watch.IOS_APP, "version": "359.1", "minimumOsVersion": "16.0"}
        self.assertEqual(watch.ios_version(json.dumps({"resultCount": 1, "results": [app]})), "359.1")
        for wrong in [
            {"results": []},
            {"results": [{**app, "bundleId": "com.other"}]},
            {"results": [{**app, "version": "359.1; echo"}]},
            {"results": [{**app, "version": 359}]},
            {},
            [],
        ]:
            self.assertIsNone(watch.ios_version(json.dumps(wrong)), wrong)
        self.assertIsNone(watch.ios_version("<html>"))

    def test_only_a_listed_version_counts_as_tried(self):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "tried.txt")
            with open(path, "w", encoding="utf-8") as f:
                f.write("# 360.1: not this\n359.24  # emulator\n")
            self.assertTrue(watch.tried("359.24", path))
            self.assertFalse(watch.tried("360.1", path))
            self.assertFalse(watch.tried("359.2", path))

    def test_the_lists_are_there(self):
        self.assertTrue(watch.tried("359.24", os.path.join(watch.SIGNATURES, ANDROID["tried"])))
        self.assertTrue(watch.tried("359.1", os.path.join(watch.SIGNATURES, IOS["tried"])))

    def test_the_title_is_read_back(self):
        for p in (ANDROID, IOS):
            for known in (True, False):
                r = watch.report(p, "360.5", known)
                back = watch.closed(r["title"])
                self.assertEqual(back, {"version": "360.5", "name": p["name"], "works": p["works"]})
        # The issues of before the iPhone was watched too.
        self.assertEqual(watch.closed("Discord build 359.24 (Android): PhoeCord works")["name"], "Android")
        for title in ["Discord build 2.0.102223 (macOS): 1/2", "a Discord build 360.5 (Android):", ""]:
            self.assertEqual(watch.closed(title)["version"], "", title)

    def test_the_same_number_on_both_phones_is_two_builds(self):
        self.assertNotEqual(watch.report(ANDROID, "360.5", False)["prefix"], watch.report(IOS, "360.5", False)["prefix"])

    def test_a_strange_version_is_refused(self):
        for p in (ANDROID, IOS):
            with self.assertRaises(SystemExit):
                watch.report(p, "360.5; echo", False)


if __name__ == "__main__":
    unittest.main()
