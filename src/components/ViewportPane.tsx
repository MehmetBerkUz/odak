import React, { useEffect, useState } from 'react';
import { ChevronLeft, ChevronRight, Loader2 } from 'lucide-react';
import { TR } from '../i18n/tr';
import { isTauriRuntime, pdfApi } from '../lib/ipc';
import { pdfRectToViewportRect } from '../lib/bookmarksTree';
import { useWorkspaceStore } from '../state/workspaceStore';
import type { ReflowBlock, ReflowTheme } from '../types/pdf';
import { CanvasAnnotOverlay } from './editor/CanvasAnnotOverlay';
import { CanvasEditOverlay } from './editor/CanvasEditOverlay';
import { CanvasFormOverlay } from './editor/CanvasFormOverlay';

interface ViewportPaneProps {
  paneLabel: string;
  pageNumber: number;
  pageCount: number;
  isPrimary?: boolean;
  onChangePage: (p: number) => void;
}

const REFLOW_THEMES: Record<ReflowTheme, { label: string; boxClass: string; metaClass: string }> = {
  light: {
    label: TR.reflow.light,
    boxClass: 'bg-white text-slate-900 border-slate-200',
    metaClass: 'text-slate-500 border-slate-200',
  },
  sepia: {
    label: TR.reflow.sepia,
    boxClass: 'bg-amber-50 text-stone-900 border-amber-200',
    metaClass: 'text-amber-900 border-amber-200',
  },
  dark: {
    label: TR.reflow.dark,
    boxClass: 'bg-slate-900 text-slate-100 border-slate-700',
    metaClass: 'text-slate-400 border-slate-700',
  },
};

