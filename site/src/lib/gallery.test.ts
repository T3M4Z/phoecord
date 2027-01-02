import { test } from "node:test";
import assert from "node:assert/strict";
import { readGallery } from "./gallery.ts";

const good = { number: 12, kind: "banner", file: "gallery/0a1b2c3d.gif", post: "https://discord.com/channels/1/2" };

test("reads the gallery, newest first as the file has it", () => {
  const items = readGallery({ version: 1, items: [good, { ...good, number: 3, kind: "profile" }] });
  assert.deepEqual(items?.map((i) => [i.number, i.kind]), [[12, "banner"], [3, "profile"]]);
  assert.equal(items?.[0].src, "https://raw.githubusercontent.com/phoecord/phoecord-banners/main/gallery/0a1b2c3d.gif");
});

test("leaves out an item that is not one", () => {
  const bad = [
    null,
    { ...good, number: "12" },
    { ...good, kind: "avatar" },
    { ...good, file: "gallery/../x.png" },
    { ...good, file: "https://example.com/x.png" },
    { ...good, post: "javascript:alert(1)" },
  ];
  assert.deepEqual(readGallery({ version: 1, items: bad }), []);
});

test("keeps a picture that has no post yet", () => {
  assert.equal(readGallery({ version: 1, items: [{ ...good, post: undefined }] })?.length, 1);
});

test("says when a file is not a gallery", () => {
  for (const data of [null, "404: Not Found", {}, { version: 2, items: [] }, { version: 1 }]) assert.equal(readGallery(data), null);
});
