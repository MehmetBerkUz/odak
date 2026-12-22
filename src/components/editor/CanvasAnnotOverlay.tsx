import React, { useEffect, useMemo, useRef, useState } from 'react';
import {
  Check,
  Download,
  MessageSquare,
  Paperclip,
  Send,
  Trash2,
  X,
} from 'lucide-react';
import { TR } from '../../i18n/tr';
import {
  computePolygonAreaPt2,
  computePolylineLengthPt,
  formatMeasureValueTr,
  viewportNormPointToPdf,
} from '../../lib/annotHelpers';
import { pdfRectToViewportRect, viewportNormToPdfRect } from '../../lib/bookmarksTree';
import { useWorkspaceStore } from '../../state/workspaceStore';
import type {
  AnnotationRecord,
  PageGeometry,
  ReviewState,
} from '../../types/pdf';

interface CanvasAnnotOverlayProps {
  pageNumber: number;
  geom?: PageGeometry;
  isPrimary: boolean;
}

interface TextPromptState {
  mode: 'insertText' | 'replaceText' | 'stickyNote' | 'callout';
  point?: [number, number];
  rect?: [number, number, number, number];
  calloutPoints?: [number, number][];
  boxRect?: [number, number, number, number];
  text: string;
}

function rgbCss(rgb: [number, number, number], alpha = 1): string {
  const r = Math.round(rgb[0] * 255);
  const g = Math.round(rgb[1] * 255);
  const b = Math.round(rgb[2] * 255);
  return `rgba(${r}, ${g}, ${b}, ${alpha})`;
}

