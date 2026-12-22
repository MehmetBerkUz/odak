import type { BookmarkNode, PageGeometry } from '../types/pdf';

export interface ViewportRect {
  leftPct: number;
  topPct: number;
  widthPct: number;
  heightPct: number;
}

/**
 * PDF nokta koordinatlarını (sol-alt kökenli crop_box içinde `[x0, y0, x1, y1]`)
 * sayfa döndürmesini de hesaba katarak görüntüleme alanındaki yüzde (`0..100`) dikdörtgenine çevirir.
 */
export function pdfRectToViewportRect(
  rect: [number, number, number, number],
  geom: PageGeometry,
): ViewportRect {
  const [cx0, cy0, cx1, cy1] = geom.crop_box;
  const cropW = Math.max(1, cx1 - cx0);
  const cropH = Math.max(1, cy1 - cy0);

  // Sol-üst kökenli normalize edilmiş koordinatlar [0..1]
  const nx0 = (rect[0] - cx0) / cropW;
  const nx1 = (rect[2] - cx0) / cropW;
  const nyTop = (cy1 - rect[3]) / cropH;
  const nyBot = (cy1 - rect[1]) / cropH;

  const rot = ((geom.rotation % 360) + 360) % 360;
  let vx0 = nx0;
  let vx1 = nx1;
  let vy0 = nyTop;
  let vy1 = nyBot;

  if (rot === 90) {
    vx0 = 1 - nyBot;
    vx1 = 1 - nyTop;
    vy0 = nx0;
    vy1 = nx1;
  } else if (rot === 180) {
    vx0 = 1 - nx1;
    vx1 = 1 - nx0;
    vy0 = 1 - nyBot;
    vy1 = 1 - nyTop;
  } else if (rot === 270) {
    vx0 = nyTop;
    vx1 = nyBot;
    vy0 = 1 - nx1;
    vy1 = 1 - nx0;
  }

  const leftPct = Math.max(0, Math.min(100, vx0 * 100));
  const topPct = Math.max(0, Math.min(100, vy0 * 100));
  const widthPct = Math.max(0.4, Math.min(100 - leftPct, (vx1 - vx0) * 100));
  const heightPct = Math.max(0.6, Math.min(100 - topPct, (vy1 - vy0) * 100));

  return { leftPct, topPct, widthPct, heightPct };
}

/**
 * Görüntüleme alanındaki sol-üst kökenli normalize edilmiş `[0..1]` koordinatları
 * sayfa döndürmesini de tersleyerek PDF `crop_box` içi nokta koordinatlarına (`[x0, y0, x1, y1]`) çevirir.
 */
export function viewportNormToPdfRect(
  vx0: number,
  vy0: number,
  vx1: number,
  vy1: number,
  geom: PageGeometry,
): [number, number, number, number] {
  const [cx0, , cx1, cy1] = geom.crop_box;
  const cropW = Math.max(1, cx1 - cx0);
  const cropH = Math.max(1, geom.crop_box[3] - geom.crop_box[1]);

  const ax0 = Math.max(0, Math.min(1, Math.min(vx0, vx1)));
  const ax1 = Math.max(0, Math.min(1, Math.max(vx0, vx1)));
  const ay0 = Math.max(0, Math.min(1, Math.min(vy0, vy1)));
  const ay1 = Math.max(0, Math.min(1, Math.max(vy0, vy1)));

  const rot = ((geom.rotation % 360) + 360) % 360;
  let nx0 = ax0;
  let nx1 = ax1;
  let nyTop = ay0;
  let nyBot = ay1;

  if (rot === 90) {
    nx0 = ay0;
    nx1 = ay1;
    nyTop = 1 - ax1;
    nyBot = 1 - ax0;
  } else if (rot === 180) {
    nx0 = 1 - ax1;
    nx1 = 1 - ax0;
    nyTop = 1 - ay1;
    nyBot = 1 - ay0;
  } else if (rot === 270) {
    nx0 = 1 - ay1;
    nx1 = 1 - ay0;
    nyTop = ax0;
    nyBot = ax1;
  }

  const x0 = cx0 + nx0 * cropW;
  const x1 = cx0 + nx1 * cropW;
  const y0 = cy1 - nyBot * cropH;
  const y1 = cy1 - nyTop * cropH;

  return [
    Math.min(x0, x1),
    Math.min(y0, y1),
    Math.max(x0, x1),
    Math.max(y0, y1),
  ];
}

export function addChildBookmark(
  nodes: BookmarkNode[],
  parentId: string,
  child: BookmarkNode,
): BookmarkNode[] {
  return nodes.map((n) => {
    if (n.id === parentId) {
      return {
        ...n,
        expanded: true,
        children: [...n.children, child],
      };
    }
    return {
      ...n,
      children: addChildBookmark(n.children, parentId, child),
    };
  });
}

export function updateBookmarkNode(
  nodes: BookmarkNode[],
  targetId: string,
  patch: Partial<BookmarkNode>,
): BookmarkNode[] {
  return nodes.map((n) => {
    if (n.id === targetId) {
      return { ...n, ...patch };
    }
    return {
      ...n,
      children: updateBookmarkNode(n.children, targetId, patch),
    };
  });
}

export function deleteBookmarkNode(
  nodes: BookmarkNode[],
  targetId: string,
): BookmarkNode[] {
  return nodes
    .filter((n) => n.id !== targetId)
    .map((n) => ({
      ...n,
      children: deleteBookmarkNode(n.children, targetId),
    }));
}

export function moveBookmarkSibling(
  nodes: BookmarkNode[],
  targetId: string,
  direction: 'up' | 'down',
): BookmarkNode[] {
  const idx = nodes.findIndex((n) => n.id === targetId);
  if (idx !== -1) {
    const nextIdx = direction === 'up' ? idx - 1 : idx + 1;
    if (nextIdx < 0 || nextIdx >= nodes.length) return nodes;
    const copy = [...nodes];
    const [item] = copy.splice(idx, 1);
    copy.splice(nextIdx, 0, item);
    return copy;
  }
  return nodes.map((n) => ({
    ...n,
    children: moveBookmarkSibling(n.children, targetId, direction),
  }));
}
