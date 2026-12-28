import { test } from "node:test";
import assert from "node:assert/strict";

/** What a fresh copy of the module reads when GitHub answers `reply`. */
let copy = 0;
async function read(reply: () => Response) {
  const real = globalThis.fetch;
  globalThis.fetch = async () => reply();
  try {
    const m: typeof import("./community.ts") = await import(`./community.ts?copy=${copy++}`);
    return await m.communityPlugins();
  } finally {
    globalThis.fetch = real;
  }
}

test("the catalog's plugins are read, one whose link leads elsewhere is left out", async () => {
  const good = { id: "a", name: "A", description: "Does a.", repo: "https://github.com/you/a" };
  const found = await read(() => Response.json({ schema: 1, plugins: [good, { ...good, repo: "javascript:alert(1)" }] }));
  assert.deepEqual(found.map((p) => p.repo), [good.repo]);
});

test("without GitHub's answer the page has no community plugins, and the build goes on", async () => {
  assert.deepEqual(await read(() => new Response("", { status: 500 })), []);
  assert.deepEqual(await read(() => new Response("[")), []);
});
