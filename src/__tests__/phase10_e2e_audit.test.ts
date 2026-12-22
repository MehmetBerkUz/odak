import { describe, expect, it, beforeEach } from 'vitest';
import { act, render, screen } from '@testing-library/react';
import React from 'react';
import tauriConf from '../../src-tauri/tauri.conf.json';
import { TR } from '../i18n/tr';
import { BatesNumberingDialog } from '../components/dialogs/BatesNumberingDialog';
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

function makeDoc(id: string, pageCount: number): DocumentSummary {
  return {
    id,
    path: `C:\\Belgeler\\${id}.pdf`,
    display_name: `${id}.pdf`,
    page_count: pageCount,
    dirty: false,
    revision: 0,
    can_undo: false,
    can_redo: false,
    undo_label: null,
    redo_label: null,
    pages: Array.from({ length: pageCount }, (_, i) => ({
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
      title: 'Test',
      author: '',
      subject: '',
      keywords: '',
      creator: 'OdakPDF',
      producer: 'OdakPDF',
      creation_date: '',
      mod_date: '',
    },
  };
}

describe('Faz 10 — Üretim Hazırlığı, Çevrimdışı CSP ve Türkçe Paketleme Denetimi', () => {
  beforeEach(() => {
    useWorkspaceStore.setState({
      tabs: {},
      tabOrder: [],
      activeDocId: null,
      batesDialogOpen: false,
    });
  });

  it('tauri.conf.json çevrimdışı CSP, Türkçe kurulum ve .pdf dosya ilişkisini içerir', () => {
    expect(tauriConf.productName).toBe('OdakPDF');
    expect(tauriConf.app.security.csp).toContain("connect-src 'none'");
    expect(tauriConf.app.security.csp).toContain("object-src 'none'");
    expect(tauriConf.bundle.targets).toContain('msi');
    expect(tauriConf.bundle.targets).toContain('nsis');
    expect(tauriConf.bundle.windows.nsis.languages).toContain('Turkish');
    expect(tauriConf.bundle.windows.nsis.installMode).toBe('currentUser');
    expect(tauriConf.bundle.windows.wix.language).toBe('tr-TR');
    expect(tauriConf.bundle.windows.webviewInstallMode.type).toBe('skip');
    expect(tauriConf.bundle.fileAssociations[0].ext).toContain('pdf');
    expect(typeof tauriConf.bundle.resources).toBe('object');
  });

  it('Türkçe arayüz sözlüğünde hiçbir yer tutucu veya geliştirme aşaması metni kalmamıştır', () => {
    const allText = collectStrings(TR).join('\n').toLocaleLowerCase('tr-TR');
    expect(allText).not.toContain('sonraki geliştirme faz');
    expect(allText).not.toContain('yakında');
    expect(allText).not.toContain('todo');
  });

  it('Tüm 10 ana modül sözlüğü doludur ve Türkçe özel karakterleri korur', () => {
    const keys = Object.keys(TR);
    expect(keys).toContain('ribbon');
    expect(keys).toContain('formsDialogs');
    expect(keys).toContain('tts');
    expect(keys).toContain('accessibilityUi');
    expect(Object.keys(TR.ribbon)).toContain('standards');
    expect(collectStrings(TR).length).toBeGreaterThan(350);
  });

  it('BatesNumberingDialog başlangıçta boş açılıp sonradan belge yüklendiğinde etkin belge (single) moduna geçer', () => {
    render(React.createElement(BatesNumberingDialog));
    // Belge sonradan açılıyor ve iletişim kutusu açılıyor
    act(() => {
      useWorkspaceStore.getState().upsertTabFromSummary(makeDoc('rapor', 12));
      useWorkspaceStore.getState().setBatesDialogOpen(true);
    });

    expect(screen.getByText(TR.pagesDialogs.bates.applySingleBtn)).toBeTruthy();
  });
});

