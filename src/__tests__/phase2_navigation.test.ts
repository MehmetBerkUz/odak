import { describe, expect, it, beforeEach } from 'vitest';
import {
  addChildBookmark,
  deleteBookmarkNode,
  moveBookmarkSibling,
  pdfRectToViewportRect,
  updateBookmarkNode,
} from '../lib/bookmarksTree';
import { useWorkspaceStore } from '../state/workspaceStore';
import type { BookmarkNode, DocumentSearchHit, DocumentSummary, PageGeometry } from '../types/pdf';

function makeNode(id: string, title: string, page = 1): BookmarkNode {
  return {
    id,
    title,
    target_page: page,
    dest_type: 'Fit',
    dest_top: null,
    dest_zoom: null,
    color_rgb: null,
    bold: false,
    italic: false,
    expanded: true,
    children: [],
  };
}

describe('Phase 2 Navigation, Bookmarks Tree, Highlights & Reflow State', () => {
  beforeEach(() => {
    useWorkspaceStore.setState({
      tabs: {},
      tabOrder: [],
      activeDocId: null,
      docSearchHits: [],
      activeHitIndex: -1,
      reflowTheme: 'light',
      reflowFontSize: 16,
    });
  });

  it('supports nested bookmark addChild, rename, sibling move, and delete', () => {
    const roots = [makeNode('r1', '1. Bölüm: İstanbul', 1), makeNode('r2', '2. Bölüm: İzmir', 3)];
    const withChild = addChildBookmark(roots, 'r1', makeNode('c1', '1.1 Şişli', 2));
    expect(withChild[0].children).toHaveLength(1);
    expect(withChild[0].children[0].title).toBe('1.1 Şişli');

    const renamed = updateBookmarkNode(withChild, 'c1', {
      title: '1.1 Şişli Güncel',
      bold: true,
    });
    expect(renamed[0].children[0].title).toBe('1.1 Şişli Güncel');
    expect(renamed[0].children[0].bold).toBe(true);

    const moved = moveBookmarkSibling(renamed, 'r2', 'up');
    expect(moved.map((n) => n.id)).toEqual(['r2', 'r1']);

    const deleted = deleteBookmarkNode(moved, 'c1');
    expect(deleted[1].children).toHaveLength(0);
  });

  it('transforms PDF bottom-left rects into rotated viewport percentages', () => {
    const geom0: PageGeometry = {
      page_number: 1,
      media_box: [0, 0, 500, 1000],
      crop_box: [0, 0, 500, 1000],
      trim_box: null,
      bleed_box: null,
      rotation: 0,
      width_pt: 500,
      height_pt: 1000,
    };
    const r0 = pdfRectToViewportRect([50, 750, 250, 800], geom0);
    expect(r0.leftPct).toBeCloseTo(10, 2);
    expect(r0.topPct).toBeCloseTo(20, 2);
    expect(r0.widthPct).toBeCloseTo(40, 2);
    expect(r0.heightPct).toBeCloseTo(5, 2);

    const geom90: PageGeometry = { ...geom0, rotation: 90, width_pt: 1000, height_pt: 500 };
    const r90 = pdfRectToViewportRect([50, 750, 250, 800], geom90);
    expect(r90.leftPct).toBeCloseTo(75, 2);
    expect(r90.topPct).toBeCloseTo(10, 2);
  });

  it('navigates document search hits across pages and manages reflow theme/size', () => {
    const summary: DocumentSummary = {
      id: 'doc-tr',
      path: null,
      display_name: 'istanbul.pdf',
      page_count: 5,
      dirty: false,
      revision: 1,
      can_undo: false,
      can_redo: false,
      undo_label: null,
      redo_label: null,
      pages: Array.from({ length: 5 }, (_, i) => ({
        page_number: i + 1,
        media_box: [0, 0, 595, 842],
        crop_box: [0, 0, 595, 842],
        trim_box: null,
        bleed_box: null,
        rotation: 0,
        width_pt: 595,
        height_pt: 842,
      })),
      metadata: {
        title: 'İstanbul',
        author: '',
        subject: '',
        keywords: '',
        creator: '',
        producer: '',
        creation_date: '',
        mod_date: '',
      },
    };
    const store = useWorkspaceStore.getState();
    store.upsertTabFromSummary(summary);

    const hits: DocumentSearchHit[] = [
      {
        page_number: 2,
        match_index: 0,
        matched_text: 'İSTANBUL',
        snippet: '…İSTANBUL merkez…',
        rects: [[50, 700, 150, 720]],
      },
      {
        page_number: 4,
        match_index: 0,
        matched_text: 'istanbul',
        snippet: '…istanbul şubesi…',
        rects: [[50, 600, 130, 620]],
      },
    ];
    store.setDocSearchHits(hits, 0);
    expect(useWorkspaceStore.getState().tabs['doc-tr'].primaryPage).toBe(2);

    useWorkspaceStore.getState().nextSearchHit();
    expect(useWorkspaceStore.getState().activeHitIndex).toBe(1);
    expect(useWorkspaceStore.getState().tabs['doc-tr'].primaryPage).toBe(4);

    useWorkspaceStore.getState().prevSearchHit();
    expect(useWorkspaceStore.getState().activeHitIndex).toBe(0);
    expect(useWorkspaceStore.getState().tabs['doc-tr'].primaryPage).toBe(2);

    useWorkspaceStore.getState().setReflowTheme('sepia');
    useWorkspaceStore.getState().setReflowFontSize(22);
    expect(useWorkspaceStore.getState().reflowTheme).toBe('sepia');
    expect(useWorkspaceStore.getState().reflowFontSize).toBe(22);
  });
});
