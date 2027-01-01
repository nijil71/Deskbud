export interface CharacterPoint { x: number; y: number }
export interface CharacterRect extends CharacterPoint { w: number; h: number }
export interface CharacterGeometry { width: number; height: number; anchor: CharacterPoint; hitArea?: CharacterRect }
export interface CharacterTransform { x: number; y: number; scaleX: number; scaleY: number; rotation: number }
const EMPTY_RECT: CharacterRect = { x: 0, y: 0, w: 0, h: 0 };
const HIT_STRIPS = 16;
function finite(value: unknown, fallback: number): number { return typeof value === "number" && Number.isFinite(value) ? value : fallback; }
export function normalizeCharacterGeometry(value: unknown): CharacterGeometry {
  const raw = value && typeof value === "object" ? value as Record<string, unknown> : {};
  const anchor = raw.anchor && typeof raw.anchor === "object" ? raw.anchor as Record<string, unknown> : {};
  const area = raw.hitArea && typeof raw.hitArea === "object" ? raw.hitArea as Record<string, unknown> : null;
  const geometry: CharacterGeometry = { width: Math.max(40, Math.min(400, finite(raw.width, 200))), height: Math.max(40, Math.min(400, finite(raw.height, 250))), anchor: { x: Math.max(0, Math.min(1, finite(anchor.x, 0.5))), y: Math.max(0, Math.min(1, finite(anchor.y, 1))) } };
  if (area) {
    const left = Math.max(0, Math.min(1, finite(area.x, 0))), top = Math.max(0, Math.min(1, finite(area.y, 0)));
    const width = Math.max(0, Math.min(1 - left, finite(area.w, 1))), height = Math.max(0, Math.min(1 - top, finite(area.h, 1)));
    if (width > 0 && height > 0) geometry.hitArea = { x: left, y: top, w: width, h: height };
  }
  return geometry;
}
export function fittedCharacterRect(geometry: CharacterGeometry, image: { width: number; height: number }): CharacterRect {
  if (image.width <= 0 || image.height <= 0) return { ...EMPTY_RECT };
  const scale = Math.min(geometry.width / image.width, geometry.height / image.height);
  const width = image.width * scale, height = image.height * scale;
  return { x: (geometry.width - width) / 2, y: geometry.height - height, w: width, h: height };
}
export function alphaBounds(image: { width: number; height: number; data: ArrayLike<number> }): CharacterRect {
  let left = image.width, top = image.height, right = -1, bottom = -1;
  for (let row = 0; row < image.height; row++) for (let column = 0; column < image.width; column++) {
    if (image.data[(row * image.width + column) * 4 + 3] <= 8) continue;
    left = Math.min(left, column); right = Math.max(right, column); top = Math.min(top, row); bottom = Math.max(bottom, row);
  }
  return right < left ? { ...EMPTY_RECT } : { x: left / image.width, y: top / image.height, w: (right - left + 1) / image.width, h: (bottom - top + 1) / image.height };
}
export function localCharacterRect(options: { geometry: CharacterGeometry; fitted: CharacterRect; ink: CharacterRect }): CharacterRect {
  const { geometry, fitted, ink } = options, area = geometry.hitArea ?? ink;
  return { x: fitted.x + fitted.w * area.x - geometry.width * geometry.anchor.x, y: fitted.y + fitted.h * area.y - geometry.height * geometry.anchor.y, w: fitted.w * area.w, h: fitted.h * area.h };
}
export function transformCharacterPoint(point: CharacterPoint, transform: CharacterTransform): CharacterPoint {
  const radians = transform.rotation * Math.PI / 180, horizontal = point.x * transform.scaleX, vertical = point.y * transform.scaleY;
  return { x: transform.x + horizontal * Math.cos(radians) - vertical * Math.sin(radians), y: transform.y + horizontal * Math.sin(radians) + vertical * Math.cos(radians) };
}
function polygon(rect: CharacterRect, transform: CharacterTransform): CharacterPoint[] {
  return [{ x: rect.x, y: rect.y }, { x: rect.x + rect.w, y: rect.y }, { x: rect.x + rect.w, y: rect.y + rect.h }, { x: rect.x, y: rect.y + rect.h }].map((point: CharacterPoint): CharacterPoint => transformCharacterPoint(point, transform));
}
export function characterBounds(rect: CharacterRect, transform: CharacterTransform): CharacterRect {
  if (!rect.w || !rect.h) return { ...EMPTY_RECT };
  const corners = polygon(rect, transform), horizontal = corners.map((point: CharacterPoint): number => point.x), vertical = corners.map((point: CharacterPoint): number => point.y);
  return { x: Math.min(...horizontal), y: Math.min(...vertical), w: Math.max(...horizontal) - Math.min(...horizontal), h: Math.max(...vertical) - Math.min(...vertical) };
}
export function characterContains(options: { point: CharacterPoint; rect: CharacterRect; transform: CharacterTransform }): boolean {
  const { point, rect, transform } = options;
  if (!transform.scaleX || !transform.scaleY || !rect.w || !rect.h) return false;
  const radians = -transform.rotation * Math.PI / 180, horizontal = point.x - transform.x, vertical = point.y - transform.y;
  const localX = (horizontal * Math.cos(radians) - vertical * Math.sin(radians)) / transform.scaleX, localY = (horizontal * Math.sin(radians) + vertical * Math.cos(radians)) / transform.scaleY;
  return localX >= rect.x && localX <= rect.x + rect.w && localY >= rect.y && localY <= rect.y + rect.h;
}
export function characterHitRects(rect: CharacterRect, transform: CharacterTransform): CharacterRect[] {
  const bounds = characterBounds(rect, transform);
  if (!bounds.w || !bounds.h) return [];
  if (Math.abs(transform.rotation % 90) < 0.01) return [bounds];
  const corners = polygon(rect, transform), result: CharacterRect[] = [];
  for (let strip = 0; strip < HIT_STRIPS; strip++) {
    const top = bounds.y + bounds.h * strip / HIT_STRIPS, bottom = bounds.y + bounds.h * (strip + 1) / HIT_STRIPS, intersections: number[] = [];
    for (let index = 0; index < corners.length; index++) {
      const start = corners[index], end = corners[(index + 1) % corners.length];
      if (start.y >= top && start.y <= bottom) intersections.push(start.x);
      for (const boundary of [top, bottom]) if (start.y !== end.y && boundary >= Math.min(start.y, end.y) && boundary <= Math.max(start.y, end.y)) intersections.push(start.x + (boundary - start.y) / (end.y - start.y) * (end.x - start.x));
    }
    if (intersections.length) result.push({ x: Math.min(...intersections), y: top, w: Math.max(...intersections) - Math.min(...intersections), h: bottom - top });
  }
  return result;
}

/** Round outward so fractional DPI cannot leave one-pixel gaps between adjacent strips. */
export function physicalCharacterRect(options: { rect: CharacterRect; origin: CharacterPoint; scale: number }): CharacterRect {
  const { rect, origin, scale } = options;
  if (rect.w <= 0 || rect.h <= 0) return { ...EMPTY_RECT };
  const left = Math.floor(origin.x + rect.x * scale), top = Math.floor(origin.y + rect.y * scale);
  return { x: left, y: top, w: Math.ceil(origin.x + (rect.x + rect.w) * scale) - left, h: Math.ceil(origin.y + (rect.y + rect.h) * scale) - top };
}
