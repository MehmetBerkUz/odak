import type {
  CalcOp,
  FieldFormatKind,
  FormFieldKind,
  ValidationSpec,
  VisibilityOp,
} from '../types/pdf';

export function formFieldKindLabelTr(kind: FormFieldKind): string {
  switch (kind) {
    case 'Text':
      return 'Metin Alanı';
    case 'Checkbox':
      return 'Onay Kutusu';
    case 'Radio':
      return 'Radyo Düğmesi';
    case 'Dropdown':
      return 'Açılır Liste';
    case 'ListBox':
      return 'Liste Kutusu';
  }
}

export function formFormatKindLabelTr(fmt: FieldFormatKind): string {
  switch (fmt) {
    case 'None':
      return 'Biçim Yok (Serbest Metin)';
    case 'NumberTr':
      return 'Türkçe Sayı (1.250,50)';
    case 'NumberEn':
      return 'İngilizce Sayı (1250.50)';
    case 'CurrencyTry':
      return 'Türk Lirası (₺)';
    case 'Percent':
      return 'Yüzde (%)';
    case 'DateTr':
      return 'Tarih (GG.AA.YYYY)';
    case 'DateIso':
      return 'ISO Tarihi (YYYY-AA-GG)';
    case 'Email':
      return 'E-posta Adresi';
    case 'TurkishTcKimlik':
      return 'T.C. Kimlik No (11 Hane)';
    case 'Regex':
      return 'Düzenli İfade (Regex)';
  }
}

export function calcOpLabelTr(op: CalcOp): string {
  switch (op) {
    case 'Sum':
      return 'Toplam (SUM)';
    case 'Product':
      return 'Çarpım (PRD)';
    case 'Average':
      return 'Ortalama (AVG)';
    case 'Min':
      return 'En Küçük (MIN)';
    case 'Max':
      return 'En Büyük (MAX)';
  }
}

export function visibilityOpLabelTr(op: VisibilityOp): string {
  switch (op) {
    case 'Equals':
      return 'Eşittir';
    case 'NotEquals':
      return 'Eşit Değildir';
    case 'Contains':
      return 'İçerir';
    case 'NotEmpty':
      return 'Boş Değilse';
    case 'IsEmpty':
      return 'Boşsa';
    case 'GreaterThan':
      return 'Büyüktür (>)';
    case 'LessThan':
      return 'Küçüktür (<)';
    case 'Checked':
      return 'İşaretliyse';
    case 'Unchecked':
      return 'İşaretsizse';
  }
}

/** Türkçe karakterleri doğru şekilde küçülterek temiz form alan adı üretir. */
export function slugifyTurkishFieldName(raw: string, fallbackIndex = 1): string {
  const lower = raw
    .normalize('NFC')
    .replace(/İ/g, 'i')
    .replace(/I/g, 'ı')
    .toLowerCase();

  let slug = '';
  let lastUs = false;
  for (const ch of lower) {
    let mapped = '';
    switch (ch) {
      case 'ç':
        mapped = 'c';
        break;
      case 'ğ':
        mapped = 'g';
        break;
      case 'ı':
        mapped = 'i';
        break;
      case 'ö':
        mapped = 'o';
        break;
      case 'ş':
        mapped = 's';
        break;
      case 'ü':
        mapped = 'u';
        break;
      default:
        if (/^[a-z0-9]$/.test(ch)) {
          mapped = ch;
        }
        break;
    }
    if (mapped) {
      slug += mapped;
      lastUs = false;
    } else if (!lastUs && slug.length > 0) {
      slug += '_';
      lastUs = true;
    }
  }
  const trimmed = slug.replace(/^_+|_+$/g, '');
  return trimmed.length > 0 ? trimmed : `alan_${fallbackIndex}`;
}

/** Resmi 11 haneli T.C. Kimlik Numarası doğrulama algoritması. */
export function validateTurkishTcKimlik(raw: string): boolean {
  const t = raw.trim();
  if (!/^\d{11}$/.test(t) || t[0] === '0') {
    return false;
  }
  const d = Array.from(t, (c) => Number(c));
  const oddSum = d[0] + d[2] + d[4] + d[6] + d[8];
  const evenSum = d[1] + d[3] + d[5] + d[7];
  const d10 = (((oddSum * 7 - evenSum) % 10) + 10) % 10;
  if (d10 !== d[9]) {
    return false;
  }
  const sum10 = d.slice(0, 10).reduce((a, b) => a + b, 0);
  return sum10 % 10 === d[10];
}

