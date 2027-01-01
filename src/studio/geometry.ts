import { clampBox, type Box } from "../services/capture.ts";

export const REGION_MIN_SIZE = 8;
export const REGION_FIELDS = [
  { key: "x", label: "Left" }, { key: "y", label: "Top" },
  { key: "w", label: "Width" }, { key: "h", label: "Height" },
] as const;
export type RegionField = (typeof REGION_FIELDS)[number]["key"];

export function editRegion(options: { region: Box; bounds: Box; field: RegionField; value: number }): Box {
  const { region, bounds, field, value } = options;
  if (!Number.isFinite(value)) return region;
  const next = { ...region, [field]: Math.round(value) };
  const minWidth = Math.min(REGION_MIN_SIZE, bounds.w);
  const minHeight = Math.min(REGION_MIN_SIZE, bounds.h);
  next.x = Math.min(Math.max(0, next.x), bounds.w - minWidth);
  next.y = Math.min(Math.max(0, next.y), bounds.h - minHeight);
  next.w = Math.max(minWidth, next.w);
  next.h = Math.max(minHeight, next.h);
  return clampBox(next, bounds.w, bounds.h);
}

export function initialRegion(bounds: Box): Box {
  const inset = 0.25;
  return { x: Math.floor(bounds.w * inset), y: Math.floor(bounds.h * inset), w: Math.max(1, Math.floor(bounds.w / 2)), h: Math.max(1, Math.floor(bounds.h / 2)) };
}
