import { test } from "node:test";
import assert from "node:assert/strict";
import { mirrored } from "./mirror.ts";

test("a release file has its copy on our site, other links have none", () => {
  const at = "/releases/download/v1.6.20/";
  for (const name of ["PhoeCord_1.6.20_x64-setup.exe", "PhoeCord_1.6.20_aarch64.dmg", "PhoeCord_1.6.20_amd64.deb", "PhoeCord_1.6.20_x86_64.rpm",
    "phoecord-v1.6.20-linux-x86_64.tar.gz", "PhoeCord_1.6.25_x86_64.AppImage"]) assert.equal(mirrored(`https://github.com/Nanda070/phoecord${at}${name}`), at + name);
  assert.equal(mirrored(`https://github.com/Nanda070/phoecord${at}phoecord-v1.6.20-windows-x86_64.zip`), null);
  assert.equal(mirrored("https://github.com/Nanda070/phoecord/releases/latest"), null);
});
