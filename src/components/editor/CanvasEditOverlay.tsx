import React, { useEffect, useRef, useState } from 'react';
import {
  AlignCenterHorizontal,
  AlignCenterVertical,
  AlignEndHorizontal,
  AlignEndVertical,
  AlignStartHorizontal,
  AlignStartVertical,
  AlignHorizontalSpaceAround,
  AlignVerticalSpaceAround,
  Check,
  Copy,
  Crop,
  ExternalLink,
  Film,
  ImagePlus,
  Link2,
  RotateCcw,
  RotateCw,
  Trash2,
  Unlink,
  Volume2,
  X,
  Box,
} from 'lucide-react';
import { TR } from '../../i18n/tr';
import { pdfRectToViewportRect, viewportNormToPdfRect } from '../../lib/bookmarksTree';
import { useWorkspaceStore } from '../../state/workspaceStore';
import type {
  AlignmentKind,
  EditableImage,
  EditableParagraph,
  EditablePath,
  FlowChain,
  PageGeometry,
  TextStyleSpec,
} from '../../types/pdf';

interface CanvasEditOverlayProps {
  pageNumber: number;
  geom?: PageGeometry;
  isPrimary: boolean;
}

interface DragRectState {
  startX: number;
  startY: number;
  currX: number;
  currY: number;
}

interface NodeDragState {
  nodeId: string;
  kind: 'image' | 'path';
  op: 'move' | 'resize';
  startClientX: number;
  startClientY: number;
  initVx0: number;
  initVy0: number;
  initVx1: number;
  initVy1: number;
  dvx: number;
  dvy: number;
}

function rgbToHex(rgb: [number, number, number]): string {
  const c = (n: number) =>
    Math.max(0, Math.min(255, Math.round(n * 255)))
      .toString(16)
      .padStart(2, '0');
  return `#${c(rgb[0])}${c(rgb[1])}${c(rgb[2])}`;
}

function hexToRgb(hex: string): [number, number, number] {
  const clean = hex.replace('#', '');
  if (clean.length !== 6) return [0.05, 0.07, 0.12];
  return [
    Number.parseInt(clean.slice(0, 2), 16) / 255,
    Number.parseInt(clean.slice(2, 4), 16) / 255,
    Number.parseInt(clean.slice(4, 6), 16) / 255,
  ];
}

