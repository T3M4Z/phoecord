// The community plugins of the catalog (phoecord/phoecord-plugins), read once per build.
const LIST = "https://raw.githubusercontent.com/phoecord/phoecord-plugins/main/plugins.json";

export interface CommunityPlugin { name: string; description: string; repo: string }

let list: Promise<CommunityPlugin[]> | undefined;

async function read(): Promise<CommunityPlugin[]> {
  try {
    const res = await fetch(LIST, { signal: AbortSignal.timeout(15_000) });
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    const { plugins } = (await res.json()) as { plugins: CommunityPlugin[] };
    return plugins.filter((p) => p.name && p.description && /^https:\/\/github\.com\//.test(p.repo));
  } catch (err) {
    // The page says then that the catalog has none; the next build, at most a day later, has them.
    console.warn(`the plugin catalog was not read: ${err}`);
    return [];
  }
}

export const communityPlugins = (): Promise<CommunityPlugin[]> => (list ??= read());
