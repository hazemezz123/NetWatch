import { beforeEach, describe, expect, test } from "bun:test";
import { clearIconCache, getCachedIcon, loadAppIcon } from "./iconCache";

describe("iconCache", () => {
  beforeEach(() => {
    clearIconCache();
  });

  test("fetches an icon once and caches the data URI", async () => {
    let calls = 0;
    const fetcher = async (key: string) => {
      calls += 1;
      return `data:image/png;base64,${key}`;
    };

    expect(getCachedIcon("a")).toBeUndefined();
    expect(await loadAppIcon("a", fetcher)).toBe("data:image/png;base64,a");
    expect(getCachedIcon("a")).toBe("data:image/png;base64,a");
    expect(await loadAppIcon("a", fetcher)).toBe("data:image/png;base64,a");
    expect(calls).toBe(1);
  });

  test("deduplicates concurrent requests for the same app", async () => {
    let calls = 0;
    let release!: (value: string | null) => void;
    const fetcher = (_key: string) => {
      calls += 1;
      return new Promise<string | null>((resolve) => {
        release = resolve;
      });
    };

    const p1 = loadAppIcon("dup", fetcher);
    const p2 = loadAppIcon("dup", fetcher);
    expect(calls).toBe(1);
    release("data:image/png;base64,dup");
    expect(await p1).toBe("data:image/png;base64,dup");
    expect(await p2).toBe("data:image/png;base64,dup");
  });

  test("caches null results and failures so each app is asked at most once", async () => {
    let calls = 0;
    const nullFetcher = async () => {
      calls += 1;
      return null;
    };
    expect(await loadAppIcon("missing", nullFetcher)).toBeNull();
    expect(getCachedIcon("missing")).toBeNull();
    expect(await loadAppIcon("missing", nullFetcher)).toBeNull();
    expect(calls).toBe(1);

    let failing = 0;
    const failingFetcher = async (): Promise<string | null> => {
      failing += 1;
      throw new Error("ipc failed");
    };
    expect(await loadAppIcon("broken", failingFetcher)).toBeNull();
    expect(getCachedIcon("broken")).toBeNull();
    expect(await loadAppIcon("broken", failingFetcher)).toBeNull();
    expect(failing).toBe(1);
  });
});
