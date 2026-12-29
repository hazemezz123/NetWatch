export type IconFetcher = (key: string) => Promise<string | null>;

const cache = new Map<string, string | null>();
const inflight = new Map<string, Promise<string | null>>();

/** `undefined` means "not loaded yet"; `null` means "no icon available". */
export function getCachedIcon(key: string): string | null | undefined {
  return cache.get(key);
}

/**
 * Load an app icon at most once per key. Concurrent callers share the same
 * request, and both `null` results and failures are cached as `null` so a
 * missing icon never triggers repeated IPC calls.
 */
export function loadAppIcon(key: string, fetcher: IconFetcher): Promise<string | null> {
  if (cache.has(key)) return Promise.resolve(cache.get(key) ?? null);
  const pending = inflight.get(key);
  if (pending) return pending;

  let request: Promise<string | null>;
  try {
    request = Promise.resolve(fetcher(key));
  } catch {
    request = Promise.resolve(null);
  }

  const settled = request.then(
    (uri) => {
      const value = uri ?? null;
      cache.set(key, value);
      inflight.delete(key);
      return value;
    },
    () => {
      cache.set(key, null);
      inflight.delete(key);
      return null;
    },
  );

  inflight.set(key, settled);
  return settled;
}

export function clearIconCache(): void {
  cache.clear();
  inflight.clear();
}