export const CanvasEditOverlay: React.FC<CanvasEditOverlayProps> = ({
  pageNumber,
  geom,
  isPrimary,
}) => {
  const {
    editTool,
    annotTool,
    formDesignerMode,
    activeShapeKind,
    editableModel,
    availableFonts,
    selectedNodeIds,
    activeEditParagraphId,
    pendingFlowFrames,
    toggleSelectedNodeId,
    setSelectedNodeIds,
    setActiveEditParagraphId,
    commitParagraphEdit,
    addTextBlock,
    addPendingFlowFrame,
    clearPendingFlowFrames,
    createFlowChain,
    editFlowChain,
    unlinkFlowChain,
    transformImage,
    cropImage,
    replaceImageFromDialog,
    insertVectorShape,
    transformPath,
    deleteSelectedObjects,
    alignSelectedObjects,
    openHyperlinkDialog,
    deleteHyperlink,
    deleteMultimedia,
    setMultimediaViewerTarget,
    setPrimaryPage,
    showToast,
  } = useWorkspaceStore();

  const containerRef = useRef<HTMLDivElement | null>(null);
  const [dragCreate, setDragCreate] = useState<DragRectState | null>(null);
  const [nodeDrag, setNodeDrag] = useState<NodeDragState | null>(null);
  const nodeDragRef = useRef<NodeDragState | null>(null);
  nodeDragRef.current = nodeDrag;

  // Etkin paragraf düzenleyici durumu
  const [draftText, setDraftText] = useState('');
  const [draftStyle, setDraftStyle] = useState<TextStyleSpec>({
    font_family: 'Liberation Sans',
    font_size: 12,
    bold: false,
    italic: false,
    color_rgb: [0.05, 0.07, 0.12],
    line_height: 1.35,
    align: 'Left',
  });

  // Bağlı akış zinciri paneli durumu
  const [selectedChainId, setSelectedChainId] = useState<string | null>(null);
  const [flowText, setFlowText] = useState(
    'Bağlı metin blokları Türkçe karakterleri (ç, ğ, ı, İ, ö, ş, ü) koruyarak sütunlar ve sayfalar arasında otomatik akar.',
  );
  const [flowFont, setFlowFont] = useState('Liberation Sans');
  const [flowFontSize, setFlowFontSize] = useState(11.5);

  // Görsel kırpma kontrol durumu
  const [cropOpen, setCropOpen] = useState(false);
  const [cropUv, setCropUv] = useState<[number, number, number, number]>([
    0.08, 0.08, 0.92, 0.92,
  ]);

  // Çevrimdışı dış URL onay iletişimi
  const [externalUrlPrompt, setExternalUrlPrompt] = useState<string | null>(null);

  const model =
    editableModel && editableModel.page_number === pageNumber ? editableModel : null;

  useEffect(() => {
    if (!model || !activeEditParagraphId) return;
    const found = model.paragraphs.find((p) => p.block_id === activeEditParagraphId);
    if (found) {
      setDraftText(found.text);
      setDraftStyle(found.style);
    }
  }, [activeEditParagraphId, model]);

  useEffect(() => {
    setCropOpen(false);
  }, [selectedNodeIds]);

  const isNodeDragging = Boolean(nodeDrag);
  useEffect(() => {
    if (!isNodeDragging || !geom || !model) return;
    const onMove = (e: PointerEvent) => {
      const cur = nodeDragRef.current;
      const el = containerRef.current;
      if (!cur || !el) return;
      const r = el.getBoundingClientRect();
      const dvx = (e.clientX - cur.startClientX) / Math.max(1, r.width);
      const dvy = (e.clientY - cur.startClientY) / Math.max(1, r.height);
      const updated = { ...cur, dvx, dvy };
      nodeDragRef.current = updated;
      setNodeDrag(updated);
    };
    const onUp = () => {
      const drag = nodeDragRef.current;
      nodeDragRef.current = null;
      setNodeDrag(null);
      if (!drag) return;
      if (Math.abs(drag.dvx) < 0.004 && Math.abs(drag.dvy) < 0.004) return;

      let nx0 = drag.initVx0;
      let ny0 = drag.initVy0;
      let nx1 = drag.initVx1;
      let ny1 = drag.initVy1;

      if (drag.op === 'move') {
        nx0 += drag.dvx;
        ny0 += drag.dvy;
        nx1 += drag.dvx;
        ny1 += drag.dvy;
      } else {
        nx1 = Math.max(nx0 + 0.02, nx1 + drag.dvx);
        ny1 = Math.max(ny0 + 0.02, ny1 + drag.dvy);
      }

      const nextPdf = viewportNormToPdfRect(nx0, ny0, nx1, ny1, geom);
      if (drag.kind === 'image') {
        const img = model.images.find((i) => i.node_id === drag.nodeId);
        if (img) {
          void transformImage(pageNumber, img.node_id, nextPdf, img.rotation_deg);
        }
      } else {
        const p = model.paths.find((item) => item.node_id === drag.nodeId);
        if (p) {
          const oldW = Math.max(1, p.bbox[2] - p.bbox[0]);
          const oldH = Math.max(1, p.bbox[3] - p.bbox[1]);
          const newW = Math.max(4, nextPdf[2] - nextPdf[0]);
          const newH = Math.max(4, nextPdf[3] - nextPdf[1]);
          const oldCx = (p.bbox[0] + p.bbox[2]) * 0.5;
          const oldCy = (p.bbox[1] + p.bbox[3]) * 0.5;
          const newCx = (nextPdf[0] + nextPdf[2]) * 0.5;
          const newCy = (nextPdf[1] + nextPdf[3]) * 0.5;
          void transformPath(
            pageNumber,
            p.node_id,
            newCx - oldCx,
            newCy - oldCy,
            drag.op === 'resize' ? newW / oldW : 1,
            drag.op === 'resize' ? newH / oldH : 1,
            0,
          );
        }
      }
    };
    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
    return () => {
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
    };
  }, [isNodeDragging, geom, model, pageNumber, transformImage, transformPath]);

  if (!geom || !isPrimary || annotTool !== 'none' || formDesignerMode) return null;

  const toNormPoint = (clientX: number, clientY: number): [number, number] => {
    const el = containerRef.current;
    if (!el) return [0, 0];
    const r = el.getBoundingClientRect();
    const x = Math.max(0, Math.min(1, (clientX - r.left) / Math.max(1, r.width)));
    const y = Math.max(0, Math.min(1, (clientY - r.top) / Math.max(1, r.height)));
    return [x, y];
  };

  const isDragCreateTool =
    editTool === 'addText' ||
    editTool === 'linkBlocks' ||
    editTool === 'addShape' ||
    editTool === 'hyperlink';

  const handleContainerPointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0 || !isDragCreateTool) return;
    if (e.target !== containerRef.current) return;
    const [x, y] = toNormPoint(e.clientX, e.clientY);
    setDragCreate({ startX: x, startY: y, currX: x, currY: y });
  };

  const handleContainerPointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (dragCreate) {
      const [x, y] = toNormPoint(e.clientX, e.clientY);
      setDragCreate((prev) => (prev ? { ...prev, currX: x, currY: y } : null));
    }
  };

  const handleContainerPointerUp = () => {
    if (dragCreate) {
      const dx = Math.abs(dragCreate.currX - dragCreate.startX);
      const dy = Math.abs(dragCreate.currY - dragCreate.startY);
      const vx0 = dragCreate.startX;
      const vy0 = dragCreate.startY;
      const vx1 = dx < 0.02 ? Math.min(1, vx0 + 0.28) : dragCreate.currX;
      const vy1 = dy < 0.02 ? Math.min(1, vy0 + 0.08) : dragCreate.currY;
      const pdfRect = viewportNormToPdfRect(vx0, vy0, vx1, vy1, geom);
      setDragCreate(null);

      if (editTool === 'addText') {
        void addTextBlock(pageNumber, pdfRect, 'Yeni Türkçe metin bloğu', draftStyle);
      } else if (editTool === 'linkBlocks') {
        addPendingFlowFrame({
          page_number: pageNumber,
          rect: pdfRect,
          frame_tag: `Ç${pendingFlowFrames.length + 1}`,
        });
      } else if (editTool === 'addShape') {
        const isLine = activeShapeKind === 'Line' || activeShapeKind === 'Arrow';
        void insertVectorShape(pageNumber, {
          kind: activeShapeKind,
          rect: pdfRect,
          fill_rgb: isLine ? null : [0.92, 0.96, 1.0],
          stroke_rgb: [0.12, 0.34, 0.78],
          line_width: 2.0,
          opacity: 1.0,
        });
      } else if (editTool === 'hyperlink') {
        openHyperlinkDialog(pdfRect);
      }
    }
  };

  const selectedImages: EditableImage[] = (model?.images ?? []).filter((i) =>
    selectedNodeIds.includes(i.node_id),
  );
  const selectedPaths: EditablePath[] = (model?.paths ?? []).filter((p) =>
    selectedNodeIds.includes(p.node_id),
  );
  const selectedSingleImage =
    selectedNodeIds.length === 1 && selectedImages.length === 1 ? selectedImages[0] : null;
  const selectedSinglePath =
    selectedNodeIds.length === 1 && selectedPaths.length === 1 ? selectedPaths[0] : null;

  const activePara: EditableParagraph | null =
    editTool === 'editText' && model && activeEditParagraphId
      ? (model.paragraphs.find((p) => p.block_id === activeEditParagraphId) ?? null)
      : null;

  const activeFlowChain: FlowChain | null =
    selectedChainId && model
      ? (model.flow_chains.find((c) => c.id === selectedChainId) ?? null)
      : null;

  const alignButtons: { kind: AlignmentKind; label: string; icon: React.ReactNode }[] = [
    { kind: 'Left', label: TR.editor.alignLeft, icon: <AlignStartVertical className="w-3.5 h-3.5" /> },
    { kind: 'CenterH', label: TR.editor.alignCenterH, icon: <AlignCenterVertical className="w-3.5 h-3.5" /> },
    { kind: 'Right', label: TR.editor.alignRight, icon: <AlignEndVertical className="w-3.5 h-3.5" /> },
    { kind: 'Top', label: TR.editor.alignTop, icon: <AlignStartHorizontal className="w-3.5 h-3.5" /> },
    { kind: 'CenterV', label: TR.editor.alignCenterV, icon: <AlignCenterHorizontal className="w-3.5 h-3.5" /> },
    { kind: 'Bottom', label: TR.editor.alignBottom, icon: <AlignEndHorizontal className="w-3.5 h-3.5" /> },
    { kind: 'DistributeH', label: TR.editor.distributeH, icon: <AlignHorizontalSpaceAround className="w-3.5 h-3.5" /> },
    { kind: 'DistributeV', label: TR.editor.distributeV, icon: <AlignVerticalSpaceAround className="w-3.5 h-3.5" /> },
  ];

  return (
    <div
      ref={containerRef}
      onPointerDown={handleContainerPointerDown}
      onPointerMove={handleContainerPointerMove}
      onPointerUp={handleContainerPointerUp}
      className={`absolute inset-0 z-10 ${
        isDragCreateTool ? 'cursor-crosshair' : 'pointer-events-none'
      }`}
    >
      {/* Bağlı Akış Zinciri SVG Ok Katmanı */}
      {editTool === 'linkBlocks' && (
        <svg
          viewBox="0 0 100 100"
          preserveAspectRatio="none"
          className="absolute inset-0 w-full h-full pointer-events-none"
        >
          <defs>
            <marker
              id="flow-arrow"
              markerWidth="6"
              markerHeight="6"
              refX="5"
              refY="3"
              orient="auto"
            >
              <path d="M0,0 L6,3 L0,6 Z" fill="#4f46e5" />
            </marker>
          </defs>

          {(model?.flow_chains ?? []).map((chain) => {
            const onPage = chain.frames.filter((f) => f.page_number === pageNumber);
            return onPage.slice(0, -1).map((f, idx) => {
              const a = pdfRectToViewportRect(f.rect, geom);
              const b = pdfRectToViewportRect(onPage[idx + 1].rect, geom);
              return (
                <line
                  key={`${chain.id}-${idx}`}
                  x1={a.leftPct + a.widthPct * 0.5}
                  y1={a.topPct + a.heightPct * 0.5}
                  x2={b.leftPct + b.widthPct * 0.5}
                  y2={b.topPct + b.heightPct * 0.5}
                  stroke="#4f46e5"
                  strokeWidth="0.4"
                  strokeDasharray="1.2 0.8"
                  markerEnd="url(#flow-arrow)"
                />
              );
            });
          })}

          {pendingFlowFrames
            .filter((f) => f.page_number === pageNumber)
            .slice(0, -1)
            .map((f, idx) => {
              const pageFrames = pendingFlowFrames.filter(
                (item) => item.page_number === pageNumber,
              );
              const a = pdfRectToViewportRect(f.rect, geom);
              const b = pdfRectToViewportRect(pageFrames[idx + 1].rect, geom);
              return (
                <line
                  key={`pending-${idx}`}
                  x1={a.leftPct + a.widthPct * 0.5}
                  y1={a.topPct + a.heightPct * 0.5}
                  x2={b.leftPct + b.widthPct * 0.5}
                  y2={b.topPct + b.heightPct * 0.5}
                  stroke="#059669"
                  strokeWidth="0.45"
                  markerEnd="url(#flow-arrow)"
                />
              );
            })}
        </svg>
      )}

      {/* Tıklanabilir Köprü Hotspot'ları */}
      {model?.hyperlinks.map((link) => {
        const box = pdfRectToViewportRect(link.rect, geom);
        return (
          <div
            key={`link-${link.annot_id[0]}-${link.annot_id[1]}`}
            style={{
              left: `${box.leftPct}%`,
              top: `${box.topPct}%`,
              width: `${box.widthPct}%`,
              height: `${box.heightPct}%`,
            }}
            className={`absolute pointer-events-auto group ${
              editTool === 'hyperlink'
                ? 'border-2 border-blue-600 bg-blue-400/15'
                : 'hover:bg-blue-400/15 hover:outline hover:outline-1 hover:outline-blue-600/60'
            }`}
          >
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                if ('InternalPage' in link.target) {
                  setPrimaryPage(link.target.InternalPage.page_number);
                } else if ('ExternalUrl' in link.target) {
                  setExternalUrlPrompt(link.target.ExternalUrl.url);
                } else if ('LocalFile' in link.target) {
                  showToast(
                    'info',
                    `${TR.editor.localFileNoticePrefix} ${link.target.LocalFile.path}`,
                  );
                }
              }}
              title={
                'InternalPage' in link.target
                  ? `Sayfa ${link.target.InternalPage.page_number}`
                  : 'ExternalUrl' in link.target
                    ? link.target.ExternalUrl.url
                    : link.target.LocalFile.path
              }
              className="w-full h-full cursor-pointer block"
            />
            {(editTool === 'hyperlink' || editTool === 'editObjects') && (
              <button
                type="button"
                title={TR.editor.deleteHotspotTip}
                onClick={(e) => {
                  e.stopPropagation();
                  void deleteHyperlink(pageNumber, link.annot_id);
                }}
                className="absolute -top-2 -right-2 w-4 h-4 rounded-full bg-red-600 text-white flex items-center justify-center shadow hover:bg-red-700"
              >
                <X className="w-2.5 h-2.5" />
              </button>
            )}
          </div>
        );
      })}

      {/* Gömülü Ses / Video / 3B Nesne Hotspot'ları */}
      {model?.multimedia.map((media) => {
        const box = pdfRectToViewportRect(media.rect, geom);
        return (
          <div
            key={`media-${media.annot_id[0]}-${media.annot_id[1]}`}
            style={{
              left: `${box.leftPct}%`,
              top: `${box.topPct}%`,
              width: `${box.widthPct}%`,
              height: `${box.heightPct}%`,
            }}
            className="absolute pointer-events-auto border border-indigo-500/70 bg-indigo-500/10 hover:bg-indigo-500/20 rounded-xs flex items-center justify-center"
          >
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                setMultimediaViewerTarget(media);
              }}
              className="inline-flex items-center gap-1 px-2 py-0.5 rounded bg-indigo-700/90 text-white text-[10px] font-semibold shadow hover:bg-indigo-800 max-w-full truncate"
            >
              {media.kind === 'Audio' && <Volume2 className="w-3 h-3 shrink-0" />}
              {media.kind === 'Video' && <Film className="w-3 h-3 shrink-0" />}
              {media.kind === 'Model3D' && <Box className="w-3 h-3 shrink-0" />}
              <span className="truncate">{media.filename}</span>
            </button>
            {editTool === 'editObjects' && (
              <button
                type="button"
                title={TR.editor.deleteHotspotTip}
                onClick={(e) => {
                  e.stopPropagation();
                  void deleteMultimedia(pageNumber, media.annot_id);
                }}
                className="absolute -top-2 -right-2 w-4 h-4 rounded-full bg-red-600 text-white flex items-center justify-center shadow hover:bg-red-700"
              >
                <X className="w-2.5 h-2.5" />
              </button>
            )}
          </div>
        );
      })}

      {/* Metin Düzenleme Katmanı (`editText`) */}
      {editTool === 'editText' &&
        model?.paragraphs.map((para) => {
          const box = pdfRectToViewportRect(para.bbox, geom);
          const isSelected = selectedNodeIds.includes(para.block_id);
          const isEditing = activeEditParagraphId === para.block_id;
          return (
            <div
              key={para.block_id}
              style={{
                left: `${box.leftPct}%`,
                top: `${box.topPct}%`,
                width: `${box.widthPct}%`,
                height: `${box.heightPct}%`,
              }}
              onClick={(e) => {
                e.stopPropagation();
                if (e.shiftKey) {
                  setActiveEditParagraphId(null);
                  toggleSelectedNodeId(para.block_id, true);
                } else {
                  setSelectedNodeIds([para.block_id]);
                  setActiveEditParagraphId(para.block_id);
                }
              }}
              className={`absolute pointer-events-auto cursor-text rounded-[2px] transition-colors ${
                isEditing
                  ? 'border-2 border-blue-700 bg-blue-500/15'
                  : isSelected
                    ? 'border-2 border-indigo-600 bg-indigo-500/15'
                    : 'border border-dashed border-blue-500/60 hover:bg-blue-500/10'
              }`}
            >
              {para.flow_chain_id && (
                <span className="absolute -top-3.5 left-0 px-1 rounded bg-indigo-700 text-white text-[9px] font-semibold">
                  <Link2 className="w-2.5 h-2.5 inline mr-0.5" />
                  Zincir
                </span>
              )}
            </div>
          );
        })}

      {/* Nesne ve Görsel Düzenleme Katmanı (`editObjects`) */}
      {editTool === 'editObjects' && (
        <>
          {model?.images.map((img) => {
            const box = pdfRectToViewportRect(img.bbox, geom);
            const draggingThis = nodeDrag?.nodeId === img.node_id ? nodeDrag : null;
            const leftPct = draggingThis
              ? (draggingThis.op === 'move' ? draggingThis.initVx0 + draggingThis.dvx : draggingThis.initVx0) * 100
              : box.leftPct;
            const topPct = draggingThis
              ? (draggingThis.op === 'move' ? draggingThis.initVy0 + draggingThis.dvy : draggingThis.initVy0) * 100
              : box.topPct;
            const widthPct = draggingThis
              ? Math.max(2, (draggingThis.op === 'resize'
                  ? draggingThis.initVx1 - draggingThis.initVx0 + draggingThis.dvx
                  : draggingThis.initVx1 - draggingThis.initVx0) * 100)
              : box.widthPct;
            const heightPct = draggingThis
              ? Math.max(2, (draggingThis.op === 'resize'
                  ? draggingThis.initVy1 - draggingThis.initVy0 + draggingThis.dvy
                  : draggingThis.initVy1 - draggingThis.initVy0) * 100)
              : box.heightPct;
            const isSelected = selectedNodeIds.includes(img.node_id);

            return (
              <div
                key={img.node_id}
                style={{
                  left: `${leftPct}%`,
                  top: `${topPct}%`,
                  width: `${widthPct}%`,
                  height: `${heightPct}%`,
                }}
                onPointerDown={(e) => {
                  if (e.button !== 0) return;
                  e.stopPropagation();
                  if (!e.shiftKey) {
                    setSelectedNodeIds([img.node_id]);
                  } else {
                    toggleSelectedNodeId(img.node_id, true);
                    return;
                  }
                  setNodeDrag({
                    nodeId: img.node_id,
                    kind: 'image',
                    op: 'move',
                    startClientX: e.clientX,
                    startClientY: e.clientY,
                    initVx0: box.leftPct / 100,
                    initVy0: box.topPct / 100,
                    initVx1: (box.leftPct + box.widthPct) / 100,
                    initVy1: (box.topPct + box.heightPct) / 100,
                    dvx: 0,
                    dvy: 0,
                  });
                }}
                className={`absolute pointer-events-auto cursor-move ${
                  isSelected
                    ? 'border-2 border-emerald-600 bg-emerald-500/10'
                    : 'border border-dashed border-emerald-500/60 hover:bg-emerald-500/10'
                }`}
              >
                {isSelected && (
                  <div
                    onPointerDown={(e) => {
                      e.stopPropagation();
                      setNodeDrag({
                        nodeId: img.node_id,
                        kind: 'image',
                        op: 'resize',
                        startClientX: e.clientX,
                        startClientY: e.clientY,
                        initVx0: box.leftPct / 100,
                        initVy0: box.topPct / 100,
                        initVx1: (box.leftPct + box.widthPct) / 100,
                        initVy1: (box.topPct + box.heightPct) / 100,
                        dvx: 0,
                        dvy: 0,
                      });
                    }}
                    className="absolute -bottom-1.5 -right-1.5 w-3.5 h-3.5 bg-white border-2 border-emerald-700 rounded-xs cursor-nwse-resize"
                  />
                )}
              </div>
            );
          })}

          {model?.paths.map((p) => {
            const box = pdfRectToViewportRect(p.bbox, geom);
            const draggingThis = nodeDrag?.nodeId === p.node_id ? nodeDrag : null;
            const leftPct = draggingThis
              ? (draggingThis.op === 'move' ? draggingThis.initVx0 + draggingThis.dvx : draggingThis.initVx0) * 100
              : box.leftPct;
            const topPct = draggingThis
              ? (draggingThis.op === 'move' ? draggingThis.initVy0 + draggingThis.dvy : draggingThis.initVy0) * 100
              : box.topPct;
            const widthPct = draggingThis
              ? Math.max(2, (draggingThis.op === 'resize'
                  ? draggingThis.initVx1 - draggingThis.initVx0 + draggingThis.dvx
                  : draggingThis.initVx1 - draggingThis.initVx0) * 100)
              : box.widthPct;
            const heightPct = draggingThis
              ? Math.max(2, (draggingThis.op === 'resize'
                  ? draggingThis.initVy1 - draggingThis.initVy0 + draggingThis.dvy
                  : draggingThis.initVy1 - draggingThis.initVy0) * 100)
              : box.heightPct;
            const isSelected = selectedNodeIds.includes(p.node_id);

            return (
              <div
                key={p.node_id}
                style={{
                  left: `${leftPct}%`,
                  top: `${topPct}%`,
                  width: `${widthPct}%`,
                  height: `${heightPct}%`,
                }}
                onPointerDown={(e) => {
                  if (e.button !== 0) return;
                  e.stopPropagation();
                  if (!e.shiftKey) {
                    setSelectedNodeIds([p.node_id]);
                  } else {
                    toggleSelectedNodeId(p.node_id, true);
                    return;
                  }
                  setNodeDrag({
                    nodeId: p.node_id,
                    kind: 'path',
                    op: 'move',
                    startClientX: e.clientX,
                    startClientY: e.clientY,
                    initVx0: box.leftPct / 100,
                    initVy0: box.topPct / 100,
                    initVx1: (box.leftPct + box.widthPct) / 100,
                    initVy1: (box.topPct + box.heightPct) / 100,
                    dvx: 0,
                    dvy: 0,
                  });
                }}
                className={`absolute pointer-events-auto cursor-move ${
                  isSelected
                    ? 'border-2 border-purple-600 bg-purple-500/10'
                    : 'border border-dashed border-purple-400/60 hover:bg-purple-500/10'
                }`}
              >
                {isSelected && (
                  <div
                    onPointerDown={(e) => {
                      e.stopPropagation();
                      setNodeDrag({
                        nodeId: p.node_id,
                        kind: 'path',
                        op: 'resize',
                        startClientX: e.clientX,
                        startClientY: e.clientY,
                        initVx0: box.leftPct / 100,
                        initVy0: box.topPct / 100,
                        initVx1: (box.leftPct + box.widthPct) / 100,
                        initVy1: (box.topPct + box.heightPct) / 100,
                        dvx: 0,
                        dvy: 0,
                      });
                    }}
                    className="absolute -bottom-1.5 -right-1.5 w-3.5 h-3.5 bg-white border-2 border-purple-700 rounded-xs cursor-nwse-resize"
                  />
                )}
              </div>
            );
          })}
        </>
      )}

      {/* Bekleyen ve Mevcut FlowChain Çerçeveleri (`linkBlocks`) */}
      {editTool === 'linkBlocks' && (
        <>
          {pendingFlowFrames
            .filter((f) => f.page_number === pageNumber)
            .map((f, idx) => {
              const box = pdfRectToViewportRect(f.rect, geom);
              return (
                <div
                  key={`pending-frame-${idx}`}
                  style={{
                    left: `${box.leftPct}%`,
                    top: `${box.topPct}%`,
                    width: `${box.widthPct}%`,
                    height: `${box.heightPct}%`,
                  }}
                  className="absolute border-2 border-emerald-600 bg-emerald-400/15 pointer-events-none"
                >
                  <span className="px-1 bg-emerald-700 text-white text-[10px] font-bold">
                    {f.frame_tag}
                  </span>
                </div>
              );
            })}
          {(model?.flow_chains ?? []).flatMap((chain) =>
            chain.frames
              .filter((f) => f.page_number === pageNumber)
              .map((f, idx) => {
                const box = pdfRectToViewportRect(f.rect, geom);
                return (
                  <button
                    key={`${chain.id}-frame-${idx}`}
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation();
                      setSelectedChainId(chain.id);
                      setFlowText(chain.text);
                      setFlowFont(chain.style.font_family);
                      setFlowFontSize(chain.style.font_size);
                    }}
                    style={{
                      left: `${box.leftPct}%`,
                      top: `${box.topPct}%`,
                      width: `${box.widthPct}%`,
                      height: `${box.heightPct}%`,
                    }}
                    className={`absolute pointer-events-auto border-2 text-left ${
                      selectedChainId === chain.id
                        ? 'border-indigo-700 bg-indigo-500/15'
                        : 'border-indigo-400/70 bg-indigo-400/10'
                    }`}
                  >
                    <span className="px-1 bg-indigo-700 text-white text-[10px] font-bold">
                      {f.frame_tag}
                    </span>
                  </button>
                );
              }),
          )}
        </>
      )}

      {/* Sürükleyerek Oluşturma Ön İzleme Kutusu */}
      {dragCreate && (
        <div
          style={{
            left: `${Math.min(dragCreate.startX, dragCreate.currX) * 100}%`,
            top: `${Math.min(dragCreate.startY, dragCreate.currY) * 100}%`,
            width: `${Math.abs(dragCreate.currX - dragCreate.startX) * 100}%`,
            height: `${Math.abs(dragCreate.currY - dragCreate.startY) * 100}%`,
          }}
          className="absolute border-2 border-dashed border-blue-700 bg-blue-500/15 pointer-events-none"
        />
      )}

      {/* Üst Kısa İpucu Şeridi */}
      {editTool !== 'none' && (
        <div className="absolute top-2 left-2 right-2 pointer-events-none flex justify-center">
          <div className="px-3 py-1 rounded-full bg-slate-900/80 text-white text-[11px] shadow">
            {editTool === 'editText' && TR.editor.joinSelectedHint}
            {editTool === 'addText' && TR.editor.addTextHint}
            {editTool === 'addShape' && TR.editor.shapeDragHint}
            {editTool === 'hyperlink' && TR.editor.hyperlinkDragHint}
            {editTool === 'linkBlocks' && TR.editor.linkDragHint}
            {editTool === 'editObjects' && TR.editor.objectEditHint}
          </div>
        </div>
      )}

      {/* YÜZER METİN PARAGRAF DÜZENLEYİCİSİ */}
      {activePara && (
        <div
          onPointerDown={(e) => e.stopPropagation()}
          onClick={(e) => e.stopPropagation()}
          className="absolute bottom-2 left-2 right-2 z-20 pointer-events-auto bg-white border border-blue-400 rounded-lg shadow-xl p-3 space-y-2 text-xs"
        >
          <div className="flex flex-wrap items-center gap-2 border-b border-slate-200 pb-2">
            <select
              value={draftStyle.font_family}
              onChange={(e) =>
                setDraftStyle((s) => ({ ...s, font_family: e.target.value }))
              }
              className="px-2 py-1 border border-slate-300 rounded bg-white text-[11px]"
            >
              {availableFonts.map((f) => (
                <option key={f} value={f}>
                  {f}
                </option>
              ))}
            </select>
            <input
              type="number"
              min={6}
              max={96}
              step={0.5}
              value={draftStyle.font_size}
              onChange={(e) =>
                setDraftStyle((s) => ({ ...s, font_size: Number(e.target.value) }))
              }
              className="w-16 px-2 py-1 border border-slate-300 rounded text-[11px]"
            />
            <button
              type="button"
              onClick={() => setDraftStyle((s) => ({ ...s, bold: !s.bold }))}
              className={`px-2 py-1 rounded border font-bold ${
                draftStyle.bold
                  ? 'bg-blue-700 text-white border-blue-700'
                  : 'border-slate-300 text-slate-700'
              }`}
              title={TR.editor.bold}
            >
              K
            </button>
            <button
              type="button"
              onClick={() => setDraftStyle((s) => ({ ...s, italic: !s.italic }))}
              className={`px-2 py-1 rounded border italic ${
                draftStyle.italic
                  ? 'bg-blue-700 text-white border-blue-700'
                  : 'border-slate-300 text-slate-700'
              }`}
              title={TR.editor.italic}
            >
              İ
            </button>
            <input
              type="color"
              value={rgbToHex(draftStyle.color_rgb)}
              onChange={(e) =>
                setDraftStyle((s) => ({ ...s, color_rgb: hexToRgb(e.target.value) }))
              }
              className="w-8 h-7 p-0.5 border border-slate-300 rounded"
              title={TR.editor.color}
            />
            {(['Left', 'Center', 'Right'] as const).map((al) => (
              <button
                key={al}
                type="button"
                onClick={() => setDraftStyle((s) => ({ ...s, align: al }))}
                className={`px-2 py-1 rounded border text-[11px] ${
                  draftStyle.align === al
                    ? 'bg-blue-50 text-blue-800 border-blue-400 font-semibold'
                    : 'border-slate-300 text-slate-600'
                }`}
              >
                {al === 'Left'
                  ? 'Sol'
                  : al === 'Center'
                    ? 'Orta'
                    : 'Sağ'}
              </button>
            ))}
          </div>

          <textarea
            rows={4}
            autoFocus
            value={draftText}
            onChange={(e) => setDraftText(e.target.value)}
            className="w-full px-2.5 py-1.5 border border-slate-300 rounded text-xs font-sans focus:outline-none focus:border-blue-600"
          />

          <div className="flex items-center justify-between">
            <button
              type="button"
              onClick={() => {
                setSelectedNodeIds([activePara.block_id]);
                void deleteSelectedObjects();
              }}
              className="inline-flex items-center gap-1 px-2.5 py-1 rounded border border-red-200 text-red-700 hover:bg-red-50"
            >
              <Trash2 className="w-3.5 h-3.5" />
              {TR.editor.deleteObject}
            </button>
            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={() => setActiveEditParagraphId(null)}
                className="px-2.5 py-1 rounded border border-slate-300 text-slate-700 hover:bg-slate-100"
              >
                {TR.editor.cancelEdit}
              </button>
              <button
                type="button"
                onClick={() =>
                  void commitParagraphEdit(
                    pageNumber,
                    activePara.block_id,
                    draftText,
                    draftStyle,
                  )
                }
                className="inline-flex items-center gap-1 px-3 py-1 rounded bg-blue-700 text-white font-semibold hover:bg-blue-800"
              >
                <Check className="w-3.5 h-3.5" />
                {TR.editor.applyEdit}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* BAĞLI METİN AKIŞ ZİNCİRİ PANELİ */}
      {editTool === 'linkBlocks' && (
        <div
          onPointerDown={(e) => e.stopPropagation()}
          onClick={(e) => e.stopPropagation()}
          className="absolute bottom-2 right-2 z-20 w-80 pointer-events-auto bg-white border border-indigo-300 rounded-lg shadow-xl p-3 space-y-2 text-xs"
        >
          <div className="flex items-center justify-between font-bold text-indigo-900">
            <span>{TR.editor.flowChainPanelTitle}</span>
            {activeFlowChain && (
              <button
                type="button"
                onClick={() => {
                  void unlinkFlowChain(activeFlowChain.id);
                  setSelectedChainId(null);
                }}
                className="inline-flex items-center gap-1 text-[11px] text-red-700 hover:underline"
              >
                <Unlink className="w-3 h-3" />
                {TR.editor.unlinkFlowBtn}
              </button>
            )}
          </div>

          <div className="flex items-center justify-between text-[11px] text-slate-600">
            <span>
              {activeFlowChain
                ? `${activeFlowChain.frames.length} çerçeve (Seçili Zincir)`
                : `${pendingFlowFrames.length} ${TR.editor.flowFramesCount}`}
            </span>
            {pendingFlowFrames.length > 0 && (
              <button
                type="button"
                onClick={clearPendingFlowFrames}
                className="text-slate-600 hover:text-red-700"
              >
                {TR.editor.clearFramesBtn}
              </button>
            )}
          </div>

          <div className="grid grid-cols-3 gap-1.5">
            <select
              value={flowFont}
              onChange={(e) => setFlowFont(e.target.value)}
              className="col-span-2 px-1.5 py-1 border border-slate-300 rounded bg-white text-[11px]"
            >
              {availableFonts.map((f) => (
                <option key={f} value={f}>
                  {f}
                </option>
              ))}
            </select>
            <input
              type="number"
              min={7}
              max={48}
              step={0.5}
              value={flowFontSize}
              onChange={(e) => setFlowFontSize(Number(e.target.value))}
              className="px-1.5 py-1 border border-slate-300 rounded text-[11px]"
            />
          </div>

          <textarea
            rows={4}
            value={flowText}
            onChange={(e) => setFlowText(e.target.value)}
            placeholder={TR.editor.flowTextPlaceholder}
            className="w-full px-2 py-1.5 border border-slate-300 rounded text-[11px]"
          />

          <div className="flex justify-end gap-2">
            {activeFlowChain ? (
              <button
                type="button"
                onClick={() =>
                  void editFlowChain(activeFlowChain.id, flowText, {
                    ...draftStyle,
                    font_family: flowFont,
                    font_size: flowFontSize,
                  })
                }
                className="px-3 py-1 rounded bg-indigo-700 text-white font-semibold hover:bg-indigo-800"
              >
                {TR.editor.updateFlowBtn}
              </button>
            ) : (
              <button
                type="button"
                disabled={pendingFlowFrames.length < 2 || !flowText.trim()}
                onClick={() =>
                  void createFlowChain(pendingFlowFrames, flowText, {
                    ...draftStyle,
                    font_family: flowFont,
                    font_size: flowFontSize,
                  })
                }
                className="px-3 py-1 rounded bg-emerald-700 text-white font-semibold hover:bg-emerald-800 disabled:opacity-45"
              >
                {TR.editor.createFlowBtn}
              </button>
            )}
          </div>
        </div>
      )}

      {/* TEK GÖRSEL / VEKTÖR / ÇOKLU NESNE DÜZENLEME ARAÇ ÇUBUĞU */}
      {editTool === 'editObjects' &&
        (selectedSingleImage || selectedSinglePath || selectedNodeIds.length >= 2) && (
          <div
            onPointerDown={(e) => e.stopPropagation()}
            onClick={(e) => e.stopPropagation()}
            className="absolute bottom-2 left-2 z-20 pointer-events-auto bg-white border border-slate-300 rounded-lg shadow-xl px-3 py-2 flex flex-wrap items-center gap-2 text-xs"
          >
            {selectedSingleImage && (
              <>
                <button
                  type="button"
                  onClick={() =>
                    void transformImage(
                      pageNumber,
                      selectedSingleImage.node_id,
                      selectedSingleImage.bbox,
                      selectedSingleImage.rotation_deg - 90,
                    )
                  }
                  className="inline-flex items-center gap-1 px-2 py-1 rounded border border-slate-300 hover:bg-slate-100"
                >
                  <RotateCcw className="w-3.5 h-3.5" />
                  {TR.editor.rotateLeft90}
                </button>
                <button
                  type="button"
                  onClick={() =>
                    void transformImage(
                      pageNumber,
                      selectedSingleImage.node_id,
                      selectedSingleImage.bbox,
                      selectedSingleImage.rotation_deg + 90,
                    )
                  }
                  className="inline-flex items-center gap-1 px-2 py-1 rounded border border-slate-300 hover:bg-slate-100"
                >
                  <RotateCw className="w-3.5 h-3.5" />
                  {TR.editor.rotateRight90}
                </button>
                <button
                  type="button"
                  onClick={() => setCropOpen((v) => !v)}
                  className={`inline-flex items-center gap-1 px-2 py-1 rounded border ${
                    cropOpen
                      ? 'bg-blue-50 border-blue-400 text-blue-800'
                      : 'border-slate-300 hover:bg-slate-100'
                  }`}
                >
                  <Crop className="w-3.5 h-3.5" />
                  {TR.editor.cropPreset}
                </button>
                <button
                  type="button"
                  onClick={() =>
                    void replaceImageFromDialog(pageNumber, selectedSingleImage.node_id)
                  }
                  className="inline-flex items-center gap-1 px-2 py-1 rounded border border-slate-300 hover:bg-slate-100"
                >
                  <ImagePlus className="w-3.5 h-3.5" />
                  {TR.editor.replaceImage}
                </button>
              </>
            )}

            {selectedSinglePath && (
              <>
                <button
                  type="button"
                  onClick={() =>
                    void transformPath(
                      pageNumber,
                      selectedSinglePath.node_id,
                      0,
                      0,
                      1,
                      1,
                      -45,
                    )
                  }
                  className="inline-flex items-center gap-1 px-2 py-1 rounded border border-slate-300 hover:bg-slate-100"
                >
                  <RotateCcw className="w-3.5 h-3.5" />
                  -45°
                </button>
                <button
                  type="button"
                  onClick={() =>
                    void transformPath(
                      pageNumber,
                      selectedSinglePath.node_id,
                      0,
                      0,
                      1,
                      1,
                      45,
                    )
                  }
                  className="inline-flex items-center gap-1 px-2 py-1 rounded border border-slate-300 hover:bg-slate-100"
                >
                  <RotateCw className="w-3.5 h-3.5" />
                  +45°
                </button>
              </>
            )}

            {selectedNodeIds.length >= 2 && (
              <div className="flex items-center gap-1 border-r border-slate-200 pr-2">
                <span className="text-[11px] font-medium text-slate-600 mr-1">
                  {TR.editor.alignGroup}
                </span>
                {alignButtons.map((ab) => (
                  <button
                    key={ab.kind}
                    type="button"
                    title={ab.label}
                    onClick={() => void alignSelectedObjects(ab.kind)}
                    className="p-1 rounded border border-slate-300 hover:bg-slate-100 text-slate-700"
                  >
                    {ab.icon}
                  </button>
                ))}
              </div>
            )}

            <button
              type="button"
              onClick={() => void deleteSelectedObjects()}
              className="inline-flex items-center gap-1 px-2 py-1 rounded border border-red-200 text-red-700 hover:bg-red-50"
            >
              <Trash2 className="w-3.5 h-3.5" />
              {TR.editor.deleteObject}
            </button>

            {cropOpen && selectedSingleImage && (
              <div className="w-full pt-2 border-t border-slate-200 flex flex-wrap items-center gap-2 text-[11px]">
                {(
                  [
                    [0, TR.editor.cropLeft],
                    [1, TR.editor.cropTop],
                    [2, TR.editor.cropRight],
                    [3, TR.editor.cropBottom],
                  ] as const
                ).map(([idx, lbl]) => (
                  <label key={idx} className="inline-flex items-center gap-1">
                    <span>{lbl}:</span>
                    <input
                      type="number"
                      min={0}
                      max={1}
                      step={0.05}
                      value={cropUv[idx]}
                      onChange={(e) => {
                        const val = Number(e.target.value);
                        setCropUv((prev) => {
                          const next = [...prev] as [number, number, number, number];
                          next[idx] = val;
                          return next;
                        });
                      }}
                      className="w-14 px-1 py-0.5 border border-slate-300 rounded"
                    />
                  </label>
                ))}
                <button
                  type="button"
                  onClick={() =>
                    void cropImage(pageNumber, selectedSingleImage.node_id, cropUv)
                  }
                  className="px-2.5 py-1 rounded bg-emerald-700 text-white font-semibold hover:bg-emerald-800"
                >
                  {TR.editor.applyCrop}
                </button>
              </div>
            )}
          </div>
        )}

      {/* ÇEVRİMDIŞI DIŞ URL ONAY İLETİŞİMİ */}
      {externalUrlPrompt && (
        <div
          onPointerDown={(e) => e.stopPropagation()}
          onClick={(e) => e.stopPropagation()}
          className="fixed inset-0 z-50 bg-slate-900/45 flex items-center justify-center p-4 pointer-events-auto"
        >
          <div className="w-full max-w-md bg-white rounded-lg border border-slate-300 shadow-xl p-4 space-y-3 text-xs">
            <div className="flex items-center gap-2 font-bold text-slate-900 text-sm">
              <ExternalLink className="w-4 h-4 text-blue-700" />
              <span>{TR.editor.externalUrlNoticeTitle}</span>
            </div>
            <p className="text-slate-600 leading-relaxed">
              {TR.editor.externalUrlNoticeBody}
            </p>
            <div className="p-2 rounded bg-slate-100 border border-slate-200 font-mono text-[11px] break-all text-slate-800">
              {externalUrlPrompt}
            </div>
            <div className="flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setExternalUrlPrompt(null)}
                className="px-3 py-1.5 rounded border border-slate-300 text-slate-700 hover:bg-slate-100"
              >
                {TR.multimediaViewer.close}
              </button>
              <button
                type="button"
                onClick={() => {
                  void navigator.clipboard?.writeText(externalUrlPrompt);
                  showToast('info', TR.editor.urlCopiedToast);
                  setExternalUrlPrompt(null);
                }}
                className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded bg-blue-700 text-white font-semibold hover:bg-blue-800"
              >
                <Copy className="w-3.5 h-3.5" />
                {TR.editor.copyUrlBtn}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
};