export const CanvasAnnotOverlay: React.FC<CanvasAnnotOverlayProps> = ({
  pageNumber,
  geom,
  isPrimary,
}) => {
  const {
    annotTool,
    annotColor,
    annotInteriorColor,
    annotOpacity,
    annotBorderWidth,
    annotAuthor,
    allAnnotations,
    pageScale,
    selectedAnnotId,
    pendingStampConfig,
    setSelectedAnnotId,
    addTextMarkup,
    addStickyNote,
    replyToAnnotation,
    addCallout,
    addInkDrawing,
    addShapeAnnotation,
    updateAnnotation,
    deleteAnnotation,
    addDistanceMeasurement,
    addPerimeterMeasurement,
    addAreaMeasurement,
    openScaleCalibrationDialog,
    placeConfiguredStamp,
    addPageAttachmentAtPoint,
    extractAttachmentFromDialog,
    attachments,
    setAnnotTool,
    editTool,
    formDesignerMode,
  } = useWorkspaceStore();

  const overlayRef = useRef<HTMLDivElement | null>(null);
  const [dragStart, setDragStart] = useState<[number, number] | null>(null);
  const [dragCurr, setDragCurr] = useState<[number, number] | null>(null);
  const [inkStrokeNorm, setInkStrokeNorm] = useState<[number, number][]>([]);
  const [polyNormPts, setPolyNormPts] = useState<[number, number][]>([]);
  const [hoverNormPt, setHoverNormPt] = useState<[number, number] | null>(null);
  const [prompt, setPrompt] = useState<TextPromptState | null>(null);
  const [editText, setEditText] = useState('');
  const [replyText, setReplyText] = useState('');

  const pageAnnots = useMemo(
    () => allAnnotations.filter((a) => a.page_number === pageNumber && !a.in_reply_to_nm),
    [allAnnotations, pageNumber],
  );

  const selectedAnnot = useMemo(
    () =>
      selectedAnnotId
        ? allAnnotations.find(
            (a) =>
              a.annot_id[0] === selectedAnnotId[0] &&
              a.annot_id[1] === selectedAnnotId[1],
          ) ?? null
        : null,
    [allAnnotations, selectedAnnotId],
  );

  useEffect(() => {
    setEditText(selectedAnnot?.contents ?? '');
    setReplyText('');
  }, [selectedAnnot]);

  // Araç veya sayfa değiştiğinde tamamlanmamış çizimi sıfırla
  useEffect(() => {
    setDragStart(null);
    setDragCurr(null);
    setInkStrokeNorm([]);
    setPolyNormPts([]);
    setPrompt(null);
  }, [annotTool, pageNumber]);

  const commitPolyPoints = async (ptsNorm: [number, number][]) => {
    if (!geom || ptsNorm.length < 2) {
      setPolyNormPts([]);
      return;
    }
    const pdfPts = ptsNorm.map(([nx, ny]) => viewportNormPointToPdf(nx, ny, geom));
    setPolyNormPts([]);

    if (annotTool === 'measurePerimeter') {
      await addPerimeterMeasurement(pageNumber, pdfPts);
    } else if (annotTool === 'measureArea') {
      if (pdfPts.length >= 3) {
        await addAreaMeasurement(pageNumber, pdfPts);
      }
    } else if (annotTool === 'annotPolygon' || annotTool === 'annotPolyline') {
      await addShapeAnnotation({
        page_number: pageNumber,
        kind: annotTool === 'annotPolygon' ? 'Polygon' : 'PolyLine',
        rect: null,
        line_points: null,
        vertices: pdfPts,
        line_endings: null,
        color_rgb: annotColor,
        interior_rgb: annotTool === 'annotPolygon' ? annotInteriorColor : null,
        border_width: annotBorderWidth,
        opacity: annotOpacity,
        author: annotAuthor,
        contents: annotTool === 'annotPolygon' ? 'Çokgen' : 'Çoklu Çizgi',
        subject: null,
      });
    }
  };

  const keyHandlerRef = useRef<(e: KeyboardEvent) => void>(() => {});
  keyHandlerRef.current = (e: KeyboardEvent) => {
    if (e.key === 'Escape') {
      setPolyNormPts([]);
      setDragStart(null);
      setDragCurr(null);
      setInkStrokeNorm([]);
      setPrompt(null);
    } else if (
      e.key === 'Enter' &&
      isPrimary &&
      polyNormPts.length >= 2 &&
      ['annotPolygon', 'annotPolyline', 'measurePerimeter', 'measureArea'].includes(annotTool)
    ) {
      e.preventDefault();
      void commitPolyPoints(polyNormPts);
    }
  };

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => keyHandlerRef.current(e);
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, []);

  if (!geom) return null;

  const isMultiClickTool =
    annotTool === 'annotPolygon' ||
    annotTool === 'annotPolyline' ||
    annotTool === 'measurePerimeter' ||
    annotTool === 'measureArea';

  const getNormPos = (clientX: number, clientY: number): [number, number] | null => {
    const el = overlayRef.current;
    if (!el) return null;
    const rect = el.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return null;
    return [
      Math.max(0, Math.min(1, (clientX - rect.left) / rect.width)),
      Math.max(0, Math.min(1, (clientY - rect.top) / rect.height)),
    ];
  };

  const handlePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!isPrimary || annotTool === 'none') return;
    const target = e.target as HTMLElement;
    if (target.closest('[data-annot-ui="true"]')) return;

    const pt = getNormPos(e.clientX, e.clientY);
    if (!pt) return;

    if (annotTool === 'stickyNote') {
      const pdfPt = viewportNormPointToPdf(pt[0], pt[1], geom);
      setPrompt({ mode: 'stickyNote', point: pdfPt, text: '' });
      return;
    }

    if (annotTool === 'insertText') {
      const pdfPt = viewportNormPointToPdf(pt[0], pt[1], geom);
      setPrompt({
        mode: 'insertText',
        rect: [pdfPt[0] - 5, pdfPt[1] - 2, pdfPt[0] + 5, pdfPt[1] + 10],
        text: '',
      });
      return;
    }

    if (annotTool === 'fileAttachment') {
      const pdfPt = viewportNormPointToPdf(pt[0], pt[1], geom);
      void addPageAttachmentAtPoint(pageNumber, pdfPt, '');
      return;
    }

    if (annotTool === 'stamp') {
      const pdfPt = viewportNormPointToPdf(pt[0], pt[1], geom);
      const hw = pendingStampConfig.widthPt * 0.5;
      const hh = pendingStampConfig.heightPt * 0.5;
      void placeConfiguredStamp(pageNumber, [
        pdfPt[0] - hw,
        pdfPt[1] - hh,
        pdfPt[0] + hw,
        pdfPt[1] + hh,
      ]);
      return;
    }

    if (annotTool === 'measureDistance' || annotTool === 'calibrateScale') {
      if (polyNormPts.length === 0) {
        setPolyNormPts([pt]);
      } else {
        const p1 = viewportNormPointToPdf(polyNormPts[0][0], polyNormPts[0][1], geom);
        const p2 = viewportNormPointToPdf(pt[0], pt[1], geom);
        setPolyNormPts([]);
        if (annotTool === 'measureDistance') {
          void addDistanceMeasurement(pageNumber, p1, p2);
        } else {
          setAnnotTool('none');
          openScaleCalibrationDialog([p1, p2]);
        }
      }
      return;
    }

    if (isMultiClickTool) {
      if (e.detail >= 2 && polyNormPts.length >= 2) {
        void commitPolyPoints(polyNormPts);
      } else {
        setPolyNormPts((prev) => [...prev, pt]);
      }
      return;
    }

    if (annotTool === 'freehand') {
      setInkStrokeNorm([pt]);
      e.currentTarget.setPointerCapture(e.pointerId);
      return;
    }

    // Sürükleyerek dikdörtgen/çizgi/çağrı çizilen araçlar
    setDragStart(pt);
    setDragCurr(pt);
    e.currentTarget.setPointerCapture(e.pointerId);
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    const pt = getNormPos(e.clientX, e.clientY);
    if (!pt) return;
    if (isMultiClickTool || annotTool === 'measureDistance' || annotTool === 'calibrateScale') {
      setHoverNormPt(pt);
    }
    if (annotTool === 'freehand' && inkStrokeNorm.length > 0) {
      setInkStrokeNorm((prev) => [...prev, pt]);
      return;
    }
    if (dragStart) {
      setDragCurr(pt);
    }
  };

  const handlePointerUp = async (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }

    if (annotTool === 'freehand' && inkStrokeNorm.length >= 2) {
      const pts = inkStrokeNorm.map(([nx, ny]) => viewportNormPointToPdf(nx, ny, geom));
      setInkStrokeNorm([]);
      await addInkDrawing({
        page_number: pageNumber,
        paths: [pts],
        color_rgb: annotColor,
        border_width: annotBorderWidth,
        opacity: annotOpacity,
        author: annotAuthor,
        contents: 'Serbest Çizim',
        subject: null,
      });
      return;
    }

    if (!dragStart || !dragCurr) return;
    const s = dragStart;
    const c = dragCurr;
    setDragStart(null);
    setDragCurr(null);

    const dist = Math.hypot(c[0] - s[0], c[1] - s[1]);
    if (dist < 0.006) return;

    const p1 = viewportNormPointToPdf(s[0], s[1], geom);
    const p2 = viewportNormPointToPdf(c[0], c[1], geom);
    const pdfRect = viewportNormToPdfRect(s[0], s[1], c[0], c[1], geom);

    if (annotTool === 'highlight' || annotTool === 'underline' || annotTool === 'strikethrough') {
      const kind =
        annotTool === 'highlight'
          ? 'Highlight'
          : annotTool === 'underline'
            ? 'Underline'
            : 'StrikeOut';
      await addTextMarkup({
        page_number: pageNumber,
        kind,
        rect: pdfRect,
        quad_points: null,
        color_rgb: annotColor,
        opacity: annotTool === 'highlight' ? Math.min(annotOpacity, 0.55) : annotOpacity,
        author: annotAuthor,
        contents: '',
        subject: null,
      });
    } else if (annotTool === 'replaceText') {
      setPrompt({ mode: 'replaceText', rect: pdfRect, text: '' });
    } else if (annotTool === 'callout') {
      const knee: [number, number] = [(p1[0] + p2[0]) * 0.5, p2[1]];
      const bw = 150;
      const bh = 46;
      const boxRect: [number, number, number, number] =
        p2[0] >= p1[0]
          ? [p2[0], p2[1] - bh * 0.5, p2[0] + bw, p2[1] + bh * 0.5]
          : [p2[0] - bw, p2[1] - bh * 0.5, p2[0], p2[1] + bh * 0.5];
      setPrompt({
        mode: 'callout',
        calloutPoints: [p1, knee, p2],
        boxRect,
        text: '',
      });
    } else if (annotTool === 'annotLine') {
      await addShapeAnnotation({
        page_number: pageNumber,
        kind: 'Line',
        rect: null,
        line_points: [p1[0], p1[1], p2[0], p2[1]],
        vertices: [],
        line_endings: ['None', 'ClosedArrow'],
        color_rgb: annotColor,
        interior_rgb: null,
        border_width: annotBorderWidth,
        opacity: annotOpacity,
        author: annotAuthor,
        contents: 'Çizgi',
        subject: null,
      });
    } else if (annotTool === 'annotRect' || annotTool === 'annotEllipse') {
      await addShapeAnnotation({
        page_number: pageNumber,
        kind: annotTool === 'annotRect' ? 'Square' : 'Circle',
        rect: pdfRect,
        line_points: null,
        vertices: [],
        line_endings: null,
        color_rgb: annotColor,
        interior_rgb: annotInteriorColor,
        border_width: annotBorderWidth,
        opacity: annotOpacity,
        author: annotAuthor,
        contents: annotTool === 'annotRect' ? 'Dikdörtgen' : 'Elips',
        subject: null,
      });
    }
  };

  const handleConfirmPrompt = async () => {
    if (!prompt) return;
    const text = prompt.text.trim();
    const cur = prompt;
    setPrompt(null);

    if (cur.mode === 'stickyNote' && cur.point) {
      await addStickyNote({
        page_number: pageNumber,
        point: cur.point,
        icon: 'Comment',
        color_rgb: annotColor,
        opacity: annotOpacity,
        author: annotAuthor,
        contents: text || 'Not',
        subject: null,
      });
    } else if (cur.mode === 'insertText' && cur.rect) {
      await addTextMarkup({
        page_number: pageNumber,
        kind: 'Caret',
        rect: cur.rect,
        quad_points: null,
        color_rgb: annotColor,
        opacity: annotOpacity,
        author: annotAuthor,
        contents: text,
        subject: null,
      });
    } else if (cur.mode === 'replaceText' && cur.rect) {
      await addTextMarkup({
        page_number: pageNumber,
        kind: 'ReplaceText',
        rect: cur.rect,
        quad_points: null,
        color_rgb: annotColor,
        opacity: annotOpacity,
        author: annotAuthor,
        contents: text,
        subject: null,
      });
    } else if (cur.mode === 'callout' && cur.calloutPoints && cur.boxRect) {
      await addCallout({
        page_number: pageNumber,
        callout_points: cur.calloutPoints,
        box_rect: cur.boxRect,
        font_family: 'Liberation Sans',
        font_size: 10.5,
        color_rgb: annotColor,
        interior_rgb: annotInteriorColor ?? [1, 0.99, 0.9],
        border_width: annotBorderWidth,
        opacity: annotOpacity,
        line_ending: 'ClosedArrow',
        author: annotAuthor,
        contents: text || 'Çağrı Notu',
        subject: null,
      });
    }
  };

  // Canlı Türkçe kalibreli ölçüm ön izleme metni
  let liveMeasurePreview: string | null = null;
  if (
    (annotTool === 'measureDistance' ||
      annotTool === 'measurePerimeter' ||
      annotTool === 'measureArea') &&
    polyNormPts.length >= 1 &&
    hoverNormPt
  ) {
    const previewPts = [...polyNormPts, hoverNormPt].map(([nx, ny]) =>
      viewportNormPointToPdf(nx, ny, geom),
    );
    if (annotTool === 'measureArea' && previewPts.length >= 3) {
      const area =
        computePolygonAreaPt2(previewPts) * pageScale.units_per_pt * pageScale.units_per_pt;
      liveMeasurePreview = formatMeasureValueTr(area, pageScale.unit, true, pageScale.precision);
    } else {
      const len = computePolylineLengthPt(previewPts) * pageScale.units_per_pt;
      liveMeasurePreview = formatMeasureValueTr(len, pageScale.unit, false, pageScale.precision);
    }
  }

  const pageAttFor = (rec: AnnotationRecord) =>
    attachments.find(
      (att) =>
        att.annot_id &&
        att.annot_id[0] === rec.annot_id[0] &&
        att.annot_id[1] === rec.annot_id[1],
    );

  const pageReplies = (rec: AnnotationRecord) =>
    allAnnotations.filter((a) => a.in_reply_to_nm === rec.nm);

  return (
    <div
      ref={overlayRef}
      onPointerDown={handlePointerDown}
      onPointerMove={handlePointerMove}
      onPointerUp={(e) => void handlePointerUp(e)}
      className={`absolute inset-0 z-10 ${
        annotTool !== 'none' && isPrimary
          ? 'cursor-crosshair pointer-events-auto'
          : 'pointer-events-none'
      }`}
    >
      {/* Sayfadaki mevcut açıklamalar için etkileşimli seçim çerçeveleri ve iğneler */}
      {pageAnnots.map((rec) => {
        const vrect = pdfRectToViewportRect(rec.rect, geom);
        const isSel =
          selectedAnnotId?.[0] === rec.annot_id[0] &&
          selectedAnnotId?.[1] === rec.annot_id[1];
        const showPin =
          rec.kind === 'StickyNote' || rec.kind === 'FileAttachment';

        return (
          <button
            key={`${rec.annot_id[0]}-${rec.annot_id[1]}`}
            data-annot-ui="true"
            type="button"
            title={`${TR.annot.kinds[rec.kind]}${rec.contents ? `: ${rec.contents}` : ''}`}
            onClick={(ev) => {
              ev.stopPropagation();
              setSelectedAnnotId(isSel ? null : rec.annot_id);
            }}
            style={{
              left: `${vrect.leftPct}%`,
              top: `${vrect.topPct}%`,
              width: `${vrect.widthPct}%`,
              height: `${vrect.heightPct}%`,
            }}
            className={`absolute ${
              annotTool === 'none' && editTool === 'none' && !formDesignerMode
                ? 'pointer-events-auto'
                : 'pointer-events-none'
            } flex items-center justify-center rounded-xs transition-all ${
              isSel
                ? 'ring-2 ring-blue-600 bg-blue-500/10 z-20'
                : 'hover:ring-1 hover:ring-amber-500/80'
            }`}
          >
            {showPin && (
              <span
                style={{ backgroundColor: rgbCss(rec.color_rgb, 0.9) }}
                className="w-5 h-5 rounded-full text-slate-900 shadow flex items-center justify-center border border-slate-800/30"
              >
                {rec.kind === 'StickyNote' ? (
                  <MessageSquare className="w-3 h-3" />
                ) : (
                  <Paperclip className="w-3 h-3" />
                )}
              </span>
            )}
          </button>
        );
      })}

      {/* Canlı sürükleme dikdörtgeni */}
      {dragStart && dragCurr && annotTool !== 'annotLine' && annotTool !== 'callout' && (
        <div
          style={{
            left: `${Math.min(dragStart[0], dragCurr[0]) * 100}%`,
            top: `${Math.min(dragStart[1], dragCurr[1]) * 100}%`,
            width: `${Math.abs(dragCurr[0] - dragStart[0]) * 100}%`,
            height: `${Math.abs(dragCurr[1] - dragStart[1]) * 100}%`,
            borderColor: rgbCss(annotColor, 1),
            backgroundColor: rgbCss(annotColor, annotTool === 'highlight' ? 0.35 : 0.12),
          }}
          className={`absolute border-2 pointer-events-none ${
            annotTool === 'annotEllipse' ? 'rounded-full' : 'rounded-xs'
          }`}
        />
      )}

      {/* Canlı SVG çizim / çokgen / ölçüm ön izlemesi */}
      <svg
        viewBox="0 0 100 100"
        preserveAspectRatio="none"
        className="absolute inset-0 w-full h-full pointer-events-none"
      >
        {inkStrokeNorm.length >= 2 && (
          <polyline
            fill="none"
            stroke={rgbCss(annotColor, annotOpacity)}
            strokeWidth={0.6}
            points={inkStrokeNorm.map((p) => `${p[0] * 100},${p[1] * 100}`).join(' ')}
          />
        )}
        {dragStart && dragCurr && (annotTool === 'annotLine' || annotTool === 'callout') && (
          <line
            x1={dragStart[0] * 100}
            y1={dragStart[1] * 100}
            x2={dragCurr[0] * 100}
            y2={dragCurr[1] * 100}
            stroke={rgbCss(annotColor, 1)}
            strokeWidth={0.5}
          />
        )}
        {polyNormPts.length >= 1 && (
          <>
            <polyline
              fill={
                annotTool === 'annotPolygon' || annotTool === 'measureArea'
                  ? rgbCss(annotInteriorColor ?? annotColor, 0.2)
                  : 'none'
              }
              stroke={rgbCss(annotColor, 1)}
              strokeWidth={0.45}
              strokeDasharray="1.2 0.8"
              points={[...polyNormPts, ...(hoverNormPt ? [hoverNormPt] : [])]
                .map((p) => `${p[0] * 100},${p[1] * 100}`)
                .join(' ')}
            />
            {polyNormPts.map((p, i) => (
              <circle
                key={i}
                cx={p[0] * 100}
                cy={p[1] * 100}
                r={0.75}
                fill={rgbCss(annotColor, 1)}
              />
            ))}
          </>
        )}
      </svg>

      {/* Çoklu nokta bitirme ve canlı ölçüm çubuğu */}
      {isPrimary && (polyNormPts.length > 0 || liveMeasurePreview) && (
        <div
          data-annot-ui="true"
          className="absolute top-2 left-1/2 -translate-x-1/2 z-30 flex items-center gap-2 px-3 py-1.5 rounded-full bg-slate-900/90 text-white text-xs shadow-lg pointer-events-auto"
        >
          {liveMeasurePreview && (
            <span className="font-bold text-amber-300">{liveMeasurePreview}</span>
          )}
          <span className="opacity-85">{TR.annot.finishPolyHint}</span>
          {isMultiClickTool && polyNormPts.length >= 2 && (
            <button
              type="button"
              onClick={() => void commitPolyPoints(polyNormPts)}
              className="px-2 py-0.5 rounded bg-emerald-600 hover:bg-emerald-700 font-semibold"
            >
              Bitir
            </button>
          )}
        </div>
      )}

      {/* Yeni metin / yapışkan not / çağrı girişi penceresi */}
      {prompt && isPrimary && (
        <div
          data-annot-ui="true"
          className="absolute top-4 left-1/2 -translate-x-1/2 z-30 w-80 bg-white rounded-lg shadow-xl border border-slate-300 p-3 space-y-2 text-xs pointer-events-auto"
        >
          <div className="flex items-center justify-between font-semibold text-slate-800">
            <span>
              {prompt.mode === 'replaceText'
                ? TR.annot.replacePromptTitle
                : prompt.mode === 'insertText'
                  ? TR.annot.insertPromptTitle
                  : prompt.mode === 'callout'
                    ? TR.annot.calloutPromptTitle
                    : TR.annot.stickyPromptTitle}
            </span>
            <button
              type="button"
              onClick={() => setPrompt(null)}
              className="text-slate-400 hover:text-slate-700"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </div>
          <textarea
            autoFocus
            rows={3}
            value={prompt.text}
            onChange={(e) => setPrompt({ ...prompt, text: e.target.value })}
            onKeyDown={(e) => {
              if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
                void handleConfirmPrompt();
              }
            }}
            className="w-full px-2 py-1.5 border border-slate-300 rounded focus:outline-none focus:border-blue-600"
          />
          <div className="flex justify-end gap-1.5">
            <button
              type="button"
              onClick={() => setPrompt(null)}
              className="px-2.5 py-1 rounded border border-slate-300 text-slate-700 hover:bg-slate-100"
            >
              {TR.metadataDialog.cancel}
            </button>
            <button
              type="button"
              onClick={() => void handleConfirmPrompt()}
              className="inline-flex items-center gap-1 px-2.5 py-1 rounded bg-blue-700 text-white font-semibold hover:bg-blue-800"
            >
              <Check className="w-3 h-3" />
              {TR.annot.saveNoteBtn}
            </button>
          </div>
        </div>
      )}

      {/* Seçili açıklama düzenleme/yanıtlama açılır kartı */}
      {selectedAnnot && selectedAnnot.page_number === pageNumber && isPrimary && !prompt && (
        <div
          data-annot-ui="true"
          onClick={(e) => e.stopPropagation()}
          className="absolute bottom-3 right-3 z-30 w-80 bg-white rounded-lg shadow-xl border border-slate-300 p-3 space-y-2 text-xs pointer-events-auto"
        >
          <div className="flex items-center justify-between border-b border-slate-200 pb-1.5">
            <div>
              <div className="font-bold text-slate-900">
                {TR.annot.kinds[selectedAnnot.kind]}
              </div>
              <div className="text-[10px] text-slate-500">
                {selectedAnnot.author || TR.annot.defaultAuthor}
                {selectedAnnot.measure_display ? ` · ${selectedAnnot.measure_display}` : ''}
              </div>
            </div>
            <button
              type="button"
              onClick={() => setSelectedAnnotId(null)}
              className="p-1 rounded hover:bg-slate-100 text-slate-500"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </div>

          <textarea
            rows={2}
            value={editText}
            onChange={(e) => setEditText(e.target.value)}
            className="w-full px-2 py-1 border border-slate-300 rounded text-xs"
          />

          <div className="flex items-center justify-between gap-2">
            <select
              value={selectedAnnot.state}
              onChange={(e) =>
                void updateAnnotation({
                  page_number: selectedAnnot.page_number,
                  annot_id: selectedAnnot.annot_id,
                  contents: null,
                  author: null,
                  subject: null,
                  color_rgb: null,
                  interior_rgb: undefined,
                  opacity: null,
                  border_width: null,
                  state: e.target.value as ReviewState,
                  rect: null,
                })
              }
              className="px-2 py-1 border border-slate-300 rounded bg-white text-[11px]"
            >
              {(['None', 'Accepted', 'Rejected', 'Cancelled', 'Completed'] as ReviewState[]).map(
                (st) => (
                  <option key={st} value={st}>
                    {TR.annot.states[st]}
                  </option>
                ),
              )}
            </select>

            <div className="flex items-center gap-1">
              <button
                type="button"
                onClick={() =>
                  void updateAnnotation({
                    page_number: selectedAnnot.page_number,
                    annot_id: selectedAnnot.annot_id,
                    contents: editText,
                    author: null,
                    subject: null,
                    color_rgb: null,
                    interior_rgb: undefined,
                    opacity: null,
                    border_width: null,
                    state: null,
                    rect: null,
                  })
                }
                className="px-2 py-1 rounded bg-blue-700 text-white font-medium hover:bg-blue-800"
              >
                {TR.annot.editContentsBtn}
              </button>
              <button
                type="button"
                title={TR.annot.deleteAnnotBtn}
                onClick={() =>
                  void deleteAnnotation(selectedAnnot.page_number, selectedAnnot.annot_id)
                }
                className="p-1.5 rounded bg-rose-50 text-rose-700 border border-rose-200 hover:bg-rose-100"
              >
                <Trash2 className="w-3.5 h-3.5" />
              </button>
            </div>
          </div>

          {selectedAnnot.kind === 'FileAttachment' && (
            <button
              type="button"
              onClick={() => {
                const att = pageAttFor(selectedAnnot);
                if (att) void extractAttachmentFromDialog(att);
              }}
              className="w-full inline-flex items-center justify-center gap-1.5 py-1 rounded border border-slate-300 bg-slate-50 hover:bg-slate-100 text-slate-800 font-medium"
            >
              <Download className="w-3.5 h-3.5" />
              <span>{selectedAnnot.attachment_filename ?? TR.attachmentsPanel.extractBtn}</span>
            </button>
          )}

          {/* Yanıtlar */}
          {pageReplies(selectedAnnot).length > 0 && (
            <div className="max-h-24 overflow-y-auto space-y-1 pt-1 border-t border-slate-200">
              {pageReplies(selectedAnnot).map((rep) => (
                <div
                  key={`${rep.annot_id[0]}-${rep.annot_id[1]}`}
                  className="p-1.5 rounded bg-slate-50 border border-slate-200 text-[11px]"
                >
                  <span className="font-semibold text-slate-800">
                    {rep.author || TR.annot.defaultAuthor}:{' '}
                  </span>
                  <span className="text-slate-700">{rep.contents}</span>
                </div>
              ))}
            </div>
          )}

          <div className="flex gap-1 pt-1 border-t border-slate-200">
            <input
              type="text"
              value={replyText}
              onChange={(e) => setReplyText(e.target.value)}
              placeholder={TR.annot.replyPlaceholder}
              onKeyDown={(e) => {
                if (e.key === 'Enter' && replyText.trim()) {
                  void replyToAnnotation(
                    selectedAnnot.page_number,
                    selectedAnnot.annot_id,
                    replyText,
                  );
                  setReplyText('');
                }
              }}
              className="flex-1 px-2 py-1 border border-slate-300 rounded text-[11px]"
            />
            <button
              type="button"
              onClick={() => {
                if (!replyText.trim()) return;
                void replyToAnnotation(
                  selectedAnnot.page_number,
                  selectedAnnot.annot_id,
                  replyText,
                );
                setReplyText('');
              }}
              className="p-1.5 rounded bg-slate-800 text-white hover:bg-slate-900"
              title={TR.annot.sendReplyBtn}
            >
              <Send className="w-3 h-3" />
            </button>
          </div>
        </div>
      )}
    </div>
  );
};
