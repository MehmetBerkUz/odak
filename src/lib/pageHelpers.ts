const PT_PER_MM = 72 / 25.4;

export function mmToPt(mm: number): number {
  return Math.round(mm * PT_PER_MM * 100) / 100;
}

export function ptToMm(pt: number): number {
  return Math.round((pt / PT_PER_MM) * 100) / 100;
}

/**
 * Bir dizideki elemanı `fromIndex` konumundan `toIndex` konumuna taşır.
 */
export function reorderArray<T>(items: readonly T[], fromIndex: number, toIndex: number): T[] {
  if (
    fromIndex === toIndex ||
    fromIndex < 0 ||
    toIndex < 0 ||
    fromIndex >= items.length ||
    toIndex >= items.length
  ) {
    return [...items];
  }
  const next = [...items];
  const [moved] = next.splice(fromIndex, 1);
  next.splice(toIndex, 0, moved);
  return next;
}

/**
 * Bates ön ek / son ek / basamak ve sayı ayarlarına göre ön izleme etiketi üretir.
 */
export function formatBatesPreview(
  prefix: string,
  suffix: string,
  digits: number,
  number: number,
): string {
  const width = Math.max(1, Math.min(12, Math.floor(digits)));
  const padded = Math.max(0, Math.floor(number)).toString().padStart(width, '0');
  return `${prefix}${padded}${suffix}`;
}

/**
 * `"1-3, 5, 7-9"` gibi sayfa ifadelerini doğrulayıp 1-tabanlı sıralı sayfa listesine çevirir.
 */
export function parseRangeSummary(expr: string, maxPage: number): number[] {
  const result: number[] = [];
  for (const part of expr.split(/[,;]/)) {
    const seg = part.trim();
    if (!seg) continue;
    const dashIdx = seg.indexOf('-');
    if (dashIdx !== -1) {
      const a = Number.parseInt(seg.slice(0, dashIdx).trim(), 10);
      const b = Number.parseInt(seg.slice(dashIdx + 1).trim(), 10);
      if (!Number.isFinite(a) || !Number.isFinite(b) || a < 1 || b < a || b > maxPage) {
        return [];
      }
      for (let p = a; p <= b; p++) {
        result.push(p);
      }
    } else {
      const p = Number.parseInt(seg, 10);
      if (!Number.isFinite(p) || p < 1 || p > maxPage) {
        return [];
      }
      result.push(p);
    }
  }
  return result;
}
