export const INTERFACE_SCALE_MIN = 80;
export const INTERFACE_SCALE_MAX = 200;

export function clampInterfaceScale(value: number): number {
  return Math.max(INTERFACE_SCALE_MIN, Math.min(INTERFACE_SCALE_MAX, value));
}
