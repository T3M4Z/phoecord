// The banner gallery our Discord bot publishes (phoecord/phoecord-banners), read once per build and
// again by /banners in the browser.
const BASE = "https://raw.githubusercontent.com/phoecord/phoecord-banners/main/";
export const GALLERY = `${BASE}gallery.json`;

export interface GalleryItem {
  number: number;
  kind: "banner" | "profile";
  /** The picture's full address. */
  src: string;
  /** Its post in #banner-gallery, where the button that takes it is; the bot may not have made it yet. */
  post?: string;
}

/** The items of a `gallery.json`, newest first as the file has them; null when it is not one. */
export function readGallery(data: unknown): GalleryItem[] | null {
  const { version, items } = (data ?? {}) as { version?: unknown; items?: unknown };
  if (version !== 1 || !Array.isArray(items)) return null;
  return items.flatMap((item) => {
    const { number, kind, file, post } = (item ?? {}) as Record<string, unknown>;
    const ok = Number.isInteger(number) && (kind === "banner" || kind === "profile")
      && typeof file === "string" && /^gallery\/[\w-]+\.(png|jpg|gif)$/.test(file)
      && (post === undefined || (typeof post === "string" && post.startsWith("https://discord.com/channels/")));
    return ok ? [{ number: number as number, kind, src: BASE + file, post }] : [];
  });
}

let list: Promise<GalleryItem[]> | undefined;

async function read(): Promise<GalleryItem[]> {
  try {
    const res = await fetch(GALLERY, { signal: AbortSignal.timeout(15_000) });
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    const items = readGallery(await res.json());
    if (!items) throw new Error("not a gallery");
    return items;
  } catch (err) {
    // The page is built empty; the browser reads the list again, and so does the next build.
    console.warn(`the banner gallery was not read: ${err}`);
    return [];
  }
}

export const gallery = (): Promise<GalleryItem[]> => (list ??= read());
