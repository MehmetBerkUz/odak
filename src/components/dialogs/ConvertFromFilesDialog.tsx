import React, { useEffect, useState } from 'react';
import {
  ArrowDown,
  ArrowUp,
  CheckCircle2,
  FilePlus2,
  Loader2,
  Plus,
  Trash2,
  X,
} from 'lucide-react';
import { TR } from '../../i18n/tr';
import {
  classifyConvertibleExtension,
  convertibleKindLabelTr,
} from '../../lib/convertHelpers';
import { pickConvertToPdfFiles, pickSavePdfPath } from '../../lib/ipc';
import { reorderArray } from '../../lib/pageHelpers';
import { useWorkspaceStore } from '../../state/workspaceStore';
import type { ConvertEnginePreference, PdfPageFitMode } from '../../types/pdf';

function baseName(p: string): string {
  const parts = p.split(/[\\/]/);
  return parts[parts.length - 1] || p;
}

export const ConvertFromFilesDialog: React.FC = () => {
  const {
    fromFilesDialogOpen,
    setFromFilesDialogOpen,
    convertBusy,
    localOfficeCaps,
    refreshConvertCapabilities,
    convertLocalFilesToPdf,
  } = useWorkspaceStore();

  const [paths, setPaths] = useState<string[]>([]);
  const [fitMode, setFitMode] = useState<PdfPageFitMode>('FitA4AutoOrient');
  const [dpi, setDpi] = useState(150);
  const [addBookmarks, setAddBookmarks] = useState(true);
  const [enginePref, setEnginePref] = useState<ConvertEnginePreference>('NativeStandalone');

  useEffect(() => {
    if (fromFilesDialogOpen) {
      void refreshConvertCapabilities();
    }
  }, [fromFilesDialogOpen, refreshConvertCapabilities]);

  if (!fromFilesDialogOpen) return null;

  const hasOfficeDetected = Boolean(
    localOfficeCaps?.libreoffice_path || localOfficeCaps?.ms_office_available,
  );

  const handleAddFiles = async () => {
    const picked = await pickConvertToPdfFiles();
    if (picked.length > 0) {
      setPaths((prev) => [...prev, ...picked]);
    }
  };

  const handleConvert = async (saveAlso: boolean) => {
    if (paths.length === 0) return;
    let outPath: string | null = null;
    if (saveAlso) {
      const stem = baseName(paths[0]).replace(/\.[^.]+$/, '') || 'donusturulen';
      outPath = await pickSavePdfPath(`${stem}.pdf`);
      if (!outPath) return;
    }
    await convertLocalFilesToPdf(
      paths,
      {
        fit_mode: fitMode,
        dpi,
        margin_pt: 24,
        add_bookmarks: addBookmarks,
        engine_preference: enginePref,
      },
      outPath,
      true,
    );
  };

  return (
    <div className="fixed inset-0 z-50 bg-slate-900/45 flex items-center justify-center p-4">
      <div className="w-full max-w-2xl bg-white rounded-lg border border-slate-300 shadow-xl overflow-hidden text-xs">
        <div className="flex items-center justify-between px-4 py-3 bg-slate-50 border-b border-slate-200">
          <div className="flex items-center gap-2 font-bold text-slate-900 text-sm">
            <FilePlus2 className="w-4 h-4 text-purple-700" />
            <span>{TR.convertDialogs.fromFilesTitle}</span>
          </div>
          <button
            type="button"
            onClick={() => setFromFilesDialogOpen(false)}
            className="p-1 rounded hover:bg-slate-200 text-slate-600"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 space-y-3 max-h-[75vh] overflow-y-auto">
          <p className="text-slate-600">{TR.convertDialogs.fromFilesSubtitle}</p>

          <div className="flex items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={() => void handleAddFiles()}
                className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded bg-purple-700 text-white font-semibold hover:bg-purple-800"
              >
                <Plus className="w-3.5 h-3.5" />
                <span>{TR.convertDialogs.addLocalFilesBtn}</span>
              </button>
              {paths.length > 0 && (
                <button
                  type="button"
                  onClick={() => setPaths([])}
                  className="px-2.5 py-1.5 rounded border border-slate-300 text-slate-600 hover:bg-slate-100"
                >
                  {TR.convertDialogs.clearListBtn}
                </button>
              )}
            </div>
            <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full border border-emerald-300 bg-emerald-50 text-emerald-800 text-[11px] font-medium">
              <CheckCircle2 className="w-3 h-3" />
              {hasOfficeDetected
                ? TR.convertDialogs.localOfficeDetected
                : TR.convertDialogs.localOfficeNotFound}
            </span>
          </div>

          <div className="border border-slate-200 rounded max-h-52 overflow-y-auto divide-y divide-slate-200 bg-slate-50">
            {paths.length === 0 ? (
              <div className="p-6 text-center text-slate-500">
                {TR.convertDialogs.emptyFileList}
              </div>
            ) : (
              paths.map((p, idx) => {
                const kind = classifyConvertibleExtension(p);
                return (
                  <div key={`${p}-${idx}`} className="p-2 bg-white flex items-center gap-2">
                    <span className="w-6 text-center font-semibold text-slate-500">{idx + 1}.</span>
                    <span className="px-1.5 py-0.5 rounded bg-purple-50 text-purple-800 border border-purple-200 text-[10px] font-semibold">
                      {convertibleKindLabelTr(kind)}
                    </span>
                    <span className="flex-1 truncate font-medium text-slate-800" title={p}>
                      {baseName(p)}
                    </span>
                    <button
                      type="button"
                      disabled={idx === 0}
                      onClick={() => setPaths((prev) => reorderArray(prev, idx, idx - 1))}
                      className="p-1 rounded hover:bg-slate-100 disabled:opacity-30"
                      title={TR.pagesDialogs.merge.moveUp}
                    >
                      <ArrowUp className="w-3.5 h-3.5" />
                    </button>
                    <button
                      type="button"
                      disabled={idx === paths.length - 1}
                      onClick={() => setPaths((prev) => reorderArray(prev, idx, idx + 1))}
                      className="p-1 rounded hover:bg-slate-100 disabled:opacity-30"
                      title={TR.pagesDialogs.merge.moveDown}
                    >
                      <ArrowDown className="w-3.5 h-3.5" />
                    </button>
                    <button
                      type="button"
                      onClick={() => setPaths((prev) => prev.filter((_, i) => i !== idx))}
                      className="p-1 rounded text-rose-600 hover:bg-rose-50"
                      title={TR.pagesDialogs.common.remove}
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                    </button>
                  </div>
                );
              })
            )}
          </div>

          <div className="grid grid-cols-2 gap-3 p-3 rounded border border-slate-200 bg-slate-50">
            <label className="space-y-1">
              <span className="font-semibold text-slate-800 block">
                {TR.convertDialogs.fitModeLabel}
              </span>
              <select
                value={fitMode}
                onChange={(e) => setFitMode(e.target.value as PdfPageFitMode)}
                className="w-full border border-slate-300 rounded px-2 py-1 bg-white"
              >
                <option value="FitA4AutoOrient">{TR.convertDialogs.fitA4Auto}</option>
                <option value="FitA4Portrait">{TR.convertDialogs.fitA4Portrait}</option>
                <option value="FitLetter">{TR.convertDialogs.fitLetter}</option>
                <option value="MatchImageNative">{TR.convertDialogs.fitNative}</option>
              </select>
            </label>
            <label className="space-y-1">
              <span className="font-semibold text-slate-800 block">
                {TR.convertDialogs.imgDpiLabel}
              </span>
              <select
                value={dpi}
                onChange={(e) => setDpi(Number(e.target.value))}
                className="w-full border border-slate-300 rounded px-2 py-1 bg-white"
              >
                <option value={96}>96 DPI</option>
                <option value={150}>150 DPI</option>
                <option value={300}>300 DPI</option>
              </select>
            </label>
            <label className="col-span-2 space-y-1">
              <span className="font-semibold text-slate-800 block">
                {TR.convertDialogs.enginePrefLabel}
              </span>
              <select
                value={enginePref}
                onChange={(e) => setEnginePref(e.target.value as ConvertEnginePreference)}
                className="w-full border border-slate-300 rounded px-2 py-1 bg-white"
              >
                <option value="NativeStandalone">{TR.convertDialogs.engineNative}</option>
                <option value="LocalOfficeIfAvailable">{TR.convertDialogs.engineLocalOffice}</option>
              </select>
            </label>
            <label className="col-span-2 flex items-center gap-2 cursor-pointer pt-1">
              <input
                type="checkbox"
                checked={addBookmarks}
                onChange={(e) => setAddBookmarks(e.target.checked)}
              />
              <span>{TR.convertDialogs.addBookmarksOpt}</span>
            </label>
          </div>
        </div>

        <div className="flex items-center justify-end gap-2 px-4 py-3 bg-slate-50 border-t border-slate-200">
          <button
            type="button"
            onClick={() => setFromFilesDialogOpen(false)}
            className="px-3 py-1.5 rounded border border-slate-300 text-slate-700 hover:bg-slate-100"
          >
            {TR.pagesDialogs.common.cancel}
          </button>
          <button
            type="button"
            disabled={convertBusy || paths.length === 0}
            onClick={() => void handleConvert(true)}
            className="px-3 py-1.5 rounded border border-purple-700 text-purple-800 font-semibold hover:bg-purple-50 disabled:opacity-50"
          >
            {TR.convertDialogs.convertSaveAndOpenBtn}
          </button>
          <button
            type="button"
            disabled={convertBusy || paths.length === 0}
            onClick={() => void handleConvert(false)}
            className="inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded bg-purple-700 text-white font-semibold hover:bg-purple-800 disabled:opacity-50"
          >
            {convertBusy && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
            <span>
              {convertBusy
                ? TR.convertDialogs.busyConverting
                : TR.convertDialogs.convertAndOpenBtn}
            </span>
          </button>
        </div>
      </div>
    </div>
  );
};
