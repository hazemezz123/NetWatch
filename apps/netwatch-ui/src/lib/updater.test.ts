import { describe, expect, test } from "bun:test";
import {
  availableState,
  checkingState,
  downloadPercent,
  downloadingState,
  errorState,
  formatUpdateDate,
  idleState,
  initialDownloadProgress,
  installingState,
  reduceDownloadProgress,
  upToDateState,
} from "./updater";

describe("updater state helpers", () => {
  test("simple phases use the expected discriminants", () => {
    expect(idleState()).toEqual({ phase: "idle" });
    expect(checkingState()).toEqual({ phase: "checking" });
    expect(upToDateState()).toEqual({ phase: "up-to-date" });
    expect(installingState("1.2.0")).toEqual({ phase: "installing", version: "1.2.0" });
  });

  test("availableState trims version and turns blank notes/date into null", () => {
    expect(
      availableState({
        version: " 1.2.0 ",
        body: "\n  Release notes \n",
        date: " 2026-12-29T12:00:00Z ",
      }),
    ).toEqual({
      phase: "available",
      version: "1.2.0",
      notes: "Release notes",
      date: "2026-12-29T12:00:00Z",
    });

    expect(availableState({ version: "1.2.0", body: "   ", date: "" })).toEqual({
      phase: "available",
      version: "1.2.0",
      notes: null,
      date: null,
    });
  });

  test("errorState trims messages and falls back when blank", () => {
    expect(errorState("  Could not reach GitHub  ")).toEqual({
      phase: "error",
      message: "Could not reach GitHub",
    });
    expect(errorState("   ")).toEqual({
      phase: "error",
      message: "Update failed. Please try again.",
    });
  });
});

describe("download progress helpers", () => {
  test("Started sets the total size and resets progress", () => {
    const progress = reduceDownloadProgress(initialDownloadProgress(), {
      event: "Started",
      data: { contentLength: 1_000 },
    });
    expect(progress).toEqual({ downloadedBytes: 0, totalBytes: 1_000, percent: 0 });

    // A second Started event without a length keeps the known total.
    const restarted = reduceDownloadProgress(
      { downloadedBytes: 400, totalBytes: 1_000, percent: 40 },
      { event: "Started", data: {} },
    );
    expect(restarted).toEqual({ downloadedBytes: 0, totalBytes: 1_000, percent: 0 });
  });

  test("Progress accumulates chunk lengths and floors the percentage", () => {
    let progress = reduceDownloadProgress(initialDownloadProgress(), {
      event: "Started",
      data: { contentLength: 1_000 },
    });
    progress = reduceDownloadProgress(progress, {
      event: "Progress",
      data: { chunkLength: 333 },
    });
    expect(progress).toEqual({ downloadedBytes: 333, totalBytes: 1_000, percent: 33 });

    progress = reduceDownloadProgress(progress, {
      event: "Progress",
      data: { chunkLength: 334 },
    });
    expect(progress).toEqual({ downloadedBytes: 667, totalBytes: 1_000, percent: 66 });

    // Overshooting chunks clamp at 100%.
    progress = reduceDownloadProgress(progress, {
      event: "Progress",
      data: { chunkLength: 10_000 },
    });
    expect(progress).toEqual({ downloadedBytes: 10_667, totalBytes: 1_000, percent: 100 });
  });

  test("Progress with an unknown total keeps the byte count and 0 percent", () => {
    const progress = reduceDownloadProgress(initialDownloadProgress(), {
      event: "Progress",
      data: { chunkLength: 512 },
    });
    expect(progress).toEqual({ downloadedBytes: 512, totalBytes: 0, percent: 0 });
  });

  test("Finished normalizes to the full size and 100 percent", () => {
    const knownTotal = reduceDownloadProgress(
      { downloadedBytes: 900, totalBytes: 1_000, percent: 90 },
      { event: "Finished" },
    );
    expect(knownTotal).toEqual({ downloadedBytes: 1_000, totalBytes: 1_000, percent: 100 });

    const unknownTotal = reduceDownloadProgress(
      { downloadedBytes: 512, totalBytes: 0, percent: 0 },
      { event: "Finished" },
    );
    expect(unknownTotal).toEqual({ downloadedBytes: 512, totalBytes: 512, percent: 100 });
  });

  test("downloadPercent guards empty, invalid, negative, and oversized inputs", () => {
    expect(downloadPercent(0, 1_000)).toBe(0);
    expect(downloadPercent(500, 0)).toBe(0);
    expect(downloadPercent(500, 1_000)).toBe(50);
    expect(downloadPercent(-10, 1_000)).toBe(0);
    expect(downloadPercent(2_000, 1_000)).toBe(100);
    expect(downloadPercent(Number.NaN, 1_000)).toBe(0);
    expect(downloadPercent(500, Number.POSITIVE_INFINITY)).toBe(0);
  });

  test("downloadingState sanitizes its fields and preserves the phase", () => {
    expect(
      downloadingState("1.2.0", {
        downloadedBytes: 250,
        totalBytes: 1_000,
        percent: 25,
      }),
    ).toEqual({
      phase: "downloading",
      version: "1.2.0",
      downloadedBytes: 250,
      totalBytes: 1_000,
      percent: 25,
    });

    expect(
      downloadingState("1.2.0", {
        downloadedBytes: -5,
        totalBytes: Number.NaN,
        percent: 180,
      }),
    ).toEqual({
      phase: "downloading",
      version: "1.2.0",
      downloadedBytes: 0,
      totalBytes: 0,
      percent: 100,
    });
  });
});

describe("formatUpdateDate", () => {
  test("formats RFC 3339 timestamps as short UTC dates", () => {
    expect(formatUpdateDate("2026-12-29T12:00:00Z")).toBe("Dec 29, 2026");
    expect(formatUpdateDate("not a date")).toBeNull();
    expect(formatUpdateDate(null)).toBeNull();
    expect(formatUpdateDate("")).toBeNull();
  });
});
