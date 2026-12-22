import type {
  OptimizeOptions,
  PreflightCategory,
  PreflightProfile,
  PreflightSeverity,
} from '../types/pdf';

export type OptimizePresetId = 'web' | 'balanced' | 'print';

export const OPTIMIZE_PRESETS: Record<OptimizePresetId, OptimizeOptions> = {
  web: {
    downsample_images: true,
    color_target_dpi: 96,
    grayscale_target_dpi: 96,
    monochrome_target_dpi: 150,
    downsample_above_dpi: 130,
    image_compression: 'Jpeg',
    jpeg_quality: 72,
    remove_unused_fonts: true,
    deduplicate_streams: true,
    compress_streams: true,
    remove_unused_objects: true,
    remove_thumbnails: true,
    remove_metadata: false,
    use_object_streams: true,
  },
  balanced: {
    downsample_images: true,
    color_target_dpi: 150,
    grayscale_target_dpi: 150,
    monochrome_target_dpi: 300,
    downsample_above_dpi: 225,
    image_compression: 'KeepExisting',
    jpeg_quality: 82,
    remove_unused_fonts: true,
    deduplicate_streams: true,
    compress_streams: true,
    remove_unused_objects: true,
    remove_thumbnails: true,
    remove_metadata: false,
    use_object_streams: true,
  },
  print: {
    downsample_images: true,
    color_target_dpi: 300,
    grayscale_target_dpi: 300,
    monochrome_target_dpi: 600,
    downsample_above_dpi: 450,
    image_compression: 'FlateLossless',
    jpeg_quality: 95,
    remove_unused_fonts: true,
    deduplicate_streams: true,
    compress_streams: true,
    remove_unused_objects: true,
    remove_thumbnails: true,
    remove_metadata: false,
    use_object_streams: true,
  },
};

export function formatBytesTr(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  if (bytes < 1024) return `${Math.round(bytes)} B`;
  if (bytes < 1024 * 1024) {
    return `${(bytes / 1024).toFixed(1).replace('.', ',')} KB`;
  }
  return `${(bytes / (1024 * 1024)).toFixed(2).replace('.', ',')} MB`;
}

export function formatReductionTr(savedBytes: number, reductionPercent: number): string {
  if (savedBytes <= 0) return '%0,0 (0 B)';
  const pct = Math.max(0, Math.min(100, reductionPercent));
  return `%${pct.toFixed(1).replace('.', ',')} (${formatBytesTr(savedBytes)})`;
}

export function preflightProfileLabelTr(profile: PreflightProfile): string {
  switch (profile) {
    case 'PdfA1b':
      return 'PDF/A-1b (ISO 19005-1 Arşiv)';
    case 'PdfA2b':
      return 'PDF/A-2b (ISO 19005-2 Arşiv)';
    case 'PdfA2u':
      return 'PDF/A-2u (ISO 19005-2 Unicode)';
    case 'PdfA3b':
      return 'PDF/A-3b (ISO 19005-3 Ekli Arşiv)';
    case 'PdfX1a':
      return 'PDF/X-1a:2001 (CMYK Baskı)';
    case 'PdfX3':
      return 'PDF/X-3:2002 (ICC Baskı)';
    case 'PdfX4':
      return 'PDF/X-4 (Saydamlık + ICC Baskı)';
    case 'GeneralPrint':
      return 'Genel Baskı Hazırlık Kontrolü';
  }
}

export function preflightSeverityLabelTr(sev: PreflightSeverity): string {
  switch (sev) {
    case 'Error':
      return 'Hata';
    case 'Warning':
      return 'Uyarı';
    case 'Info':
      return 'Bilgi';
  }
}

export function preflightCategoryLabelTr(cat: PreflightCategory): string {
  switch (cat) {
    case 'Fonts':
      return 'Yazı Tipleri';
    case 'Color':
      return 'Renk Uzayı';
    case 'Transparency':
      return 'Saydamlık';
    case 'Geometry':
      return 'Kesim ve Taşma Payı';
    case 'Resolution':
      return 'Çözünürlük';
    case 'Standards':
      return 'Standartlar ve Üstveri';
    case 'Interactive':
      return 'Etkileşimli Öğeler';
  }
}
