import { beforeEach, describe, expect, it } from 'vitest';
import { TR } from '../i18n/tr';
import {
  formatBytesTr,
  formatReductionTr,
  OPTIMIZE_PRESETS,
  preflightCategoryLabelTr,
  preflightProfileLabelTr,
  preflightSeverityLabelTr,
} from '../lib/optimizeHelpers';
import { useWorkspaceStore } from '../state/workspaceStore';

describe('Phase 7: Optimize, Flatten, PDF/A, PDF/X & Preflight UI helpers', () => {
  beforeEach(() => {
    useWorkspaceStore.setState({
      optimizeDialogOpen: false,
      flattenDialogOpen: false,
      standardsDialogOpen: false,
      standardsDialogMode: 'pdfa',
      preflightDialogOpen: false,
      optimizeBusy: false,
      iccStatus: null,
      lastPreflightSummary: null,
    });
  });

  it('formats byte sizes and reduction percentages with Turkish decimal comma conventions', () => {
    expect(formatBytesTr(0)).toBe('0 B');
    expect(formatBytesTr(512)).toBe('512 B');
    expect(formatBytesTr(1536)).toBe('1,5 KB');
    expect(formatBytesTr(2 * 1024 * 1024)).toBe('2,00 MB');

    expect(formatReductionTr(512 * 1024, 42.36)).toBe('%42,4 (512,0 KB)');
    expect(formatReductionTr(0, 0)).toBe('%0,0 (0 B)');
  });

  it('provides complete presets and non-empty Turkish labels across profiles, severities and categories', () => {
    expect(OPTIMIZE_PRESETS.web.image_compression).toBe('Jpeg');
    expect(OPTIMIZE_PRESETS.balanced.color_target_dpi).toBe(150);
    expect(OPTIMIZE_PRESETS.print.image_compression).toBe('FlateLossless');

    expect(preflightProfileLabelTr('PdfA1b')).toContain('PDF/A-1b');
    expect(preflightProfileLabelTr('PdfX1a')).toContain('CMYK');
    expect(preflightSeverityLabelTr('Error')).toBe('Hata');
    expect(preflightSeverityLabelTr('Warning')).toBe('Uyarı');
    expect(preflightSeverityLabelTr('Info')).toBe('Bilgi');
    expect(preflightCategoryLabelTr('Geometry')).toBe('Kesim ve Taşma Payı');

    const texts = Object.values(TR.optimizeDialogs);
    expect(texts.length).toBeGreaterThan(60);
    for (const t of texts) {
      expect(t.trim().length).toBeGreaterThan(0);
    }
  });

  it('tracks Phase 7 dialog modal states cleanly in workspaceStore', () => {
    const store = useWorkspaceStore.getState();
    store.setOptimizeDialogOpen(true);
    expect(useWorkspaceStore.getState().optimizeDialogOpen).toBe(true);

    store.setFlattenDialogOpen(true);
    expect(useWorkspaceStore.getState().flattenDialogOpen).toBe(true);

    store.openStandardsDialog('pdfx');
    expect(useWorkspaceStore.getState().standardsDialogOpen).toBe(true);
    expect(useWorkspaceStore.getState().standardsDialogMode).toBe('pdfx');

    store.setPreflightDialogOpen(true);
    expect(useWorkspaceStore.getState().preflightDialogOpen).toBe(true);
  });
});
