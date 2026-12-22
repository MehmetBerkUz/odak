import React, { useEffect, useState } from 'react';
import { FolderOpen, RefreshCw, ShieldCheck, X } from 'lucide-react';
import { TR } from '../../i18n/tr';
import { pickOpenPdfPath } from '../../lib/ipc';
import { useWorkspaceStore } from '../../state/workspaceStore';

export const ReplacePagesDialog: React.FC = () => {
  const {
    replacePagesDialogOpen,
    replaceDefaultPage,
    closeReplacePagesDialog,
    activeDocId,
    tabs,
    replaceActivePages,
  } = useWorkspaceStore();

  const activeTab = activeDocId ? tabs[activeDocId] : undefined;
  const pageCount = activeTab?.summary.page_count ?? 1;
  const fallbackPage = replaceDefaultPage ?? activeTab?.primaryPage ?? 1;

  const [targetStart, setTargetStart] = useState(fallbackPage);
  const [targetEnd, setTargetEnd] = useState(fallbackPage);
  const [sourcePdfPath, setSourcePdfPath] = useState('');
  const [sourceStart, setSourceStart] = useState(1);

  useEffect(() => {
    if (replacePagesDialogOpen) {
      const p = replaceDefaultPage ?? activeTab?.primaryPage ?? 1;
      setTargetStart(p);
      setTargetEnd(p);
    }
  }, [replacePagesDialogOpen, replaceDefaultPage, activeTab?.primaryPage]);

  if (!replacePagesDialogOpen || !activeTab) return null;

  const handlePickSource = async () => {
    const p = await pickOpenPdfPath();
    if (p) setSourcePdfPath(p);
  };

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (!sourcePdfPath.trim()) return;
    void replaceActivePages(
      Math.max(1, Math.min(pageCount, targetStart)),
      Math.max(targetStart, Math.min(pageCount, targetEnd)),
      sourcePdfPath.trim(),
      Math.max(1, sourceStart),
    );
  };

  return (
    <div className="fixed inset-0 z-50 bg-slate-900/45 flex items-center justify-center p-4">
      <form
        onSubmit={handleSubmit}
        className="w-full max-w-md bg-white rounded-lg border border-slate-300 shadow-xl overflow-hidden text-xs"
      >
        <div className="flex items-center justify-between px-4 py-3 bg-slate-50 border-b border-slate-200">
          <div className="flex items-center gap-2 font-bold text-slate-900 text-sm">
            <RefreshCw className="w-4 h-4 text-emerald-700" />
            <span>{TR.pagesDialogs.replace.title}</span>
          </div>
          <button
            type="button"
            onClick={closeReplacePagesDialog}
            className="p-1 rounded hover:bg-slate-200 text-slate-600"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 space-y-3">
          <div className="flex items-start gap-2 p-2.5 rounded bg-emerald-50 border border-emerald-200 text-emerald-900">
            <ShieldCheck className="w-4 h-4 shrink-0 mt-0.5 text-emerald-700" />
            <span>{TR.pagesDialogs.replace.guaranteeBadge}</span>
          </div>

          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="block font-medium text-slate-700 mb-1">
                {TR.pagesDialogs.replace.targetStart} (1-{pageCount})
              </label>
              <input
                type="number"
                min={1}
                max={pageCount}
                value={targetStart}
                onChange={(e) => setTargetStart(Number(e.target.value))}
                className="w-full px-2.5 py-1.5 border border-slate-300 rounded"
              />
            </div>
            <div>
              <label className="block font-medium text-slate-700 mb-1">
                {TR.pagesDialogs.replace.targetEnd} (1-{pageCount})
              </label>
              <input
                type="number"
                min={targetStart}
                max={pageCount}
                value={targetEnd}
                onChange={(e) => setTargetEnd(Number(e.target.value))}
                className="w-full px-2.5 py-1.5 border border-slate-300 rounded"
              />
            </div>
          </div>

          <div>
            <label className="block font-medium text-slate-700 mb-1">
              {TR.pagesDialogs.replace.sourcePdf}
            </label>
            <div className="flex items-center gap-2">
              <input
                type="text"
                required
                value={sourcePdfPath}
                onChange={(e) => setSourcePdfPath(e.target.value)}
                className="flex-1 px-2.5 py-1.5 border border-slate-300 rounded"
              />
              <button
                type="button"
                onClick={() => void handlePickSource()}
                className="inline-flex items-center gap-1 px-2.5 py-1.5 border border-slate-300 rounded bg-slate-50 hover:bg-slate-100"
              >
                <FolderOpen className="w-3.5 h-3.5" />
                {TR.pagesDialogs.replace.pickSourcePdf}
              </button>
            </div>
          </div>

          <div>
            <label className="block font-medium text-slate-700 mb-1">
              {TR.pagesDialogs.replace.sourceStart}
            </label>
            <input
              type="number"
              min={1}
              value={sourceStart}
              onChange={(e) => setSourceStart(Number(e.target.value))}
              className="w-32 px-2.5 py-1.5 border border-slate-300 rounded"
            />
          </div>
        </div>

        <div className="px-4 py-3 bg-slate-50 border-t border-slate-200 flex justify-end gap-2">
          <button
            type="button"
            onClick={closeReplacePagesDialog}
            className="px-3 py-1.5 rounded border border-slate-300 text-slate-700 hover:bg-slate-100"
          >
            {TR.pagesDialogs.common.cancel}
          </button>
          <button
            type="submit"
            disabled={!sourcePdfPath.trim()}
            className="px-3 py-1.5 rounded bg-emerald-700 text-white font-semibold hover:bg-emerald-800 disabled:opacity-45"
          >
            {TR.pagesDialogs.replace.replaceBtn}
          </button>
        </div>
      </form>
    </div>
  );
};
