import { beforeEach, describe, expect, it } from 'vitest';
import { pdfRectToViewportRect, viewportNormToPdfRect } from '../lib/bookmarksTree';
import { parse3DMesh, parseObjMesh, parseStlMesh } from '../lib/model3dParser';
import { useWorkspaceStore } from '../state/workspaceStore';
import type { PageGeometry } from '../types/pdf';

function makeGeom(rotation: number): PageGeometry {
  return {
    page_number: 1,
    media_box: [0, 0, 620, 880],
    crop_box: [20, 30, 615.28, 871.89],
    trim_box: null,
    bleed_box: null,
    rotation,
    width_pt: rotation % 180 === 90 ? 841.89 : 595.28,
    height_pt: rotation % 180 === 90 ? 595.28 : 841.89,
  };
}

describe('Phase 3 In-Page Editing, Coords & Offline 3D Parsing', () => {
  beforeEach(() => {
    useWorkspaceStore.setState({
      editTool: 'none',
      activeShapeKind: 'Rectangle',
      selectedNodeIds: [],
      activeEditParagraphId: null,
      pendingFlowFrames: [],
      pendingHyperlinkRect: null,
      headerFooterDialogOpen: false,
      watermarkDialogOpen: false,
      watermarkDialogTab: 'watermark',
      hyperlinkDialogOpen: false,
    });
  });

  it('round-trips pdfRectToViewportRect and viewportNormToPdfRect accurately across 0/90/180/270 rotations', () => {
    const sampleRect: [number, number, number, number] = [95.5, 180.25, 412.75, 560.5];
    for (const rot of [0, 90, 180, 270]) {
      const geom = makeGeom(rot);
      const vp = pdfRectToViewportRect(sampleRect, geom);
      const roundTrip = viewportNormToPdfRect(
        vp.leftPct / 100,
        vp.topPct / 100,
        (vp.leftPct + vp.widthPct) / 100,
        (vp.topPct + vp.heightPct) / 100,
        geom,
      );
      for (let i = 0; i < 4; i++) {
        expect(roundTrip[i]).toBeCloseTo(sampleRect[i], 3);
      }
    }
  });

  it('manages edit tools, additive node selection, flow frames, and Phase 3 dialog state cleanly', () => {
    const store = useWorkspaceStore.getState();

    store.setEditTool('editText');
    expect(useWorkspaceStore.getState().editTool).toBe('editText');
    // Aynı araca tekrar basınca devre dışı kalır
    useWorkspaceStore.getState().setEditTool('editText');
    expect(useWorkspaceStore.getState().editTool).toBe('none');

    // Tekil ve Shift+Tıklama çoklu seçimi
    useWorkspaceStore.getState().toggleSelectedNodeId('p-1', false);
    useWorkspaceStore.getState().toggleSelectedNodeId('p-2', true);
    expect(useWorkspaceStore.getState().selectedNodeIds).toEqual(['p-1', 'p-2']);
    useWorkspaceStore.getState().toggleSelectedNodeId('p-1', true);
    expect(useWorkspaceStore.getState().selectedNodeIds).toEqual(['p-2']);

    // Araç değişiminde seçim temizlenir
    useWorkspaceStore.getState().setEditTool('linkBlocks');
    expect(useWorkspaceStore.getState().selectedNodeIds).toEqual([]);

    // Sayfalar arası FlowFrame biriktirme ve temizleme
    useWorkspaceStore.getState().addPendingFlowFrame({
      page_number: 1,
      rect: [50, 400, 280, 760],
      frame_tag: 'Ç1',
    });
    useWorkspaceStore.getState().addPendingFlowFrame({
      page_number: 2,
      rect: [310, 400, 540, 760],
      frame_tag: 'Ç2',
    });
    expect(useWorkspaceStore.getState().pendingFlowFrames).toHaveLength(2);
    useWorkspaceStore.getState().clearPendingFlowFrames();
    expect(useWorkspaceStore.getState().pendingFlowFrames).toHaveLength(0);

    // Filigran / Arka Plan ve Köprü iletişim kutuları
    useWorkspaceStore.getState().openWatermarkDialog('background');
    expect(useWorkspaceStore.getState().watermarkDialogOpen).toBe(true);
    expect(useWorkspaceStore.getState().watermarkDialogTab).toBe('background');
    useWorkspaceStore.getState().closeWatermarkDialog();
    expect(useWorkspaceStore.getState().watermarkDialogOpen).toBe(false);

    useWorkspaceStore.getState().openHyperlinkDialog([72, 650, 240, 690]);
    expect(useWorkspaceStore.getState().hyperlinkDialogOpen).toBe(true);
    expect(useWorkspaceStore.getState().pendingHyperlinkRect).toEqual([72, 650, 240, 690]);
    useWorkspaceStore.getState().closeHyperlinkDialog();
    expect(useWorkspaceStore.getState().hyperlinkDialogOpen).toBe(false);
    expect(useWorkspaceStore.getState().pendingHyperlinkRect).toBeNull();
  });

  it('parses offline OBJ and ASCII/binary STL meshes with valid geometry and normals', () => {
    // 1. OBJ dörtgen yüz (fan üçgenleme ile 2 üçgen = 6 köşe üretmeli)
    const objSrc = `
      # Basit Türkçe Açıklama
      v 0 0 0
      v 1 0 0
      v 1 1 0
      v 0 1 0
      f 1/1/1 2/2/1 3/3/1 4/4/1
    `;
    const objMesh = parseObjMesh(objSrc);
    expect(objMesh.format).toBe('obj');
    expect(objMesh.triangleCount).toBe(2);
    expect(objMesh.vertexCount).toBe(6);
    expect(objMesh.normals[2]).toBeCloseTo(1, 4);

    // 2. ASCII STL
    const stlAscii = `
      solid ornek_ucgen
        facet normal 0 0 1
          outer loop
            vertex 0 0 0
            vertex 2 0 0
            vertex 0 3 0
          endloop
        endfacet
      endsolid ornek_ucgen
    `;
    const stlBytes = new TextEncoder().encode(stlAscii);
    const asciiMesh = parse3DMesh(stlBytes, 'parca.stl');
    expect(asciiMesh.format).toBe('stl');
    expect(asciiMesh.triangleCount).toBe(1);
    expect(asciiMesh.vertexCount).toBe(3);
    expect(asciiMesh.positions[3]).toBeCloseTo(2, 4);
    expect(asciiMesh.normals[2]).toBeCloseTo(1, 4);

    // 3. İkili (Binary) STL
    const binBuf = new Uint8Array(84 + 50);
    const dv = new DataView(binBuf.buffer);
    dv.setUint32(80, 1, true); // 1 üçgen
    dv.setFloat32(84, 0, true);
    dv.setFloat32(88, 1, true);
    dv.setFloat32(92, 0, true);
    // Köşe 1 (0,0,0), Köşe 2 (1,0,0), Köşe 3 (0,0,1)
    dv.setFloat32(108, 1, true);
    dv.setFloat32(128, 1, true);
    const binMesh = parseStlMesh(binBuf);
    expect(binMesh.format).toBe('stl');
    expect(binMesh.triangleCount).toBe(1);
    expect(binMesh.vertexCount).toBe(3);
    expect(binMesh.normals[1]).toBeCloseTo(1, 4);
  });
});
