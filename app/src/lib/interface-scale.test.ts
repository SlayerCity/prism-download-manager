import { describe, expect, it } from "vitest";
import { clampInterfaceScale, INTERFACE_SCALE_MAX, INTERFACE_SCALE_MIN } from "./interface-scale";

describe("manual interface scale", () => {
  it("supports the requested 0.8x–2.0x range", () => {
    expect(INTERFACE_SCALE_MIN).toBe(80);
    expect(INTERFACE_SCALE_MAX).toBe(200);
    expect(clampInterfaceScale(80)).toBe(80);
    expect(clampInterfaceScale(200)).toBe(200);
  });

  it("clamps saved values outside the supported range", () => {
    expect(clampInterfaceScale(20)).toBe(80);
    expect(clampInterfaceScale(250)).toBe(200);
  });
});
