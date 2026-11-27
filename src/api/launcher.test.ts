import { describe, expect, it } from "vitest";
import { isTauriRuntime } from "./launcher";

describe("launcher API helpers", () => {
  it("detects non-Tauri browser/node environment safely", () => {
    expect(isTauriRuntime()).toBe(false);
  });
});
