import React, { useCallback, useEffect, useState } from 'react';
import { ImagePlus, RefreshCw, ScanLine, X } from 'lucide-react';
import { TR } from '../../i18n/tr';
import { isTauriRuntime, pdfApi } from '../../lib/ipc';
import { useWorkspaceStore } from '../../state/workspaceStore';
import type { ScanColorMode, ScannerDevice } from '../../types/pdf';

export const ScanInsertDialog: React.FC = () => {
  const {
    scanDialogOpen,
    setScanDialogOpen,
    activeDocId,
    tabs,
    scanAndInsertPage,
    insertScannedImageFromDialog,
  } = useWorkspaceStore();

  const activeTab = activeDocId ? tabs[activeDocId] : undefined;
  const pageCount = activeTab?.summary.page_count ?? 1;

  const [scanners, setScanners] = useState<ScannerDevice[]>([]);
  const [loadingList, setLoadingList] = useState(false);
  const [deviceId, setDeviceId] = useState<string>('');
  const [dpi, setDpi] = useState<number>(300);
  const [colorMode, setColorMode] = useState<ScanColorMode>('Color');
  const [insertAfter, setInsertAfter] = useState<number>(activeTab?.primaryPage ?? 1);

  const loadScanners = useCallback(async () => {
    if (!isTauriRuntime()) return;
    setLoadingList(true);
    try {
      const list = await pdfApi.listLocalScanners();
      setScanners(list);
      setDeviceId(list[0]?.id ?? '');
    } catch {
      setScanners([]);
    } finally {
      setLoadingList(false);
    }
  }, []);

  useEffect(() => {
    if (scanDialogOpen && activeTab) {
      setInsertAfter(activeTab.primaryPage);
      void loadScanners();
    }
  }, [scanDialogOpen, activeTab, loadScanners]);

  if (!scanDialogOpen || !activeTab) return null;

  const safeInsertAfter = Math.max(0, Math.min(pageCount, insertAfter));

  return (
    <div className="fixed inset-0 z-50 bg-slate-900/45 flex items-center justify-center p-4">
      <div className="w-full max-w-md bg-white rounded-lg border border-slate-300 shadow-xl overflow-hidden text-xs">
        <div className="flex items-center justify-between px-4 py-3 bg-slate-50 border-b border-slate-200">
          <div className="flex items-center gap-2 font-bold text-slate-900 text-sm">
            <ScanLine className="w-4 h-4 text-emerald-700" />
            <span>{TR.pagesDialogs.scan.title}</span>
          </div>
          <button
            type="button"
            onClick={() => setScanDialogOpen(false)}
            className="p-1 rounded hover:bg-slate-200 text-slate-600"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 space-y-3">
          <div className="flex items-center justify-between">
            <label className="font-medium text-slate-700">
              {TR.pagesDialogs.scan.scannerDevice}
            </label>
            <button
              type="button"
              onClick={() => void loadScanners()}
              className="inline-flex items-center gap-1 text-[11px] text-blue-700 hover:underline"
            >
              <RefreshCw className={`w-3 h-3 ${loadingList ? 'animate-spin' : ''}`} />
              {TR.pagesDialogs.scan.refreshScanners}
            </button>
          </div>

          {scanners.length > 0 ? (
            <select
              value={deviceId}
              onChange={(e) => setDeviceId(e.target.value)}
              className="w-full px-2.5 py-1.5 border border-slate-300 rounded bg-white"
            >
              {scanners.map((sc) => (
                <option key={sc.id} value={sc.id}>
                  {sc.name} ({sc.backend})
                </option>
              ))}
            </select>
          ) : (
            <div className="p-2.5 rounded bg-amber-50 border border-amber-200 text-amber-900 leading-relaxed">
              {TR.pagesDialogs.scan.noScannerHint}
            </div>
          )}

          <div className="grid grid-cols-3 gap-2">
            <div>
              <label className="block font-medium text-slate-700 mb-1">
                {TR.pagesDialogs.scan.dpi}
              </label>
              <select
                value={dpi}
                onChange={(e) => setDpi(Number(e.target.value))}
                className="w-full px-2 py-1.5 border border-slate-300 rounded bg-white"
              >
                <option value={150}>150 DPI</option>
                <option value={200}>200 DPI</option>
                <option value={300}>300 DPI</option>
                <option value={600}>600 DPI</option>
              </select>
            </div>
            <div>
              <label className="block font-medium text-slate-700 mb-1">
                {TR.pagesDialogs.scan.colorMode}
              </label>
              <select
                value={colorMode}
                onChange={(e) => setColorMode(e.target.value as ScanColorMode)}
                className="w-full px-2 py-1.5 border border-slate-300 rounded bg-white"
              >
                <option value="Color">{TR.pagesDialogs.scan.modeColor}</option>
                <option value="Grayscale">{TR.pagesDialogs.scan.modeGrayscale}</option>
                <option value="BlackWhite">{TR.pagesDialogs.scan.modeBW}</option>
              </select>
            </div>
            <div>
              <label className="block font-medium text-slate-700 mb-1">
                {TR.pagesDialogs.scan.insertAfter}
              </label>
              <input
                type="number"
                min={0}
                max={pageCount}
                value={insertAfter}
                onChange={(e) => setInsertAfter(Number(e.target.value))}
                className="w-full px-2 py-1.5 border border-slate-300 rounded"
              />
            </div>
          </div>

          <div className="pt-2 border-t border-slate-200 flex flex-col gap-2">
            <button
              type="button"
              disabled={scanners.length === 0}
              onClick={() =>
                void scanAndInsertPage(safeInsertAfter, {
                  device_id: deviceId || null,
                  dpi,
                  color_mode: colorMode,
                  page_width_mm: null,
                  page_height_mm: null,
                })
              }
              className="inline-flex items-center justify-center gap-1.5 px-3 py-2 rounded bg-blue-700 text-white font-semibold hover:bg-blue-800 disabled:opacity-45"
            >
              <ScanLine className="w-4 h-4" />
              {TR.pagesDialogs.scan.scanNowBtn}
            </button>
            <button
              type="button"
              onClick={() => void insertScannedImageFromDialog(safeInsertAfter, dpi)}
              className="inline-flex items-center justify-center gap-1.5 px-3 py-2 rounded border border-emerald-600 text-emerald-800 font-semibold hover:bg-emerald-50"
            >
              <ImagePlus className="w-4 h-4" />
              {TR.pagesDialogs.scan.importScannedImageBtn}
            </button>
          </div>
        </div>

        <div className="px-4 py-2.5 bg-slate-50 border-t border-slate-200 flex justify-end">
          <button
            type="button"
            onClick={() => setScanDialogOpen(false)}
            className="px-3 py-1.5 rounded border border-slate-300 text-slate-700 hover:bg-slate-100"
          >
            {TR.pagesDialogs.common.close}
          </button>
        </div>
      </div>
    </div>
  );
};
