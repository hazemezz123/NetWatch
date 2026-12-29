import { describe, expect, test } from "bun:test";
import { errorMessage } from "./errors";

describe("errorMessage", () => {
  test("uses the message of an Error", () => {
    expect(errorMessage(new Error("boom"))).toBe("boom");
  });

  test("passes through string rejections from Tauri commands", () => {
    expect(errorMessage("failed to clear history: disk I/O error")).toBe(
      "failed to clear history: disk I/O error",
    );
  });

  test("stringifies other values", () => {
    expect(errorMessage(404)).toBe("404");
    expect(errorMessage(null)).toBe("null");
    expect(errorMessage(undefined)).toBe("undefined");
  });
});
