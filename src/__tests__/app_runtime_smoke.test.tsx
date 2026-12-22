import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { App } from '../App';
import { TR } from '../i18n/tr';
import { useWorkspaceStore } from '../state/workspaceStore';
import type { AnnotationRecord, DocumentSummary, RibbonTabId, SidebarTabId } from '../types/pdf';

function makeDoc(id: string, pageCount: number): DocumentSummary {
  return {
    id,
    path: `C:\\Belgeler\\${id}.pdf`,
    display_name: `${id}.pdf`,
    page_count: pageCount,
    dirty: false,
    revision: 1,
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
      title: 'Türkçe Test Belgesi',
      author: 'Mehmet Berk',
      subject: 'Kapsamlı Çalışma Zamanı Denetimi',
      keywords: 'PDF, Türkçe, Çevrimdışı',
      creator: 'OdakPDF',
      producer: 'OdakPDF',
      creation_date: '18.12.2026',
      mod_date: '18.12.2026',
    },
  };
}

describe('App — Tam Çalışma Zamanı (Runtime) Arayüz, Katman ve İletişim Kutusu Denetimi', () => {
  afterEach(() => {
    cleanup();
  });

  beforeEach(() => {
    useWorkspaceStore.setState({
      tabs: {},
      tabOrder: [],
      activeDocId: null,
      activeRibbonTab: 'file',
      activeSidebar: 'thumbnails',
      splitView: 'none',
      readingMode: false,
      reflowMode: false,
      editTool: 'none',
      annotTool: 'none',
      formDesignerMode: false,
      allAnnotations: [],
      selectedAnnotId: null,
      stampDialogOpen: false,
      commentSummaryDialogOpen: false,
      hyperlinkDialogOpen: false,
      pendingHyperlinkRect: null,
      ttsBarOpen: false,
    });
  });

  it('Tüm uygulama ağacını (<App />) hatasız monte eder, tüm şerit ve kenar çubuğu sekmelerini gezer', () => {
    render(<App />);

    // Boş karşılama ekranı Türkçe başlıkla görünür
    expect(screen.getAllByText(TR.app.emptyTitle).length).toBeGreaterThan(0);

    // 3 sayfalı Türkçe belge aç
    act(() => {
      useWorkspaceStore.getState().upsertTabFromSummary(makeDoc('sozlesme_2026', 3));
    });
    expect(screen.getAllByText('sozlesme_2026.pdf').length).toBeGreaterThan(0);

    // Tüm 8 Şerit (Ribbon) sekmesini gez
    const ribbonTabs: RibbonTabId[] = [
      'file',
      'view',
      'edit',
      'pages',
      'annotate',
      'convert',
      'forms',
      'standards',
    ];
    for (const tabId of ribbonTabs) {
      act(() => {
        useWorkspaceStore.getState().setRibbonTab(tabId);
      });
      expect(useWorkspaceStore.getState().activeRibbonTab).toBe(tabId);
    }

    // Etkin sekmeye tekrar basıldığında kenar çubuğu daraltılır ('none'), ardından tüm 7 panel tek tek açılır
    act(() => {
      useWorkspaceStore.getState().setSidebar('thumbnails');
    });
    expect(useWorkspaceStore.getState().activeSidebar).toBe('none');

    const sidebarTabs: SidebarTabId[] = [
      'thumbnails',
      'bookmarks',
      'layers',
      'search',
      'comments',
      'attachments',
      'accessibility',
    ];
    for (const sideId of sidebarTabs) {
      act(() => {
        useWorkspaceStore.getState().setSidebar(sideId);
      });
      expect(useWorkspaceStore.getState().activeSidebar).toBe(sideId);
    }

    // Bölünmüş görünüm (Dikey / Yatay), Yeniden Akış (Reflow) ve Okuma Modu geçişleri
    act(() => {
      useWorkspaceStore.getState().setSplitView('vertical');
    });
    expect(screen.getByText(TR.viewport.activePaneSecondary)).toBeTruthy();

    act(() => {
      useWorkspaceStore.getState().setSplitView('none');
      useWorkspaceStore.getState().toggleReflowMode();
    });
    expect(screen.getByText(TR.reflow.header)).toBeTruthy();

    act(() => {
      useWorkspaceStore.getState().toggleReflowMode();
      useWorkspaceStore.getState().setReadingMode(true);
    });
    expect(screen.getByText(TR.viewport.exitReadingMode)).toBeTruthy();

    // Escape tuşu Okuma Modundan çıkmalı
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(useWorkspaceStore.getState().readingMode).toBe(false);
  });

  it('CanvasAnnotOverlay açıklama düğmeleri düzenleme veya form tasarımı modunda tıklamaları engellemez', () => {
    const sampleAnnot: AnnotationRecord = {
      annot_id: [42, 0],
      nm: 'odak-test-annot-1',
      page_number: 1,
      kind: 'StickyNote',
      rect: [100, 700, 124, 724],
      quad_points: [],
      ink_paths: [],
      vertices: [],
      line_points: null,
      callout_points: [],
      color_rgb: [1, 0.85, 0.1],
      interior_rgb: null,
      opacity: 1,
      border_width: 1,
      author: 'Çağrı',
      subject: 'Yapışkan Not',
      contents: 'Deneme notu',
      created_date: '',
      modified_date: '',
      state: 'None',
      in_reply_to_nm: null,
      reply_type: null,
      icon_name: 'Comment',
      stamp_name: null,
      measure_value: null,
      measure_unit: null,
      measure_display: null,
      attachment_filename: null,
      attachment_size: null,
    };

    render(<App />);
    act(() => {
      useWorkspaceStore.getState().upsertTabFromSummary(makeDoc('katman_testi', 2));
      useWorkspaceStore.setState({ allAnnotations: [sampleAnnot] });
    });

    const annotBtn = document.querySelector('button[data-annot-ui="true"]') as HTMLButtonElement | null;
    expect(annotBtn).toBeTruthy();
    expect(annotBtn?.className).toContain('pointer-events-auto');

    // Metin düzenleme aracına geçildiğinde açıklama düğmesi pointer-events-none olmalı
    act(() => {
      useWorkspaceStore.getState().setEditTool('editText');
    });
    expect(annotBtn?.className).toContain('pointer-events-none');

    // Form tasarımcısı açıldığında da pointer-events-none kalmalı
    act(() => {
      useWorkspaceStore.getState().setEditTool('none');
      useWorkspaceStore.getState().setFormDesignerMode(true);
    });
    expect(annotBtn?.className).toContain('pointer-events-none');
  });

  it('StampPickerDialog, CommentSummaryDialog ve HyperlinkDialog açıldığında güncel depo durumuyla eşitlenir', () => {
    render(<App />);
    act(() => {
      useWorkspaceStore.getState().upsertTabFromSummary(makeDoc('uzun_belge', 10));
    });

    // 1. StampPickerDialog: mağazada pendingStampConfig değiştiğinde iletişim kutusuna yansımalı
    act(() => {
      useWorkspaceStore.getState().setPendingStampConfig({
        ...useWorkspaceStore.getState().pendingStampConfig,
        reviewerName: 'Ayşe Yılmaz',
        titleOverride: 'ÖZEL ONAY',
      });
      useWorkspaceStore.getState().setStampDialogOpen(true);
    });
    expect((screen.getByPlaceholderText('Ör. Mehmet Berk') as HTMLInputElement).value).toBe(
      'Ayşe Yılmaz',
    );
    act(() => {
      useWorkspaceStore.getState().setStampDialogOpen(false);
    });

    // 2. CommentSummaryDialog: annotSortBy güncellendiğinde seçili sıralamayı almalı
    act(() => {
      useWorkspaceStore.setState({ annotSortBy: 'Author' });
      useWorkspaceStore.getState().setCommentSummaryDialogOpen(true);
    });
    const summarySelect = screen.getByDisplayValue(TR.annot.sortAuthor);
    expect(summarySelect).toBeTruthy();
    act(() => {
      useWorkspaceStore.getState().setCommentSummaryDialogOpen(false);
    });

    // 3. HyperlinkDialog: hedef sayfa 9 iken 2 sayfalı belgeye geçildiğinde hedef sayfa <= 2 olarak sınırlandırılmalı
    act(() => {
      useWorkspaceStore.setState({
        hyperlinkDialogOpen: true,
        pendingHyperlinkRect: [72, 680, 220, 710],
      });
    });
    const pageInput = document.querySelector(
      'input[type="number"][min="1"][max="10"]',
    ) as HTMLInputElement;
    expect(pageInput).toBeTruthy();
    fireEvent.change(pageInput, { target: { value: '9' } });
    expect(pageInput.value).toBe('9');

    act(() => {
      useWorkspaceStore.getState().closeHyperlinkDialog();
      useWorkspaceStore.getState().upsertTabFromSummary(makeDoc('kisa_belge', 2));
      useWorkspaceStore.setState({
        hyperlinkDialogOpen: true,
        pendingHyperlinkRect: [72, 680, 220, 710],
      });
    });
    const clampedInput = document.querySelector(
      'input[type="number"][min="1"][max="2"]',
    ) as HTMLInputElement;
    expect(clampedInput).toBeTruthy();
    expect(Number(clampedInput.value)).toBeLessThanOrEqual(2);
  });
});
