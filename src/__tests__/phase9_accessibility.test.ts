import { describe, expect, it } from 'vitest';
import { TR } from '../i18n/tr';
import {
  ALL_STRUCT_ROLES,
  accessibilityCategoryLabelTr,
  accessibilitySeverityLabelTr,
  formatTtsProgressTr,
  pickBestVoiceForLang,
  structRoleLabelTr,
} from '../lib/accessibilityHelpers';
import { useWorkspaceStore } from '../state/workspaceStore';
import type { TtsVoice } from '../types/pdf';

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

const SAMPLE_VOICES: TtsVoice[] = [
  { id: 'onecore:Tolga', name: 'Microsoft Tolga', lang: 'tr-TR', gender: 'Male', backend: 'Windows OneCore' },
  { id: 'sapi5:Zira', name: 'Microsoft Zira', lang: 'en-US', gender: 'Female', backend: 'Windows SAPI5' },
  { id: 'sapi5:David', name: 'Microsoft David', lang: 'en-US', gender: 'Male', backend: 'Windows SAPI5' },
];

describe('Faz 9 — Sesli Okuma (TTS) ve PDF/UA Erişilebilirlik', () => {
  it('Tüm yapı rolleri, kategoriler ve önem düzeyleri için Türkçe etiket döndürür', () => {
    expect(ALL_STRUCT_ROLES.length).toBeGreaterThanOrEqual(20);
    for (const r of ALL_STRUCT_ROLES) {
      expect(structRoleLabelTr(r).length).toBeGreaterThan(2);
    }
    expect(structRoleLabelTr('Figure')).toContain('Görsel');
    expect(accessibilityCategoryLabelTr('ImagesAltText')).toContain('Görsel');
    expect(accessibilitySeverityLabelTr('Pass')).toBe('Geçti');
    expect(accessibilitySeverityLabelTr('Error')).toBe('Hata');
  });

  it('Otomatik dil algılama açıkken Türkçe ve İngilizce için en uygun yerel sesi seçer', () => {
    const trPick = pickBestVoiceForLang(SAMPLE_VOICES, 'tr-TR', 'sapi5:Zira', true);
    expect(trPick?.id).toBe('onecore:Tolga');

    const enPick = pickBestVoiceForLang(SAMPLE_VOICES, 'en-US', 'onecore:Tolga', true);
    expect(enPick?.lang).toBe('en-US');

    const manualPick = pickBestVoiceForLang(SAMPLE_VOICES, 'tr-TR', 'sapi5:David', false);
    expect(manualPick?.id).toBe('sapi5:David');

    expect(pickBestVoiceForLang([], 'tr-TR', null, true)).toBeNull();
  });

  it('TTS ilerleme bilgisini Türkçe olarak biçimlendirir', () => {
    expect(formatTtsProgressTr(0, 5, 2)).toBe('Sayfa 2 • 1 / 5');
    expect(formatTtsProgressTr(-1, 0, 1)).toBe('0 / 0');
  });

  it('Store TTS ve Erişilebilirlik durumlarını güvenle yönetir', () => {
    const store = useWorkspaceStore.getState();
    store.setTtsRate(1.5);
    store.setTtsVolume(80);
    store.setTtsAutoLang(true);
    store.setTtsPlaybackState({ activeIndex: 2, playing: true, paused: false });
    expect(useWorkspaceStore.getState().ttsRate).toBe(1.5);
    expect(useWorkspaceStore.getState().ttsVolume).toBe(80);
    expect(useWorkspaceStore.getState().ttsActiveIndex).toBe(2);
    expect(useWorkspaceStore.getState().ttsPlaying).toBe(true);

    store.setAccessibilityDialogOpen(true);
    expect(useWorkspaceStore.getState().accessibilityDialogOpen).toBe(true);

    // Temiz sıfırlama
    store.setAccessibilityDialogOpen(false);
    store.setTtsPlaybackState({ activeIndex: -1, playing: false, paused: false });
  });

  it('TR.tts ve TR.accessibilityUi metinlerinde kapsam dışı yasaklı terim bulunmaz', () => {
    const serialized = JSON.stringify({ tts: TR.tts, accessibilityUi: TR.accessibilityUi })
      .replace(/İ/g, 'i')
      .replace(/I/g, 'ı')
      .toLowerCase();
    for (const term of FORBIDDEN_TERMS) {
      expect(serialized.includes(term)).toBe(false);
    }
  });
});