function parseFlexibleNumberTr(raw: string): number | null {
  const cleaned = raw.trim().replace(/[₺$€%\s]/g, '');
  if (!cleaned) return null;
  if (cleaned.includes(',')) {
    const normalized = cleaned.replace(/\./g, '').replace(',', '.');
    if (!/^[+-]?\d+(\.\d+)?$/.test(normalized)) return null;
    const n = Number(normalized);
    return Number.isFinite(n) ? n : null;
  }
  if (/^[+-]?\d{1,3}(\.\d{3})+$/.test(cleaned)) {
    const n = Number(cleaned.replace(/\./g, ''));
    return Number.isFinite(n) ? n : null;
  }
  if (!/^[+-]?\d+(\.\d+)?$/.test(cleaned)) return null;
  const n = Number(cleaned);
  return Number.isFinite(n) ? n : null;
}

/** Anlık istemci tarafı doğrulama önizlemesi (sunucu doğrulamasıyla tutarlı). */
export function validateFieldValuePreviewTr(
  value: string,
  validation: ValidationSpec,
  required: boolean,
): { valid: boolean; message: string | null } {
  const trimmed = value.trim();
  if (!trimmed) {
    if (required) {
      return { valid: false, message: 'Bu alan zorunludur.' };
    }
    return { valid: true, message: null };
  }

  const customErr = validation.custom_error_tr?.trim() || null;
  const fail = (fallback: string) => ({ valid: false, message: customErr ?? fallback });

  switch (validation.format) {
    case 'None': {
      const num = parseFlexibleNumberTr(trimmed);
      if (validation.min_number !== null && num !== null && num < validation.min_number) {
        return fail(`Değer en az ${validation.min_number} olmalıdır.`);
      }
      if (validation.max_number !== null && num !== null && num > validation.max_number) {
        return fail(`Değer en fazla ${validation.max_number} olmalıdır.`);
      }
      return { valid: true, message: null };
    }
    case 'NumberTr':
    case 'CurrencyTry':
    case 'Percent': {
      const num = parseFlexibleNumberTr(trimmed);
      if (num === null) {
        return fail('Geçerli bir Türkçe sayı girin (ör. 1.250,50).');
      }
      if (validation.min_number !== null && num < validation.min_number) {
        return fail(`Değer en az ${validation.min_number} olmalıdır.`);
      }
      if (validation.max_number !== null && num > validation.max_number) {
        return fail(`Değer en fazla ${validation.max_number} olmalıdır.`);
      }
      return { valid: true, message: null };
    }
    case 'NumberEn': {
      const clean = trimmed.replace(/[$,\s]/g, '');
      if (!/^[+-]?\d+(\.\d+)?$/.test(clean)) {
        return fail('Geçerli bir ondalık sayı girin (ör. 1250.50).');
      }
      const num = Number(clean);
      if (validation.min_number !== null && num < validation.min_number) {
        return fail(`Değer en az ${validation.min_number} olmalıdır.`);
      }
      if (validation.max_number !== null && num > validation.max_number) {
        return fail(`Değer en fazla ${validation.max_number} olmalıdır.`);
      }
      return { valid: true, message: null };
    }
    case 'DateTr': {
      const m = /^(\d{2})\.(\d{2})\.(\d{4})$/.exec(trimmed);
      if (!m) {
        return fail('Geçerli bir tarih girin (GG.AA.YYYY, örn. 18.12.2026).');
      }
      const day = Number(m[1]);
      const month = Number(m[2]);
      const year = Number(m[3]);
      const d = new Date(year, month - 1, day);
      if (d.getFullYear() !== year || d.getMonth() !== month - 1 || d.getDate() !== day) {
        return fail('Geçersiz takvim tarihi.');
      }
      return { valid: true, message: null };
    }
    case 'DateIso': {
      const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(trimmed);
      if (!m) {
        return fail('Geçerli bir ISO tarihi girin (YYYY-AA-GG).');
      }
      const year = Number(m[1]);
      const month = Number(m[2]);
      const day = Number(m[3]);
      const d = new Date(year, month - 1, day);
      if (d.getFullYear() !== year || d.getMonth() !== month - 1 || d.getDate() !== day) {
        return fail('Geçersiz ISO takvim tarihi.');
      }
      return { valid: true, message: null };
    }
    case 'Email':
      return /^[^\s@]+@[^\s@]+\.[^\s@]{2,}$/.test(trimmed)
        ? { valid: true, message: null }
        : fail('Geçerli bir e-posta adresi girin.');
    case 'TurkishTcKimlik':
      return validateTurkishTcKimlik(trimmed)
        ? { valid: true, message: null }
        : fail('Geçerli 11 haneli T.C. Kimlik Numarası girin.');
    case 'Regex': {
      const pat = validation.pattern?.trim();
      if (!pat) return { valid: true, message: null };
      try {
        return new RegExp(pat).test(trimmed)
          ? { valid: true, message: null }
          : fail('Girilen değer belirtilen desenle eşleşmiyor.');
      } catch {
        return { valid: false, message: 'Geçersiz düzenli ifade kuralı.' };
      }
    }
  }
}
