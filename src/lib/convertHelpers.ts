import type { ConvertExportTarget, ImageExportFormat, OcrLanguage } from '../types/pdf';

export type ConvertibleKind =
  | 'word'
  | 'excel'
  | 'powerpoint'
  | 'html'
  | 'image'
  | 'text'
  | 'pdf'
  | 'unknown';

export function classifyConvertibleExtension(path: string): ConvertibleKind {
  const lower = path.trim().toLowerCase();
  const dot = lower.lastIndexOf('.');
  const ext = dot >= 0 ? lower.slice(dot + 1) : '';
  if (ext === 'docx') return 'word';
  if (ext === 'xlsx') return 'excel';
  if (ext === 'pptx') return 'powerpoint';
  if (ext === 'html' || ext === 'htm') return 'html';
  if (['png', 'jpg', 'jpeg', 'tif', 'tiff', 'webp', 'bmp'].includes(ext)) return 'image';
  if (ext === 'txt' || ext === 'md') return 'text';
  if (ext === 'pdf') return 'pdf';
  return 'unknown';
}

export function convertibleKindLabelTr(kind: ConvertibleKind): string {
  switch (kind) {
    case 'word':
      return 'Word';
    case 'excel':
      return 'Excel';
    case 'powerpoint':
      return 'PowerPoint';
    case 'html':
      return 'HTML';
    case 'image':
      return 'Görsel';
    case 'text':
      return 'Metin';
    case 'pdf':
      return 'PDF';
    default:
      return 'Bilinmeyen';
  }
}

export function formatOcrConfidenceTr(conf: number): string {
  if (!Number.isFinite(conf) || conf <= 0) return '%0,0';
  const clamped = Math.max(0, Math.min(100, conf));
  return `%${clamped.toFixed(1).replace('.', ',')}`;
}

export function ocrLanguageLabelTr(lang: OcrLanguage): string {
  switch (lang) {
    case 'TurEng':
      return 'Türkçe + İngilizce';
    case 'Tur':
      return 'Türkçe';
    case 'Eng':
      return 'İngilizce';
  }
}

export function parseConvertPageRangePreview(
  expr: string,
  totalPages: number,
): { valid: boolean; pages: number[]; error?: string } {
  if (totalPages <= 0) {
    return { valid: false, pages: [], error: 'Geçersiz toplam sayfa sayısı.' };
  }
  const trimmed = expr.trim();
  if (!trimmed) {
    return {
      valid: true,
      pages: Array.from({ length: totalPages }, (_, i) => i + 1),
    };
  }
  const out = new Set<number>();
  for (const rawPart of trimmed.split(',')) {
    const part = rawPart.trim();
    if (!part) continue;
    const dash = part.indexOf('-');
    if (dash >= 0) {
      const aStr = part.slice(0, dash).trim();
      const bStr = part.slice(dash + 1).trim();
      if (!/^\d+$/.test(aStr) || !/^\d+$/.test(bStr)) {
        return { valid: false, pages: [], error: `Geçersiz aralık: "${part}"` };
      }
      const a = Number(aStr);
      const b = Number(bStr);
      if (a < 1 || b > totalPages || a > b) {
        return {
          valid: false,
          pages: [],
          error: `Sayfa aralığı sınır dışında (1–${totalPages}): "${part}"`,
        };
      }
      for (let p = a; p <= b; p += 1) {
        out.add(p);
      }
    } else {
      if (!/^\d+$/.test(part)) {
        return { valid: false, pages: [], error: `Geçersiz sayfa numarası: "${part}"` };
      }
      const p = Number(part);
      if (p < 1 || p > totalPages) {
        return {
          valid: false,
          pages: [],
          error: `Sayfa ${p} sınır dışında (1–${totalPages}).`,
        };
      }
      out.add(p);
    }
  }
  if (out.size === 0) {
    return { valid: false, pages: [], error: 'En az bir geçerli sayfa belirtin.' };
  }
  return { valid: true, pages: Array.from(out).sort((a, b) => a - b) };
}

export function defaultExportFilename(
  displayName: string,
  target: ConvertExportTarget,
  imageFormat?: ImageExportFormat,
): string {
  const stem = displayName.trim().replace(/\.pdf$/i, '') || 'belge';
  switch (target) {
    case 'docx':
      return `${stem}.docx`;
    case 'xlsx':
      return `${stem}.xlsx`;
    case 'pptx':
      return `${stem}.pptx`;
    case 'html':
      return `${stem}.html`;
    case 'images': {
      switch (imageFormat) {
        case 'Jpeg':
          return `${stem}.jpg`;
        case 'TiffSinglePage':
        case 'TiffMultiPage':
          return `${stem}.tif`;
        case 'WebP':
          return `${stem}.webp`;
        case 'Bmp':
          return `${stem}.bmp`;
        default:
          return `${stem}.png`;
      }
    }
  }
}