export const ViewportPane: React.FC<ViewportPaneProps> = ({
  paneLabel,
  pageNumber,
  pageCount,
  isPrimary = true,
  onChangePage,
}) => {
  const {
    tabs,
    activeDocId,
    zoomPercent,
    reflowMode,
    reflowTheme,
    reflowFontSize,
    docSearchHits,
    activeHitIndex,
    setZoomPercent,
    setReflowTheme,
    setReflowFontSize,
    refreshEditableModel,
    refreshAnnotationsAndAttachments,
    refreshPageScale,
    refreshFormFields,
    ttsBarOpen,
    ttsSentences,
    ttsActiveIndex,
  } = useWorkspaceStore();

  const activeTab = activeDocId ? tabs[activeDocId] : undefined;
  const geom = activeTab?.summary.pages[pageNumber - 1];
  const revision = activeTab?.summary.revision ?? 0;

  const [imgSrc, setImgSrc] = useState<string | null>(null);
  const [loadingImg, setLoadingImg] = useState(false);
  const [reflowBlocks, setReflowBlocks] = useState<ReflowBlock[]>([]);
  const [loadingReflow, setLoadingReflow] = useState(false);

  const scale = zoomPercent / 100;
  const boxWidth = geom ? Math.round(geom.width_pt * scale) : 595;
  const boxHeight = geom ? Math.round(geom.height_pt * scale) : 842;

  useEffect(() => {
    if (!activeDocId || !isPrimary || reflowMode || !isTauriRuntime()) {
      return;
    }
    void refreshEditableModel(pageNumber);
    void refreshAnnotationsAndAttachments();
    void refreshPageScale();
    void refreshFormFields();
  }, [
    activeDocId,
    pageNumber,
    revision,
    isPrimary,
    reflowMode,
    refreshEditableModel,
    refreshAnnotationsAndAttachments,
    refreshPageScale,
    refreshFormFields,
  ]);

  useEffect(() => {
    if (!activeDocId || reflowMode || !isTauriRuntime()) {
      return;
    }
    let cancelled = false;
    const dpi = Math.max(48, Math.min(288, Math.round(72 * scale * (window.devicePixelRatio || 1))));
    setLoadingImg(true);
    pdfApi
      .renderPagePngBase64(activeDocId, pageNumber, dpi)
      .then((data) => {
        if (!cancelled) {
          setImgSrc(`data:image/png;base64,${data.png_base64}`);
          setLoadingImg(false);
        }
      })
      .catch(() => {
        if (!cancelled) {
          setImgSrc(null);
          setLoadingImg(false);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [activeDocId, pageNumber, revision, scale, reflowMode]);

  useEffect(() => {
    if (!activeDocId || !reflowMode || !isTauriRuntime()) {
      return;
    }
    let cancelled = false;
    setLoadingReflow(true);
    pdfApi
      .getReflowContent(activeDocId, pageNumber)
      .then((blocks) => {
        if (!cancelled) {
          setReflowBlocks(blocks);
          setLoadingReflow(false);
        }
      })
      .catch(() => {
        if (!cancelled) {
          setReflowBlocks([]);
          setLoadingReflow(false);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [activeDocId, pageNumber, revision, reflowMode]);

  const pageHits = docSearchHits
    .map((hit, idx) => ({ hit, idx }))
    .filter(({ hit }) => hit.page_number === pageNumber);

  const handleWheel = (e: React.WheelEvent<HTMLDivElement>) => {
    if (e.ctrlKey || e.metaKey) {
      e.preventDefault();
      setZoomPercent(zoomPercent + (e.deltaY < 0 ? 10 : -10));
    }
  };

  const themeStyle = REFLOW_THEMES[reflowTheme];

  return (
    <div
      onWheel={handleWheel}
      className="flex-1 flex flex-col bg-slate-200/80 overflow-hidden min-w-0 min-h-0"
    >
      <div className="flex items-center justify-between px-3 py-1 bg-slate-100 border-b border-slate-300 text-xs text-slate-700">
        <span className="font-medium">{paneLabel}</span>
        <div className="flex items-center gap-1.5">
          <button
            type="button"
            disabled={pageNumber <= 1}
            onClick={() => onChangePage(pageNumber - 1)}
            className="p-0.5 rounded hover:bg-slate-200 disabled:opacity-40"
          >
            <ChevronLeft className="w-4 h-4" />
          </button>
          <span>
            {TR.viewport.pageLabel} {pageNumber} / {pageCount}
          </span>
          <button
            type="button"
            disabled={pageNumber >= pageCount}
            onClick={() => onChangePage(pageNumber + 1)}
            className="p-0.5 rounded hover:bg-slate-200 disabled:opacity-40"
          >
            <ChevronRight className="w-4 h-4" />
          </button>
        </div>
      </div>

      <div className="flex-1 overflow-auto p-6 flex justify-center items-start">
        {reflowMode ? (
          <div
            className={`w-full max-w-3xl border rounded-lg shadow-sm p-6 space-y-4 ${themeStyle.boxClass}`}
          >
            <div
              className={`flex flex-wrap items-center justify-between gap-2 pb-3 border-b text-xs ${themeStyle.metaClass}`}
            >
              <span className="font-semibold">{TR.reflow.header}</span>
              <div className="flex items-center gap-3">
                <div className="flex items-center gap-1">
                  <span>{TR.reflow.themeLabel}:</span>
                  {(['light', 'sepia', 'dark'] as ReflowTheme[]).map((t) => (
                    <button
                      key={t}
                      type="button"
                      onClick={() => setReflowTheme(t)}
                      className={`px-2 py-0.5 rounded text-[11px] border ${
                        reflowTheme === t
                          ? 'bg-blue-700 text-white border-blue-700'
                          : 'border-current opacity-70 hover:opacity-100'
                      }`}
                    >
                      {REFLOW_THEMES[t].label}
                    </button>
                  ))}
                </div>
                <div className="flex items-center gap-1.5">
                  <span>{TR.reflow.fontSizeLabel}:</span>
                  <input
                    type="range"
                    min={12}
                    max={28}
                    value={reflowFontSize}
                    onChange={(e) => setReflowFontSize(Number(e.target.value))}
                    className="w-20"
                  />
                  <span>{reflowFontSize}px</span>
                </div>
              </div>
            </div>

            {loadingReflow ? (
              <div className="flex items-center gap-2 text-xs opacity-75">
                <Loader2 className="w-4 h-4 animate-spin" />
                <span>{TR.viewport.renderingPage}</span>
              </div>
            ) : reflowBlocks.length === 0 ? (
              <p className="text-xs opacity-75">{TR.reflow.emptyPage}</p>
            ) : (
              <div className="space-y-3 select-text">
                {reflowBlocks.map((block, idx) => {
                  if (block.kind === 'Heading1') {
                    return (
                      <h2
                        key={idx}
                        style={{ fontSize: `${Math.round(reflowFontSize * 1.45)}px` }}
                        className="font-bold leading-snug"
                      >
                        {block.text}
                      </h2>
                    );
                  }
                  if (block.kind === 'Heading2') {
                    return (
                      <h3
                        key={idx}
                        style={{ fontSize: `${Math.round(reflowFontSize * 1.2)}px` }}
                        className="font-semibold leading-snug"
                      >
                        {block.text}
                      </h3>
                    );
                  }
                  if (block.kind === 'ListItem') {
                    return (
                      <p
                        key={idx}
                        style={{ fontSize: `${reflowFontSize}px` }}
                        className="pl-4 leading-relaxed"
                      >
                        {block.text}
                      </p>
                    );
                  }
                  if (block.kind === 'ImagePlaceholder') {
                    return (
                      <div
                        key={idx}
                        className="px-3 py-2 rounded border border-dashed border-current/30 text-xs opacity-80"
                      >
                        {block.text}
                      </div>
                    );
                  }
                  return (
                    <p
                      key={idx}
                      style={{ fontSize: `${reflowFontSize}px` }}
                      className={`leading-relaxed ${block.is_bold ? 'font-semibold' : ''} ${
                        block.is_italic ? 'italic' : ''
                      }`}
                    >
                      {block.text}
                    </p>
                  );
                })}
              </div>
            )}
          </div>
        ) : (
          <div
            style={{ width: `${boxWidth}px`, height: `${boxHeight}px` }}
            className="relative bg-white shadow-md border border-slate-300 rounded-xs overflow-hidden shrink-0"
          >
            {imgSrc ? (
              <img
                src={imgSrc}
                alt={`${activeTab?.summary.display_name ?? 'PDF'} — ${TR.viewport.pageLabel} ${pageNumber}`}
                draggable={false}
                className="w-full h-full object-contain block"
              />
            ) : (
              <div className="w-full h-full p-8 flex flex-col justify-between text-slate-500">
                <div className="space-y-2">
                  <div className="text-xs font-semibold text-slate-400">
                    {activeTab?.summary.display_name} · {TR.viewport.pageLabel} {pageNumber}
                  </div>
                  <p className="text-xs">{TR.viewport.blankPageHint}</p>
                </div>
                {geom && (
                  <div className="text-[11px] text-slate-400 border-t border-slate-100 pt-2">
                    MediaBox: [{geom.media_box.map((v) => v.toFixed(1)).join(', ')}] ·{' '}
                    {TR.statusBar.rotation}: {geom.rotation}°
                  </div>
                )}
              </div>
            )}

            {/* Arama Eşleşme Vurgulama Katmanı */}
            {geom &&
              pageHits.map(({ hit, idx }) => {
                const isCurrent = idx === activeHitIndex;
                return hit.rects.map((rect, rIdx) => {
                  const box = pdfRectToViewportRect(rect, geom);
                  return (
                    <div
                      key={`${idx}-${rIdx}`}
                      style={{
                        left: `${box.leftPct}%`,
                        top: `${box.topPct}%`,
                        width: `${box.widthPct}%`,
                        height: `${box.heightPct}%`,
                      }}
                      className={`absolute pointer-events-none rounded-[2px] ${
                        isCurrent
                          ? 'bg-amber-400/50 ring-2 ring-amber-600'
                          : 'bg-yellow-300/40 ring-1 ring-yellow-500/70'
                      }`}
                    />
                  );
                });
              })}

            {/* Sesli Okuma (TTS) Aktif Cümle Vurgulama Katmanı */}
            {geom &&
              ttsBarOpen &&
              ttsActiveIndex >= 0 &&
              ttsSentences[ttsActiveIndex]?.page_number === pageNumber &&
              ttsSentences[ttsActiveIndex].rects.map((rect, rIdx) => {
                const box = pdfRectToViewportRect(rect, geom);
                return (
                  <div
                    key={`tts-hl-${ttsActiveIndex}-${rIdx}`}
                    style={{
                      left: `${box.leftPct}%`,
                      top: `${box.topPct}%`,
                      width: `${box.widthPct}%`,
                      height: `${box.heightPct}%`,
                    }}
                    className="absolute pointer-events-none rounded-[2px] bg-cyan-400/35 ring-2 ring-cyan-600/80"
                  />
                );
              })}

            <CanvasEditOverlay
              pageNumber={pageNumber}
              geom={geom}
              isPrimary={isPrimary}
            />
            <CanvasAnnotOverlay
              pageNumber={pageNumber}
              geom={geom}
              isPrimary={isPrimary}
            />
            <CanvasFormOverlay
              pageNumber={pageNumber}
              geom={geom}
              isPrimary={isPrimary}
            />

            {loadingImg && (
              <div className="absolute top-2 right-2 z-20 px-2 py-1 rounded bg-slate-900/70 text-white text-[11px] flex items-center gap-1.5">
                <Loader2 className="w-3 h-3 animate-spin" />
                <span>{TR.viewport.renderingPage}</span>
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
};
