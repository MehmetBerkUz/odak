import React, { useEffect, useState } from 'react';
import { FolderOpen, Scissors, X } from 'lucide-react';
import { TR } from '../../i18n/tr';
import { pickOutputFolder } from '../../lib/ipc';
import { useWorkspaceStore } from '../../state/workspaceStore';
import type { SplitMode, SplitReport } from '../../types/pdf';

export const SplitDocumentDialog: React.FC = () => {
  const {
    splitDialogOpen,
    setSplitDialogOpen,
    activeDocId,
    tabs,
    splitActiveDocument,
  } = useWorkspaceStore();

  const activeTab = activeDocId ? tabs[activeDocId] : undefined;
  const pageCount = activeTab?.summary.page_count ?? 1;

  const [outputDir, setOutputDir] = useState('');
  const [prefix, setPrefix] = useState('bolunen_belge');
  const [modeKind, setModeKind] = useState<'pages' | 'size' | 'bookmarks' | 'ranges'>('pages');
  const [pagesPerFile, setPagesPerFile] = useState(5);
  const [maxMb, setMaxMb] = useState(5);
  const [rangesText, setRangesText] = useState(`1-${Math.min(2, pageCount)}`);
  const [report, setReport] = useState<SplitReport | null>(null);

  useEffect(() => {
    if (!splitDialogOpen) return;
    setRangesText(`1-${Math.min(2, pageCount)}`);
    setReport(null);
  }, [splitDialogOpen, activeDocId, pageCount]);

  if (!splitDialogOpen || !activeTab) return null;

  const handlePickFolder = async () => {
    const dir = await pickOutputFolder();
    if (dir) setOutputDir(dir);
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!outputDir.trim()) return;
    let mode: SplitMode;
    if (modeKind === 'pages') {
      mode = { PagesPerFile: { pages_per_file: Math.max(1, pagesPerFile) } };
    } else if (modeKind === 'size') {
      mode = { MaxBytes: { max_bytes: Math.max(1024, Math.round(maxMb * 1024 * 1024)) } };
    } else if (modeKind === 'bookmarks') {
      mode = 'ByTopLevelBookmarks';
    } else {
      const ranges = rangesText
        .split(/[\n;]+/)
        .map((s) => s.trim())
        .filter(Boolean);
      mode = { CustomRanges: { ranges } };
    }
    const res = await splitActiveDocument(outputDir.trim(), prefix.trim() || 'belge', mode);
    if (res) setReport(res);
  };

  return (
    <div className="fixed inset-0 z-50 bg-slate-900/45 flex items-center justify-center p-4">
      <form
        onSubmit={handleSubmit}
        className="w-full max-w-xl bg-white rounded-lg border border-slate-300 shadow-xl overflow-hidden text-xs"
      >
        <div className="flex items-center justify-between px-4 py-3 bg-slate-50 border-b border-slate-200">
          <div className="flex items-center gap-2 font-bold text-slate-900 text-sm">
            <Scissors className="w-4 h-4 text-emerald-700" />
            <span>{TR.pagesDialogs.split.title}</span>
          </div>
          <button
            type="button"
            onClick={() => {
              setReport(null);
              setSplitDialogOpen(false);
            }}
            className="p-1 rounded hover:bg-slate-200 text-slate-600"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 space-y-3 max-h-[75vh] overflow-y-auto">
          <div>
            <label className="block font-medium text-slate-700 mb-1">
              {TR.pagesDialogs.split.outputFolder}
            </label>
            <div className="flex items-center gap-2">
              <input
                type="text"
                required
                value={outputDir}
                onChange={(e) => setOutputDir(e.target.value)}
                className="flex-1 px-2.5 py-1.5 border border-slate-300 rounded"
              />
              <button
                type="button"
                onClick={() => void handlePickFolder()}
                className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded border border-slate-300 bg-slate-50 hover:bg-slate-100"
              >
                <FolderOpen className="w-3.5 h-3.5" />
                {TR.pagesDialogs.split.pickFolder}
              </button>
            </div>
          </div>

          <div>
            <label className="block font-medium text-slate-700 mb-1">
              {TR.pagesDialogs.split.prefix}
            </label>
            <input
              type="text"
              value={prefix}
              onChange={(e) => setPrefix(e.target.value)}
              className="w-full px-2.5 py-1.5 border border-slate-300 rounded"
            />
          </div>

          <div className="space-y-2 border-t border-slate-200 pt-2">
            <span className="block font-medium text-slate-700">
              {TR.pagesDialogs.split.modeLabel}
            </span>
            <div className="grid grid-cols-2 gap-2">
              {(
                [
                  ['pages', TR.pagesDialogs.split.modePages],
                  ['size', TR.pagesDialogs.split.modeSize],
                  ['bookmarks', TR.pagesDialogs.split.modeBookmarks],
                  ['ranges', TR.pagesDialogs.split.modeRanges],
                ] as const
              ).map(([k, lbl]) => (
                <label key={k} className="inline-flex items-center gap-1.5 cursor-pointer">
                  <input
                    type="radio"
                    name="split-mode"
                    checked={modeKind === k}
                    onChange={() => setModeKind(k)}
                  />
                  <span>{lbl}</span>
                </label>
              ))}
            </div>
          </div>

          {modeKind === 'pages' && (
            <div>
              <label className="block font-medium text-slate-700 mb-1">
                {TR.pagesDialogs.split.pagesPerFile} (Toplam {pageCount})
              </label>
              <input
                type="number"
                min={1}
                max={pageCount}
                value={pagesPerFile}
                onChange={(e) => setPagesPerFile(Number(e.target.value))}
                className="w-32 px-2.5 py-1.5 border border-slate-300 rounded"
              />
            </div>
          )}

          {modeKind === 'size' && (
            <div>
              <label className="block font-medium text-slate-700 mb-1">
                {TR.pagesDialogs.split.maxMb}
              </label>
              <input
                type="number"
                min={0.1}
                step={0.5}
                value={maxMb}
                onChange={(e) => setMaxMb(Number(e.target.value))}
                className="w-32 px-2.5 py-1.5 border border-slate-300 rounded"
              />
            </div>
          )}

          {modeKind === 'ranges' && (
            <div>
              <label className="block font-medium text-slate-700 mb-1">
                {TR.pagesDialogs.split.customRangesLabel}
              </label>
              <textarea
                rows={3}
                value={rangesText}
                onChange={(e) => setRangesText(e.target.value)}
                placeholder={TR.pagesDialogs.split.customRangesPlaceholder}
                className="w-full px-2.5 py-1.5 border border-slate-300 rounded font-mono"
              />
            </div>
          )}

          {report && (
            <div className="border border-emerald-200 bg-emerald-50/70 rounded p-2.5 space-y-1.5">
              <div className="font-semibold text-emerald-900">
                {TR.pagesDialogs.split.resultTitle} ({report.files.length})
              </div>
              <div className="max-h-36 overflow-y-auto space-y-1 text-[11px]">
                {report.files.map((f, i) => (
                  <div
                    key={i}
                    className="flex items-center justify-between bg-white px-2 py-1 rounded border border-emerald-100"
                  >
                    <span className="truncate font-medium text-slate-800" title={f.path}>
                      {f.path.split(/[\\/]/).pop()}
                    </span>
                    <span className="text-slate-600 whitespace-nowrap ml-2">
                      S.{f.start_page}-{f.end_page} ({(f.bytes_written / 1024).toFixed(1)} KB)
                    </span>
                  </div>
                ))}
              </div>
            </div>
          )}
        </div>

        <div className="px-4 py-3 bg-slate-50 border-t border-slate-200 flex justify-end gap-2">
          <button
            type="button"
            onClick={() => {
              setReport(null);
              setSplitDialogOpen(false);
            }}
            className="px-3 py-1.5 rounded border border-slate-300 text-slate-700 hover:bg-slate-100"
          >
            {TR.pagesDialogs.common.close}
          </button>
          <button
            type="submit"
            disabled={!outputDir.trim()}
            className="px-3 py-1.5 rounded bg-emerald-700 text-white font-semibold hover:bg-emerald-800 disabled:opacity-45"
          >
            {TR.pagesDialogs.split.splitBtn}
          </button>
        </div>
      </form>
    </div>
  );
};
