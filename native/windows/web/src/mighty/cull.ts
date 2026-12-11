// Viewport culling and page-visibility pause helpers for the Mighty diagram (MC-303).
import { useEffect, useState } from 'react';
import { startVisibilitySync } from '../app/visibility';
import type { Point } from './camera';
import type { Rect, Size } from './layout';

/** Margin around the visible viewport (in screen px) within which blocks stay mounted. */
export const DefaultCullMargin = 300;

/** World-space rectangle visible in `viewport` at `camera` and `zoom`, expanded by `margin` screen px on every side. */
export function visibleBounds(camera: Point, viewport: Size, zoom: number, margin = DefaultCullMargin): Rect | null {
  if (!(viewport.w > 0) || !(viewport.h > 0) || !(zoom > 0) || !Number.isFinite(zoom)) return null;
  if (!Number.isFinite(camera.x) || !Number.isFinite(camera.y)) return null;
  return {
    x: (-camera.x - margin) / zoom,
    y: (-camera.y - margin) / zoom,
    w: (viewport.w + 2 * margin) / zoom,
    h: (viewport.h + 2 * margin) / zoom,
  };
}

/** True when two axis-aligned rectangles overlap with positive area. */
export function rectIntersects(a: Rect, b: Rect): boolean {
  return a.x < b.x + b.w && a.x + a.w > b.x && a.y < b.y + b.h && a.y + a.h > b.y;
}

/** Node IDs intersecting the visible viewport + margin, joined by newline for cheap equality checks. */
export function visibleNodeIds<T extends { id: string; frame: Rect }>(
  nodes: readonly T[],
  camera: Point,
  viewport: Size,
  zoom: number,
  margin = DefaultCullMargin,
): string[] {
  const bounds = visibleBounds(camera, viewport, zoom, margin);
  if (!bounds) return [];
  const ids: string[] = [];
  for (const node of nodes) {
    if (rectIntersects(node.frame, bounds)) ids.push(node.id);
  }
  return ids;
}

/** Filters `nodes` to those intersecting the visible viewport + margin, plus any explicitly pinned IDs (`keep`). */
export function cullNodes<T extends { id: string; frame: Rect }>(
  nodes: readonly T[],
  camera: Point,
  viewport: Size,
  zoom: number,
  margin = DefaultCullMargin,
  keep?: ReadonlySet<string>,
): T[] {
  const bounds = visibleBounds(camera, viewport, zoom, margin);
  if (!bounds) return keep && keep.size > 0 ? nodes.filter((node) => keep.has(node.id)) : [];
  return nodes.filter((node) => rectIntersects(node.frame, bounds) || (keep?.has(node.id) ?? false));
}

/** Tracks `document.hidden` so diagram animations and timers stop while the app is hidden. */
export function usePageHidden(): boolean {
  const [hidden, setHidden] = useState(() => typeof document !== 'undefined' && document.hidden);
  useEffect(() => startVisibilitySync(setHidden), []);
  return hidden;
}
