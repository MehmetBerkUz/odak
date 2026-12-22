import type {
  AnnotationFilter,
  AnnotationKind,
  AnnotationRecord,
  AnnotationSortBy,
  MeasureUnit,
  PageGeometry,
} from '../types/pdf';

const UNIT_LABELS: Record<MeasureUnit, string> = {
  Mm: 'mm',
  Cm: 'cm',
  M: 'm',
  Km: 'km',
  In: 'inç',
  Ft: 'ft',
  Pt: 'pt',
};

const AREA_UNIT_LABELS: Record<MeasureUnit, string> = {
  Mm: 'mm²',
  Cm: 'cm²',
  M: 'm²',
  Km: 'km²',
  In: 'inç²',
  Ft: 'ft²',
  Pt: 'pt²',
};

export function measureUnitLabel(unit: MeasureUnit, isArea = false): string {
  return isArea ? AREA_UNIT_LABELS[unit] : UNIT_LABELS[unit];
}

export function defaultUnitsPerPt(unit: MeasureUnit): number {
  switch (unit) {
    case 'Pt':
      return 1;
    case 'In':
      return 1 / 72;
    case 'Ft':
      return 1 / (72 * 12);
    case 'Mm':
      return 25.4 / 72;
    case 'Cm':
      return 2.54 / 72;
    case 'M':
      return 0.0254 / 72;
    case 'Km':
      return 0.0000254 / 72;
  }
}

export function formatNumberTr(value: number, precision: number): string {
  const prec = Math.max(0, Math.min(6, Math.round(precision)));
  if (!Number.isFinite(value)) return '0';
  const rounded = Number(value.toFixed(prec));
  const fixed = Math.abs(rounded).toFixed(prec);
  const [intPart, decPart] = fixed.split('.');
  const grouped = intPart.replace(/\B(?=(\d{3})+(?!\d))/g, '.');
  const sign = rounded < 0 ? '-' : '';
  return decPart !== undefined && prec > 0 ? `${sign}${grouped},${decPart}` : `${sign}${grouped}`;
}

export function formatMeasureValueTr(
  value: number,
  unit: MeasureUnit,
  isArea: boolean,
  precision: number,
): string {
  return `${formatNumberTr(value, precision)} ${measureUnitLabel(unit, isArea)}`;
}

export function computePolylineLengthPt(pts: [number, number][]): number {
  if (pts.length < 2) return 0;
  let total = 0;
  for (let i = 1; i < pts.length; i += 1) {
    const dx = pts[i][0] - pts[i - 1][0];
    const dy = pts[i][1] - pts[i - 1][1];
    total += Math.hypot(dx, dy);
  }
  return total;
}

export function computePolygonAreaPt2(pts: [number, number][]): number {
  if (pts.length < 3) return 0;
  let twice = 0;
  for (let i = 0; i < pts.length; i += 1) {
    const j = (i + 1) % pts.length;
    twice += pts[i][0] * pts[j][1] - pts[j][0] * pts[i][1];
  }
  return 0.5 * Math.abs(twice);
}

/**
 * Görüntüleme alanındaki normalize edilmiş `[0..1]` koordinatı sayfa döndürmesini tersleyerek
 * PDF `crop_box` içi nokta koordinatına (`[x, y]`) dönüştürür.
 */
export function viewportNormPointToPdf(
  vx: number,
  vy: number,
  geom: PageGeometry,
): [number, number] {
  const [cx0, , cx1, cy1] = geom.crop_box;
  const cropW = Math.max(1, cx1 - cx0);
  const cropH = Math.max(1, geom.crop_box[3] - geom.crop_box[1]);

  const ax = Math.max(0, Math.min(1, vx));
  const ay = Math.max(0, Math.min(1, vy));
  const rot = ((geom.rotation % 360) + 360) % 360;

  let nx = ax;
  let nyTop = ay;
  if (rot === 90) {
    nx = ay;
    nyTop = 1 - ax;
  } else if (rot === 180) {
    nx = 1 - ax;
    nyTop = 1 - ay;
  } else if (rot === 270) {
    nx = 1 - ay;
    nyTop = ax;
  }

  return [cx0 + nx * cropW, cy1 - nyTop * cropH];
}

export function filterAnnotationsClient(
  items: AnnotationRecord[],
  filter: AnnotationFilter,
): AnnotationRecord[] {
  const needle = (filter.query ?? '').trim().toLocaleLowerCase('tr-TR');
  const authorSet = filter.authors?.length
    ? new Set(filter.authors.map((a) => a.toLocaleLowerCase('tr-TR')))
    : null;
  const kindSet = filter.kinds?.length ? new Set<AnnotationKind>(filter.kinds) : null;
  const stateSet = filter.states?.length ? new Set(filter.states) : null;

  return items.filter((rec) => {
    if (filter.page_number !== null && rec.page_number !== filter.page_number) {
      return false;
    }
    if (kindSet && !kindSet.has(rec.kind)) {
      return false;
    }
    if (stateSet && !stateSet.has(rec.state)) {
      return false;
    }
    if (authorSet && !authorSet.has(rec.author.toLocaleLowerCase('tr-TR'))) {
      return false;
    }
    if (needle.length > 0) {
      const hay = [
        rec.contents,
        rec.author,
        rec.subject,
        rec.measure_display ?? '',
        rec.attachment_filename ?? '',
        rec.stamp_name ?? '',
      ]
        .join('\n')
        .toLocaleLowerCase('tr-TR');
      if (!hay.includes(needle)) {
        return false;
      }
    }
    return true;
  });
}

