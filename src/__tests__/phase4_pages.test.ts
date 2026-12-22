import { beforeEach, describe, expect, it } from 'vitest';
import {
  formatBatesPreview,
  mmToPt,
  parseRangeSummary,
  ptToMm,
  reorderArray,
} from '../lib/pageHelpers';
import { useWorkspaceStore } from '../state/workspaceStore';

describe('Phase 4 Page Management Helpers & Dialog State', () => {
  beforeEach(() => {
    useWorkspaceStore.setState({
      mergeDialogOpen: false,
      splitDialogOpen: false,
      organizerModalOpen: false,
      replacePagesDialogOpen: false,
      replaceDefaultPage: null,
      insertBlankDialogOpen: false,
      scanDialogOpen: false,
      cropResizeDialogOpen: false,
      cropResizeTab: 'crop',
      batesDialogOpen: false,
    });
  });

  it('reorders page arrays, converts mm/pt accurately, parses ranges, and formats Turkish Bates labels', () => {
    expect(reorderArray([1, 2, 3, 4], 3, 1)).toEqual([1, 4, 2, 3]);
    expect(reorderArray([1, 2, 3], 0, 5)).toEqual([1, 2, 3]);

    const a4WidthPt = mmToPt(210);
    expect(a4WidthPt).toBeCloseTo(595.28, 1);
    expect(ptToMm(a4WidthPt)).toBeCloseTo(210, 1);

    expect(formatBatesPreview('DOSYA-İST-', '-ŞUB', 6, 42)).toBe(
      'DOSYA-İST-000042-ŞUB',
    );
    expect(parseRangeSummary('1-3, 5, 7-8', 10)).toEqual([1, 2, 3, 5, 7, 8]);
    expect(parseRangeSummary('1-12', 10)).toEqual([]);
  });

  it('manages all Phase 4 dialog visibility flags and tab selections in workspaceStore', () => {
    const st = useWorkspaceStore.getState();

    st.setMergeDialogOpen(true);
    expect(useWorkspaceStore.getState().mergeDialogOpen).toBe(true);
    st.setMergeDialogOpen(false);
    expect(useWorkspaceStore.getState().mergeDialogOpen).toBe(false);

    st.setSplitDialogOpen(true);
    expect(useWorkspaceStore.getState().splitDialogOpen).toBe(true);

    st.setOrganizerModalOpen(true);
    expect(useWorkspaceStore.getState().organizerModalOpen).toBe(true);

    st.openReplacePagesDialog(3);
    expect(useWorkspaceStore.getState().replacePagesDialogOpen).toBe(true);
    expect(useWorkspaceStore.getState().replaceDefaultPage).toBe(3);
    st.closeReplacePagesDialog();
    expect(useWorkspaceStore.getState().replacePagesDialogOpen).toBe(false);
    expect(useWorkspaceStore.getState().replaceDefaultPage).toBeNull();

    st.setInsertBlankDialogOpen(true);
    expect(useWorkspaceStore.getState().insertBlankDialogOpen).toBe(true);

    st.setScanDialogOpen(true);
    expect(useWorkspaceStore.getState().scanDialogOpen).toBe(true);

    st.openCropResizeDialog('resize');
    expect(useWorkspaceStore.getState().cropResizeDialogOpen).toBe(true);
    expect(useWorkspaceStore.getState().cropResizeTab).toBe('resize');
    st.closeCropResizeDialog();
    expect(useWorkspaceStore.getState().cropResizeDialogOpen).toBe(false);

    st.setBatesDialogOpen(true);
    expect(useWorkspaceStore.getState().batesDialogOpen).toBe(true);
  });
});
