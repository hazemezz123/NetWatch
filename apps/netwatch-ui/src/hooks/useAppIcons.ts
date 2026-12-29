import { useEffect, useReducer } from "react";
import { getAppIcon } from "../lib/backend";
import { getCachedIcon, loadAppIcon } from "../lib/iconCache";
import type { AppRow } from "../lib/rows";

/**
 * Lazily request icons for the rows currently on screen. Each executable is
 * asked for at most once per session (the cache lives in `iconCache`), and a
 * re-render is triggered as icons arrive.
 */
export function useAppIcons(rows: AppRow[]): (key: string) => string | null {
  const [, bumpVersion] = useReducer((version: number) => version + 1, 0);

  useEffect(() => {
    let active = true;
    for (const row of rows) {
      if (!row.hasIcon) continue;
      if (getCachedIcon(row.key) !== undefined) continue;
      void loadAppIcon(row.key, getAppIcon).then(() => {
        if (active) bumpVersion();
      });
    }
    return () => {
      active = false;
    };
  }, [rows]);

  return (key: string) => getCachedIcon(key) ?? null;
}
