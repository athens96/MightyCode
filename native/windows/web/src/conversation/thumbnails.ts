// MC-298 step 5: the pictures already read from the host for the transcript's thumbnails, by hash (a data URL, or null once the
// host has none). Least recently used first out, at most `maximumThumbnails` of them and `maximumThumbnailBytes` of data URLs
// (a picture's data URL can be megabytes; 64 of them were unbounded before).

export const maximumThumbnails = 64;
export const maximumThumbnailBytes = 24 * 1024 * 1024;

const thumbnails = new Map<string, string | null>();
let bytes = 0;

const sizeOf = (value: string | null) => (value === null ? 0 : value.length * 2);

/** The picture read for `hash`, if kept (and now the most recently used). */
export function keptThumbnail(hash: string): string | null | undefined {
  const value = thumbnails.get(hash);
  if (value === undefined) return undefined;
  thumbnails.delete(hash);
  thumbnails.set(hash, value);
  return value;
}

/** Keeps the picture read for `hash`, letting the least recently used go past the caps (the newest always stays). */
export function keepThumbnail(hash: string, value: string | null): void {
  const before = thumbnails.get(hash);
  if (before !== undefined) {
    bytes -= sizeOf(before);
    thumbnails.delete(hash);
  }
  thumbnails.set(hash, value);
  bytes += sizeOf(value);
  while (thumbnails.size > 1 && (thumbnails.size > maximumThumbnails || bytes > maximumThumbnailBytes)) {
    const oldest = thumbnails.keys().next().value as string;
    bytes -= sizeOf(thumbnails.get(oldest) ?? null);
    thumbnails.delete(oldest);
  }
}

export function thumbnailStats(): { entries: number; bytes: number } {
  return { entries: thumbnails.size, bytes };
}

export function clearThumbnails(): void {
  thumbnails.clear();
  bytes = 0;
}
