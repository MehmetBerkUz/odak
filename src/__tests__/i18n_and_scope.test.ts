import { describe, expect, it, beforeEach } from 'vitest';
import { TR } from '../i18n/tr';
import { useWorkspaceStore } from '../state/workspaceStore';
import type { DocumentSummary } from '../types/pdf';

function collectStrings(obj: unknown): string[] {
  if (typeof obj === 'string') return [obj];
  if (Array.isArray(obj)) return obj.flatMap(collectStrings);
  if (obj && typeof obj === 'object') {
    return Object.values(obj).flatMap(collectStrings);
  }
  return [];
}

function makeDummyDoc(id: string, pages = 4): DocumentSummary {
  return {
    id,
    path: `C:\\Belgeler\\${id}.pdf`,
    display_name: `${id}.pdf`,
    page_count: pages,
    dirty: false,
    revision: 0,
    can_undo: false,
    can_redo: false,
    undo_label: null,
    redo_label: null,
    pages: Array.from({ length: pages }, (_, i) => ({
      page_number: i + 1,
      media_box: [0, 0, 595.28, 841.89],
      crop_box: [0, 0, 595.28, 841.89],
      trim_box: null,
      bleed_box: null,
      rotation: 0,
      width_pt: 595.28,
      height_pt: 841.89,
    })),
    metadata: {
      title: 'İstanbul Teknik Şartnamesi',
      author: 'Çağrı Özkan',
      subject: '',
      keywords: '',
      creator: 'OdakPDF',
      producer: 'OdakPDF',
      creation_date: '',
      mod_date: '',
    },
  };
}

describe('Turkish UI & Scope Firewall', () => {
  beforeEach(() => {
    useWorkspaceStore.setState({
      tabs: {},
      tabOrder: [],
      activeDocId: null,
      splitView: 'none',
      readingMode: false,
      reflowMode: false,
      zoomPercent: 100,
    });
  });

  it('contains valid non-empty Turkish UI strings and preserves Turkish characters', () => {
    const strings = collectStrings(TR);
    expect(strings.length).toBeGreaterThan(80);
    for (const s of strings) {
      expect(s.trim().length).toBeGreaterThan(0);
    }
    const serialized = JSON.stringify(TR);
    expect(serialized).toContain('Onaylandı');
    expect(serialized).toContain('İçerik Düzenle');
    expect(serialized).toContain('Yeniden Akış Modu');
    expect(serialized).toContain('Çevrimdışı');
  });

  it('strictly excludes forbidden security, signature, automation, AI, and cloud terms', () => {
    const serialized = JSON.stringify(TR).toLocaleLowerCase('tr-TR');
    const forbidden = [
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
    for (const term of forbidden) {
      expect(serialized).not.toContain(term);
    }
  });

  it('manages multi-tabs, split views, reading mode, and reflow mode cleanly', () => {
    const store = useWorkspaceStore.getState();
    store.upsertTabFromSummary(makeDummyDoc('belge-1', 6));
    store.upsertTabFromSummary(makeDummyDoc('belge-2', 3));

    let state = useWorkspaceStore.getState();
    expect(state.tabOrder).toEqual(['belge-1', 'belge-2']);
    expect(state.activeDocId).toBe('belge-2');

    state.setActiveDoc('belge-1');
    state.setSplitView('vertical');
    state.setPrimaryPage(4);
    state.setSecondaryPage(6);
    state.toggleReadingMode();
    state.toggleReflowMode();
    state.setZoomPercent(225);

    state = useWorkspaceStore.getState();
    expect(state.splitView).toBe('vertical');
    expect(state.readingMode).toBe(true);
    expect(state.reflowMode).toBe(true);
    expect(state.zoomPercent).toBe(225);
    expect(state.tabs['belge-1'].primaryPage).toBe(4);
    expect(state.tabs['belge-1'].secondaryPage).toBe(6);

    state.closeTabLocal('belge-1');
    state = useWorkspaceStore.getState();
    expect(state.activeDocId).toBe('belge-2');
    expect(state.tabOrder).toEqual(['belge-2']);
  });
});
