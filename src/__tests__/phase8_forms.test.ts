import { describe, expect, it } from 'vitest';
import { TR } from '../i18n/tr';
import {
  calcOpLabelTr,
  formFieldKindLabelTr,
  formFormatKindLabelTr,
  slugifyTurkishFieldName,
  validateFieldValuePreviewTr,
  validateTurkishTcKimlik,
  visibilityOpLabelTr,
} from '../lib/formHelpers';
import { useWorkspaceStore } from '../state/workspaceStore';
import type { ValidationSpec } from '../types/pdf';

const FORBIDDEN_TERMS = [
  'şifrele',
  'parola',
  'redaksiyon',
  'karartma',
  'sansür',
  'elektronik imza',
  'dijital imza',
  'imza alanı',
  'eylem sihirbazı',
  'yapay zeka',
  'yapay zekâ',
  'bulut eşitleme',
  'oturum aç',
  'lisans anahtarı',
  'telemetri',
];

const emptyVal: ValidationSpec = {
  format: 'None',
  min_number: null,
  max_number: null,
  pattern: null,
  custom_js: null,
  custom_error_tr: null,
};

describe('Faz 8 — Form Yardımcıları, Türkçe Doğrulama ve Araç İzolasyonu', () => {
  it('Türkçe karakterli etiketlerden doğru form alan adı (slug) üretir', () => {
    expect(slugifyTurkishFieldName('Adı Soyadı:')).toBe('adi_soyadi');
    expect(slugifyTurkishFieldName('İkamet İli / Şehir')).toBe('ikamet_ili_sehir');
    expect(slugifyTurkishFieldName('ÖĞRENCİ ÇALIŞMA ÜCRETİ (₺)')).toBe('ogrenci_calisma_ucreti');
    expect(slugifyTurkishFieldName('Işık Hızı')).toBe('isik_hizi');
    expect(slugifyTurkishFieldName('!!!', 4)).toBe('alan_4');
  });

  it('Resmi 11 haneli T.C. Kimlik Numarası doğrulamasını uygular', () => {
    expect(validateTurkishTcKimlik('10000000146')).toBe(true);
    expect(validateTurkishTcKimlik('12345678901')).toBe(false);
    expect(validateTurkishTcKimlik('01234567890')).toBe(false);
    expect(validateTurkishTcKimlik('123')).toBe(false);
  });

  it('Türkçe sayı, tarih, e-posta, zorunluluk ve aralık önizlemelerini doğrular', () => {
    expect(validateFieldValuePreviewTr('', emptyVal, true).valid).toBe(false);
    expect(validateFieldValuePreviewTr('', emptyVal, false).valid).toBe(true);

    expect(
      validateFieldValuePreviewTr('1.250,50', { ...emptyVal, format: 'NumberTr', min_number: 1000 }, false).valid,
    ).toBe(true);
    expect(
      validateFieldValuePreviewTr('99,50', { ...emptyVal, format: 'CurrencyTry', min_number: 100 }, false).valid,
    ).toBe(false);

    expect(
      validateFieldValuePreviewTr('18.12.2026', { ...emptyVal, format: 'DateTr' }, false).valid,
    ).toBe(true);
    expect(
      validateFieldValuePreviewTr('31.02.2026', { ...emptyVal, format: 'DateTr' }, false).valid,
    ).toBe(false);

    expect(
      validateFieldValuePreviewTr('ornek@alanadi.com.tr', { ...emptyVal, format: 'Email' }, false).valid,
    ).toBe(true);
    expect(
      validateFieldValuePreviewTr('hatali-eposta', { ...emptyVal, format: 'Email' }, false).valid,
    ).toBe(false);
  });

  it('Türkçe etiket yardımcılarını döndürür', () => {
    expect(formFieldKindLabelTr('Text')).toBe('Metin Alanı');
    expect(formFieldKindLabelTr('ListBox')).toBe('Liste Kutusu');
    expect(formFormatKindLabelTr('TurkishTcKimlik')).toContain('T.C. Kimlik');
    expect(calcOpLabelTr('Product')).toContain('PRD');
    expect(visibilityOpLabelTr('Checked')).toBe('İşaretliyse');
  });

  it('Form tasarımcı, düzenleme ve açıklama araçları birbirini temiz şekilde izole eder', () => {
    const store = useWorkspaceStore.getState();
    store.setEditTool('editText');
    expect(useWorkspaceStore.getState().editTool).toBe('editText');

    store.setFormTool('Text');
    expect(useWorkspaceStore.getState().formDesignerMode).toBe(true);
    expect(useWorkspaceStore.getState().activeFormTool).toBe('Text');
    expect(useWorkspaceStore.getState().editTool).toBe('none');
    expect(useWorkspaceStore.getState().annotTool).toBe('none');

    store.setAnnotTool('stickyNote');
    expect(useWorkspaceStore.getState().annotTool).toBe('stickyNote');
    expect(useWorkspaceStore.getState().formDesignerMode).toBe(false);
    expect(useWorkspaceStore.getState().activeFormTool).toBe('none');

    store.setFormDesignerMode(true);
    expect(useWorkspaceStore.getState().formDesignerMode).toBe(true);
    expect(useWorkspaceStore.getState().annotTool).toBe('none');

    // Temiz başlangıç durumuna döndür
    store.setFormDesignerMode(false);
    expect(useWorkspaceStore.getState().formDesignerMode).toBe(false);
  });

  it('TR.formsDialogs metinlerinde kapsam dışı yasaklı terim bulunmaz', () => {
    const serialized = JSON.stringify(TR.formsDialogs)
      .replace(/İ/g, 'i')
      .replace(/I/g, 'ı')
      .toLowerCase();
    for (const term of FORBIDDEN_TERMS) {
      expect(serialized.includes(term)).toBe(false);
    }
  });
});
