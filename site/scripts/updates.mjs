// Puts the files of the latest release beside the built site, under the same paths as on GitHub:
//   dist/releases/download/<tag>/<file>
//   dist/releases/latest/download/SHA256SUMS[.minisig]
// PhoeCord's updater looks here when GitHub can't be reached (crates/phoecord-installer/src/update.rs,
// `mirror_url`), and the download page links to them. Run after `astro build`:
//
//   node scripts/updates.mjs
//
// Every file is checked against SHA256SUMS; PhoeCord checks its signature. A site on GitHub Pages
// may be 1 GB, so only the latest release is here and only what somebody installs from.
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { MIRRORED, MIRRORED_OPTIONAL } from "../src/lib/mirror.ts";

const LATEST = "https://api.github.com/repos/Nanda070/phoecord/releases/latest";
const SUMS = ["SHA256SUMS", "SHA256SUMS.minisig"];

const headers = { Accept: "application/vnd.github+json" };
if (process.env.GITHUB_TOKEN) headers.Authorization = `Bearer ${process.env.GITHUB_TOKEN}`;
const answer = await fetch(LATEST, { headers });
if (!answer.ok) throw new Error(`the latest release: HTTP ${answer.status}`);
const release = await answer.json();

async function get(name) {
  const asset = release.assets.find((a) => a.name === name);
  if (!asset) throw new Error(`${release.tag_name} has no ${name}`);
  const file = await fetch(asset.browser_download_url);
  if (!file.ok) throw new Error(`${name}: HTTP ${file.status}`);
  return Buffer.from(await file.arrayBuffer());
}

const [sums, signature] = await Promise.all(SUMS.map(get));
const listed = new Map(sums.toString("utf8").trim().split("\n").map((line) => line.trim().split(/\s+\*?/).reverse()));
const all_names = release.assets.map((a) => a.name);
const names = all_names.filter((name) => MIRRORED.some((re) => re.test(name)));
if (names.length !== MIRRORED.length) throw new Error(`${release.tag_name} has only ${names.join(", ")}`);
names.push(...all_names.filter((name) => MIRRORED_OPTIONAL.some((re) => re.test(name))));
const files = await Promise.all(names.map(async (name) => {
  const bytes = await get(name);
  if (createHash("sha256").update(bytes).digest("hex") !== listed.get(name)) throw new Error(`${name} is not the file in SHA256SUMS`);
  return [name, bytes];
}));

const all = join("dist/releases/download", release.tag_name);
const latest = "dist/releases/latest/download";
for (const dir of [all, latest]) {
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, SUMS[0]), sums);
  writeFileSync(join(dir, SUMS[1]), signature);
}
for (const [name, bytes] of files) writeFileSync(join(all, name), bytes);
// A release that came out between the build of the pages and now would leave them with old links.
const links = [...readFileSync("dist/download/index.html", "utf8").matchAll(/href="(\/releases\/download\/[^"]+)"/g)];
if (!links.length) throw new Error("the download page has no links to these files");
for (const [, link] of links) if (!existsSync(join("dist", link))) throw new Error(`${link} is not here`);
console.log(`${release.tag_name}: ${files.map(([name, bytes]) => `${name} (${Math.round(bytes.length / 1e6)} MB)`).join(", ")}`);
