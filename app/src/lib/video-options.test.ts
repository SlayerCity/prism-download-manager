import { describe, expect, it } from "vitest";
import { subtitleFilesAfterEmbedToggle } from "./video-options";

describe("subtitle output choices", () => {
  it("saves matching subtitle files when embedding is turned off", () => {
    expect(subtitleFilesAfterEmbedToggle(false, false)).toBe(true);
  });

  it("preserves an explicit sidecar-file choice when embedding is turned on", () => {
    expect(subtitleFilesAfterEmbedToggle(true, true)).toBe(true);
    expect(subtitleFilesAfterEmbedToggle(true, false)).toBe(false);
  });
});
