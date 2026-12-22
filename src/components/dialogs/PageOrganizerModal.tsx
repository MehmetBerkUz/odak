import React, { useEffect, useState } from 'react';
import {
  Check,
  CopyPlus,
  FileOutput,
  FilePlus,
  LayoutGrid,
  RefreshCw,
  RotateCcw,
  RotateCw,
  Trash2,
  X,
} from 'lucide-react';
import { TR } from '../../i18n/tr';
import { isTauriRuntime, pdfApi, pickSavePdfPath } from '../../lib/ipc';
import { reorderArray } from '../../lib/pageHelpers';
import { useWorkspaceStore } from '../../state/workspaceStore';

export const PageOrganizerModal: React.FC = () => {
  const {
    organizerModalOpen,
    setOrganizerModalOpen,
    activeDocId,
    tabs,
    reorderActivePages,
    rotateActivePages,
    deleteActivePages,
    duplicateActivePages,
    extractPagesToNewTab,
    extractPagesToFile,
    setInsertBlankDialogOpen,
    openReplacePagesDialog,
  } = useWorkspaceStore();

  const activeTab = activeDocId ? tabs[activeDocId] : undefined;
  const pageCount = activeTab?.summary.page_count ?? 0;
  const revision = activeTab?.summary.revision ?? 0;

  const [pageOrder, setPageOrder] = useState<number[]>([]);
  const [selectedPages, setSelectedPages] = useState<number[]>([]);
  const [dragIndex, setDragIndex] = useState<number | null>(null);
  const [thumbs, setThumbs] = useState<Record<number, string>>({});

  useEffect(() => {
    if (!organizerModalOpen || !activeDocId) return;
    setPageOrder(Array.from({ length: pageCount }, (_, i) => i + 1));
    setSelectedPages([]);
  }, [organizerModalOpen, activeDocId, pageCount, revision]);

  useEffect(() => {
    if (!organizerModalOpen || !activeDocId || !isTauriRuntime() || pageCount === 0) {
      return;
    }
    let cancelled = false;
    setThumbs({});
    const load = async () => {
      const limit = Math.min(pageCount, 80);
      for (let p = 1; p <= limit; p++) {
        if (cancelled) return;
        try {
          const data = await pdfApi.renderThumbnailBase64(activeDocId, p, 140);
          if (!cancelled) {
            setThumbs((prev) => ({
              ...prev,
              [p]: `data:image/png;base64,${data.png_base64}`,
            }));
          }
        } catch {
          // Küçük resim atlanabilir
        }
      }
    };
    void load();
    return () => {
      cancelled = true;
    };
  }, [organizerModalOpen, activeDocId, pageCount, revision]);

  if (!organizerModalOpen || !activeTab) return null;

  const isReordered = pageOrder.some((p, i) => p !== i + 1);

  const toggleSelect = (p: number, additive: boolean) => {
    setSelectedPages((prev) => {
      if (!additive) return prev.includes(p) && prev.length === 1 ? [] : [p];
      return prev.includes(p) ? prev.filter((x) => x !== p) : [...prev, p];
    });
  };

  const handleExtractFile = async () => {
    if (selectedPages.length === 0) return;
    const target = await pickSavePdfPath('ayiklanan_sayfalar.pdf');
    if (!target) return;
    await extractPagesToFile([...selectedPages].sort((a, b) => a - b), target);
  };

  return (
    <div className="fixed inset-0 z-50 bg-slate-900/55 flex items-center justify-center p-4">
      <div className="w-full max-w-5xl h-[86vh] bg-white rounded-lg border border-slate-300 shadow-2xl flex flex-col overflow-hidden text-xs">
        <div className="flex items-center justify-between px-4 py-3 bg-slate-50 border-b border-slate-200">
          <div className="flex items-center gap-2 font-bold text-slate-900 text-sm">
            <LayoutGrid className="w-4 h-4 text-emerald-700" />
            <span>
              {TR.pagesDialogs.organizer.title} — {activeTab.summary.display_name} ({pageCount}{' '}
              {TR.pagesDialogs.common.pageLabel})
            </span>
          </div>
          <button
            type="button"
            onClick={() => setOrganizerModalOpen(false)}
            className="p-1 rounded hover:bg-slate-200 text-slate-600"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Araç Çubuğu */}
        <div className="px-4 py-2 bg-slate-100 border-b border-slate-200 flex flex-wrap items-center gap-1.5">
          <button
            type="button"
            onClick={() => setSelectedPages([...pageOrder])}
            className="px-2.5 py-1 rounded border border-slate-300 bg-white hover:bg-slate-50"
          >
            {TR.pagesDialogs.organizer.selectAll}
          </button>
          <button
            type="button"
            onClick={() => setSelectedPages([])}
            className="px-2.5 py-1 rounded border border-slate-300 bg-white hover:bg-slate-50"
          >
            {TR.pagesDialogs.organizer.clearSelect}
          </button>

          <div className="w-px h-5 bg-slate-300 mx-1" />

          <button
            type="button"
            disabled={selectedPages.length === 0}
            onClick={() => void rotateActivePages(selectedPages, -90)}
            className="inline-flex items-center gap-1 px-2.5 py-1 rounded border border-slate-300 bg-white hover:bg-slate-50 disabled:opacity-45"
          >
            <RotateCcw className="w-3.5 h-3.5" />
            {TR.pagesDialogs.organizer.rotateLeft}
          </button>
          <button
            type="button"
            disabled={selectedPages.length === 0}
            onClick={() => void rotateActivePages(selectedPages, 90)}
            className="inline-flex items-center gap-1 px-2.5 py-1 rounded border border-slate-300 bg-white hover:bg-slate-50 disabled:opacity-45"
          >
            <RotateCw className="w-3.5 h-3.5" />
            {TR.pagesDialogs.organizer.rotateRight}
          </button>
          <button
            type="button"
            disabled={selectedPages.length === 0}
            onClick={() => void rotateActivePages(selectedPages, 180)}
            className="px-2.5 py-1 rounded border border-slate-300 bg-white hover:bg-slate-50 disabled:opacity-45"
          >
            {TR.pagesDialogs.organizer.rotate180}
          </button>
          <button
            type="button"
            disabled={selectedPages.length === 0}
            onClick={() => void duplicateActivePages(selectedPages)}
            className="inline-flex items-center gap-1 px-2.5 py-1 rounded border border-slate-300 bg-white hover:bg-slate-50 disabled:opacity-45"
          >
            <CopyPlus className="w-3.5 h-3.5" />
            {TR.pagesDialogs.organizer.duplicate}
          </button>
          <button
            type="button"
            disabled={selectedPages.length === 0 || selectedPages.length >= pageCount}
            onClick={() => void deleteActivePages(selectedPages)}
            className="inline-flex items-center gap-1 px-2.5 py-1 rounded border border-red-200 bg-white text-red-700 hover:bg-red-50 disabled:opacity-45"
          >
            <Trash2 className="w-3.5 h-3.5" />
            {TR.pagesDialogs.organizer.deleteSelected}
          </button>

          <div className="w-px h-5 bg-slate-300 mx-1" />

          <button
            type="button"
            disabled={selectedPages.length === 0}
            onClick={() =>
              void extractPagesToNewTab([...selectedPages].sort((a, b) => a - b))
            }
            className="inline-flex items-center gap-1 px-2.5 py-1 rounded border border-blue-300 bg-blue-50 text-blue-800 hover:bg-blue-100 disabled:opacity-45"
          >
            <FileOutput className="w-3.5 h-3.5" />
            {TR.pagesDialogs.organizer.extractNewTab}
          </button>
          <button
            type="button"
            disabled={selectedPages.length === 0}
            onClick={() => void handleExtractFile()}
            className="px-2.5 py-1 rounded border border-slate-300 bg-white hover:bg-slate-50 disabled:opacity-45"
          >
            {TR.pagesDialogs.organizer.extractToFile}
          </button>
          <button
            type="button"
            onClick={() => setInsertBlankDialogOpen(true)}
            className="inline-flex items-center gap-1 px-2.5 py-1 rounded border border-slate-300 bg-white hover:bg-slate-50"
          >
            <FilePlus className="w-3.5 h-3.5" />
            {TR.pagesDialogs.organizer.insertBlankAfter}
          </button>
          <button
            type="button"
            onClick={() => openReplacePagesDialog(selectedPages[0] ?? 1)}
            className="inline-flex items-center gap-1 px-2.5 py-1 rounded border border-slate-300 bg-white hover:bg-slate-50"
          >
            <RefreshCw className="w-3.5 h-3.5" />
            {TR.pagesDialogs.organizer.replaceSelected}
          </button>

          {isReordered && (
            <button
              type="button"
              onClick={() => void reorderActivePages(pageOrder)}
              className="ml-auto inline-flex items-center gap-1 px-3 py-1 rounded bg-emerald-700 text-white font-semibold hover:bg-emerald-800"
            >
              <Check className="w-3.5 h-3.5" />
              {TR.pagesDialogs.organizer.applyOrderBtn}
            </button>
          )}
        </div>

        <div className="px-4 py-1.5 bg-slate-50 border-b border-slate-200 flex items-center justify-between text-[11px] text-slate-600">
          <span>{TR.pagesDialogs.organizer.hint}</span>
          <span>
            {selectedPages.length} {TR.pagesDialogs.organizer.selectedCount}
          </span>
        </div>

        {/* Sayfa Küçük Resim Izgarası */}
        <div className="flex-1 overflow-y-auto p-4 bg-slate-200/70">
          <div className="grid grid-cols-2 sm:grid-cols-4 md:grid-cols-5 lg:grid-cols-6 gap-4">
            {pageOrder.map((origPage, idx) => {
              const isSelected = selectedPages.includes(origPage);
              const geom = activeTab.summary.pages[origPage - 1];
              const thumbSrc = thumbs[origPage];
              return (
                <div
                  key={`${origPage}-${idx}`}
                  draggable
                  onDragStart={() => setDragIndex(idx)}
                  onDragOver={(e) => e.preventDefault()}
                  onDrop={() => {
                    if (dragIndex !== null && dragIndex !== idx) {
                      setPageOrder((prev) => reorderArray(prev, dragIndex, idx));
                    }
                    setDragIndex(null);
                  }}
                  onClick={(e) => toggleSelect(origPage, e.shiftKey || e.ctrlKey || e.metaKey)}
                  className={`flex flex-col items-center p-2 rounded-lg border bg-white cursor-pointer transition-all select-none ${
                    isSelected
                      ? 'border-blue-600 ring-2 ring-blue-300 shadow-md'
                      : 'border-slate-300 hover:border-slate-400 shadow-xs'
                  }`}
                >
                  <div className="w-full h-36 bg-slate-100 border border-slate-200 rounded flex items-center justify-center overflow-hidden mb-1.5">
                    {thumbSrc ? (
                      <img
                        src={thumbSrc}
                        alt={`${TR.pagesDialogs.common.pageLabel} ${origPage}`}
                        draggable={false}
                        className="max-w-full max-h-full object-contain"
                      />
                    ) : (
                      <span className="text-slate-400 font-semibold">
                        S.{origPage}
                      </span>
                    )}
                  </div>
                  <div className="w-full flex items-center justify-between text-[11px]">
                    <span className="font-bold text-slate-800">
                      #{idx + 1} {origPage !== idx + 1 ? `(Eski ${origPage})` : ''}
                    </span>
                    <span className="text-slate-500">
                      {geom ? `${geom.rotation}°` : ''}
                    </span>
                  </div>
                </div>
              );
            })}
          </div>
        </div>

        <div className="px-4 py-2.5 bg-slate-50 border-t border-slate-200 flex justify-end">
          <button
            type="button"
            onClick={() => setOrganizerModalOpen(false)}
            className="px-3 py-1.5 rounded border border-slate-300 text-slate-700 hover:bg-slate-100"
          >
            {TR.pagesDialogs.common.close}
          </button>
        </div>
      </div>
    </div>
  );
};