export function groupAnnotationsWithReplies(items: AnnotationRecord[]): {
  roots: AnnotationRecord[];
  repliesByParentNm: Record<string, AnnotationRecord[]>;
} {
  const nmSet = new Set(items.map((i) => i.nm));
  const roots: AnnotationRecord[] = [];
  const repliesByParentNm: Record<string, AnnotationRecord[]> = {};

  for (const item of items) {
    if (item.in_reply_to_nm && nmSet.has(item.in_reply_to_nm)) {
      if (!repliesByParentNm[item.in_reply_to_nm]) {
        repliesByParentNm[item.in_reply_to_nm] = [];
      }
      repliesByParentNm[item.in_reply_to_nm].push(item);
    } else {
      roots.push(item);
    }
  }

  return { roots, repliesByParentNm };
}

/**
 * PDF tarih dizesini (`D:YYYYMMDDHHmmSS+03'00'`) veya ISO 8601 dizesini
 * Türkçe `GG.AA.YYYY SS:dd` biçimine dönüştürür. Tanınmayan girişi aynen döndürür.
 */
export function formatPdfDateTr(raw: string): string {
  const s = (raw ?? '').trim();
  if (!s) return '';
  const m = /^(?:D:)?(\d{4})(\d{2})?(\d{2})?(\d{2})?(\d{2})?(\d{2})?/.exec(s);
  if (m && (s.startsWith('D:') || /^\d{8,14}/.test(s))) {
    const [, y, mo = '01', d = '01', h, mi] = m;
    const datePart = `${d}.${mo}.${y}`;
    return h !== undefined ? `${datePart} ${h}:${mi ?? '00'}` : datePart;
  }
  const t = Date.parse(s);
  if (!Number.isNaN(t)) {
    const dt = new Date(t);
    const pad = (n: number) => String(n).padStart(2, '0');
    return `${pad(dt.getDate())}.${pad(dt.getMonth() + 1)}.${dt.getFullYear()} ${pad(
      dt.getHours(),
    )}:${pad(dt.getMinutes())}`;
  }
  return s;
}

/** PDF tarih dizesini sıralanabilir sayısal anahtara (YYYYMMDDHHmmSS) dönüştürür. */
export function pdfDateSortKey(raw: string): string {
  const s = (raw ?? '').trim();
  const m = /^(?:D:)?(\d{4,14})/.exec(s);
  if (m) return m[1].padEnd(14, '0');
  const t = Date.parse(s);
  if (!Number.isNaN(t)) {
    const dt = new Date(t);
    const pad = (n: number) => String(n).padStart(2, '0');
    return `${dt.getFullYear()}${pad(dt.getMonth() + 1)}${pad(dt.getDate())}${pad(
      dt.getHours(),
    )}${pad(dt.getMinutes())}${pad(dt.getSeconds())}`;
  }
  return '00000000000000';
}

/**
 * Açıklamaları Türkçe yerel ayara duyarlı biçimde sıralar (Ç, Ğ, İ, Ö, Ş, Ü doğru konumda).
 * `kindLabel` türlerin Türkçe adlarını verir; sıralama kararlıdır.
 */
export function sortAnnotationsTr(
  items: AnnotationRecord[],
  sortBy: AnnotationSortBy,
  kindLabel: (k: AnnotationKind) => string,
): AnnotationRecord[] {
  const collator = new Intl.Collator('tr-TR', { sensitivity: 'base', numeric: true });
  const byPage = (a: AnnotationRecord, b: AnnotationRecord) =>
    a.page_number - b.page_number || b.rect[3] - a.rect[3] || a.rect[0] - b.rect[0];
  const indexed = items.map((rec, idx) => ({ rec, idx }));
  indexed.sort((x, y) => {
    const a = x.rec;
    const b = y.rec;
    let c = 0;
    switch (sortBy) {
      case 'Author':
        c = collator.compare(a.author, b.author) || byPage(a, b);
        break;
      case 'Kind':
        c = collator.compare(kindLabel(a.kind), kindLabel(b.kind)) || byPage(a, b);
        break;
      case 'ModifiedDate': {
        const ka = pdfDateSortKey(a.modified_date || a.created_date);
        const kb = pdfDateSortKey(b.modified_date || b.created_date);
        c = kb < ka ? -1 : kb > ka ? 1 : byPage(a, b);
        break;
      }
      default:
        c = byPage(a, b);
    }
    return c || x.idx - y.idx;
  });
  return indexed.map((e) => e.rec);
}
