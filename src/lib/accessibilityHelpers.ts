import type {
  AccessibilityCategory,
  AccessibilitySeverity,
  StructRole,
  TtsVoice,
} from '../types/pdf';

export const ALL_STRUCT_ROLES: StructRole[] = [
  'Document',
  'Part',
  'Sect',
  'H1',
  'H2',
  'H3',
  'H4',
  'P',
  'L',
  'LI',
  'Table',
  'TR',
  'TH',
  'TD',
  'Figure',
  'Formula',
  'Caption',
  'Link',
  'Form',
  'Span',
  'Artifact',
];

export function structRoleLabelTr(role: StructRole): string {
  switch (role) {
    case 'Document':
      return 'Belge (Document)';
    case 'Part':
      return 'Bölüm (Part)';
    case 'Sect':
      return 'Kısım (Sect)';
    case 'H1':
      return 'Başlık 1 (H1)';
    case 'H2':
      return 'Başlık 2 (H2)';
    case 'H3':
      return 'Başlık 3 (H3)';
    case 'H4':
      return 'Başlık 4 (H4)';
    case 'P':
      return 'Paragraf (P)';
    case 'L':
      return 'Liste (L)';
    case 'LI':
      return 'Liste Öğesi (LI)';
    case 'Table':
      return 'Tablo (Table)';
    case 'TR':
      return 'Tablo Satırı (TR)';
    case 'TH':
      return 'Başlık Hücresi (TH)';
    case 'TD':
      return 'Veri Hücresi (TD)';
    case 'Figure':
      return 'Görsel / Şekil (Figure)';
    case 'Formula':
      return 'Formül (Formula)';
    case 'Caption':
      return 'Alt Yazı (Caption)';
    case 'Link':
      return 'Köprü (Link)';
    case 'Form':
      return 'Form Alanı (Form)';
    case 'Span':
      return 'Satır İçi Metin (Span)';
    case 'Artifact':
      return 'Dekoratif Öğe (Artifact)';
  }
}

export function accessibilityCategoryLabelTr(cat: AccessibilityCategory): string {
  switch (cat) {
    case 'DocumentMeta':
      return 'Belge Üstverisi';
    case 'Language':
      return 'Doğal Dil';
    case 'StructureTree':
      return 'Yapı Ağacı';
    case 'Headings':
      return 'Başlık Hiyerarşisi';
    case 'ImagesAltText':
      return 'Görsel Alt Metni';
    case 'Tables':
      return 'Tablo Yapısı';
    case 'Forms':
      return 'Form Alanları';
    case 'Links':
      return 'Köprüler';
    case 'FontsUnicode':
      return 'Yazı Tipi / Unicode';
    case 'ReadingOrder':
      return 'Okuma Sırası';
  }
}

export function accessibilitySeverityLabelTr(sev: AccessibilitySeverity): string {
  switch (sev) {
    case 'Error':
      return 'Hata';
    case 'Warning':
      return 'Uyarı';
    case 'Info':
      return 'Bilgi';
    case 'Pass':
      return 'Geçti';
  }
}

/**
 * Seçili dil (`tr-TR` / `en-US`) ve otomatik dil algılama tercihine göre
 * sistemdeki en uygun yerel TTS sesini döndürür.
 */
export function pickBestVoiceForLang(
  voices: TtsVoice[],
  targetLang: string,
  preferredVoiceId: string | null,
  autoLang: boolean,
): TtsVoice | null {
  if (voices.length === 0) return null;
  const targetPrefix = targetLang.toLowerCase().split('-')[0] || 'tr';

  if (!autoLang && preferredVoiceId) {
    const exact = voices.find((v) => v.id === preferredVoiceId);
    if (exact) return exact;
  }

  if (preferredVoiceId) {
    const exact = voices.find((v) => v.id === preferredVoiceId);
    if (exact && (!autoLang || exact.lang.toLowerCase().startsWith(targetPrefix))) {
      return exact;
    }
  }

  const sameLocale = voices.find(
    (v) => v.lang.toLowerCase() === targetLang.toLowerCase(),
  );
  if (sameLocale) return sameLocale;

  const samePrefix = voices.find((v) =>
    v.lang.toLowerCase().startsWith(targetPrefix),
  );
  if (samePrefix) return samePrefix;

  return voices[0];
}

export function formatTtsProgressTr(
  currentIndex: number,
  total: number,
  pageNumber: number,
): string {
  if (total <= 0) return '0 / 0';
  const shown = Math.max(1, Math.min(total, currentIndex + 1));
  return `Sayfa ${pageNumber} • ${shown} / ${total}`;
}
