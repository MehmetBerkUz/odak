import React, { useEffect, useState } from 'react';
import { FolderOpen, X } from 'lucide-react';
import { TR } from '../../i18n/tr';
import { pickLocalFilePath } from '../../lib/ipc';
import { useWorkspaceStore } from '../../state/workspaceStore';
import type { HyperlinkTarget } from '../../types/pdf';

export const HyperlinkDialog: React.FC = () => {
  const {
    hyperlinkDialogOpen,
    closeHyperlinkDialog,
    pendingHyperlinkRect,
    tabs,
    activeDocId,
    addHyperlink,
  } = useWorkspaceStore();

  const activeTab = activeDocId ? tabs[activeDocId] : undefined;
  const pageCount = activeTab?.summary.page_count ?? 1;
  const currentPage = activeTab?.primaryPage ?? 1;

  const [kind, setKind] = useState<'internal' | 'external' | 'local'>('internal');
  const [targetPage, setTargetPage] = useState<number>(1);
  const [useTopOffset, setUseTopOffset] = useState<boolean>(false);
  const [topPt, setTopPt] = useState<number>(720);
  const [urlText, setUrlText] = useState<string>('https://');
  const [localPath, setLocalPath] = useState<string>('');
  const [showBorder, setShowBorder] = useState<boolean>(true);

  useEffect(() => {
    if (!hyperlinkDialogOpen) return;
    setTargetPage((prev) => Math.max(1, Math.min(pageCount, prev)));
  }, [hyperlinkDialogOpen, activeDocId, pageCount]);

  if (!hyperlinkDialogOpen || !activeTab) return null;

  const rect: [number, number, number, number] = pendingHyperlinkRect ?? [72, 680, 260, 712];

  const handlePickLocal = async () => {
    const p = await pickLocalFilePath();
    if (p) setLocalPath(p);
  };

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    let target: HyperlinkTarget;
    if (kind === 'internal') {
      target = {
        InternalPage: {
          page_number: Math.max(1, Math.min(pageCount, targetPage)),
          top_pt: useTopOffset ? topPt : null,
        },
      };
    } else if (kind === 'external') {
      target = { ExternalUrl: { url: urlText.trim() } };
    } else {
      target = { LocalFile: { path: localPath.trim() } };
    }
    void addHyperlink(
      currentPage,
      rect,
      target,
      showBorder ? [0.15, 0.39, 0.92] : null,
    );
  };

  return (
    <div className="fixed inset-0 z-50 bg-slate-900/45 flex items-center justify-center p-4">
      <form
        onSubmit={handleSubmit}
        className="w-full max-w-md bg-white rounded-lg border border-slate-300 shadow-xl overflow-hidden text-xs"
      >
        <div className="flex items-center justify-between px-4 py-3 bg-slate-50 border-b border-slate-200">
          <h2 className="text-sm font-bold text-slate-900">{TR.hyperlinkDialog.title}</h2>
          <button
            type="button"
            onClick={closeHyperlinkDialog}
            className="p-1 rounded hover:bg-slate-200 text-slate-600"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 space-y-3">
          <div className="text-[11px] text-slate-500">
            {TR.hyperlinkDialog.rectInfo} [
            {rect.map((v) => v.toFixed(1)).join(', ')}]
          </div>

          <div className="space-y-1">
            <span className="block font-medium text-slate-700">
              {TR.hyperlinkDialog.targetType}
            </span>
            <div className="flex flex-wrap gap-3 pt-1">
              <label className="inline-flex items-center gap-1.5 cursor-pointer">
                <input
                  type="radio"
                  checked={kind === 'internal'}
                  onChange={() => setKind('internal')}
                />
                <span>{TR.hyperlinkDialog.internalPage}</span>
              </label>
              <label className="inline-flex items-center gap-1.5 cursor-pointer">
                <input
                  type="radio"
                  checked={kind === 'external'}
                  onChange={() => setKind('external')}
                />
                <span>{TR.hyperlinkDialog.externalUrl}</span>
              </label>
              <label className="inline-flex items-center gap-1.5 cursor-pointer">
                <input
                  type="radio"
                  checked={kind === 'local'}
                  onChange={() => setKind('local')}
                />
                <span>{TR.hyperlinkDialog.localFile}</span>
              </label>
            </div>
          </div>

          {kind === 'internal' && (
            <div className="space-y-2">
              <div>
                <label className="block font-medium text-slate-700 mb-1">
                  {TR.hyperlinkDialog.targetPage} (1 - {pageCount})
                </label>
                <input
                  type="number"
                  min={1}
                  max={pageCount}
                  value={targetPage}
                  onChange={(e) => setTargetPage(Number(e.target.value))}
                  className="w-full px-2.5 py-1.5 border border-slate-300 rounded"
                />
              </div>
              <div className="flex items-center gap-2">
                <input
                  id="hf-use-top"
                  type="checkbox"
                  checked={useTopOffset}
                  onChange={(e) => setUseTopOffset(e.target.checked)}
                />
                <label htmlFor="hf-use-top">{TR.hyperlinkDialog.topOffset}</label>
                {useTopOffset && (
                  <input
                    type="number"
                    value={topPt}
                    onChange={(e) => setTopPt(Number(e.target.value))}
                    className="w-24 px-2 py-1 border border-slate-300 rounded"
                  />
                )}
              </div>
            </div>
          )}

          {kind === 'external' && (
            <div className="space-y-1.5">
              <label className="block font-medium text-slate-700">
                {TR.hyperlinkDialog.urlLabel}
              </label>
              <input
                type="text"
                required
                value={urlText}
                onChange={(e) => setUrlText(e.target.value)}
                placeholder="https://ornek.gov.tr/belge"
                className="w-full px-2.5 py-1.5 border border-slate-300 rounded"
              />
              <p className="text-[11px] text-slate-500 leading-snug">
                {TR.hyperlinkDialog.urlOfflineHint}
              </p>
            </div>
          )}

          {kind === 'local' && (
            <div className="space-y-1.5">
              <label className="block font-medium text-slate-700">
                {TR.hyperlinkDialog.localFilePath}
              </label>
              <div className="flex items-center gap-2">
                <input
                  type="text"
                  required
                  value={localPath}
                  onChange={(e) => setLocalPath(e.target.value)}
                  className="flex-1 px-2.5 py-1.5 border border-slate-300 rounded"
                />
                <button
                  type="button"
                  onClick={() => void handlePickLocal()}
                  className="inline-flex items-center gap-1 px-2.5 py-1.5 border border-slate-300 rounded bg-slate-50 hover:bg-slate-100"
                >
                  <FolderOpen className="w-3.5 h-3.5" />
                  {TR.hyperlinkDialog.pickLocalFile}
                </button>
              </div>
            </div>
          )}

          <label className="inline-flex items-center gap-2 pt-1 cursor-pointer">
            <input
              type="checkbox"
              checked={showBorder}
              onChange={(e) => setShowBorder(e.target.checked)}
            />
            <span>{TR.hyperlinkDialog.showBorder}</span>
          </label>
        </div>

        <div className="px-4 py-3 bg-slate-50 border-t border-slate-200 flex items-center justify-end gap-2">
          <button
            type="button"
            onClick={closeHyperlinkDialog}
            className="px-3 py-1.5 rounded border border-slate-300 text-slate-700 hover:bg-slate-100"
          >
            {TR.hyperlinkDialog.cancel}
          </button>
          <button
            type="submit"
            className="px-3 py-1.5 rounded bg-blue-700 text-white font-semibold hover:bg-blue-800"
          >
            {TR.hyperlinkDialog.apply}
          </button>
        </div>
      </form>
    </div>
  );
};
