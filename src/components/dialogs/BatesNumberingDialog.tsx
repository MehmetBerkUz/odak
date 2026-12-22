import React, { useEffect, useState } from 'react';
import {
  ArrowDown,
  ArrowUp,
  FolderOpen,
  Hash,
  Plus,
  Trash2,
  X,
} from 'lucide-react';
import { TR } from '../../i18n/tr';
import { pickMultiPdfFiles, pickOutputFolder } from '../../lib/ipc';
import { formatBatesPreview, reorderArray } from '../../lib/pageHelpers';
import { useWorkspaceStore } from '../../state/workspaceStore';
import type {
  BatesBatchReport,
  BatesConfig,
  BatesPosition,
  PageRangeFilter,
} from '../../types/pdf';

function hexToRgb(hex: string): [number, number, number] {
  const clean = hex.replace('#', '');
  if (clean.length !== 6) return [0.12, 0.16, 0.24];
  return [
    Number.parseInt(clean.slice(0, 2), 16) / 255,
    Number.parseInt(clean.slice(2, 4), 16) / 255,
    Number.parseInt(clean.slice(4, 6), 16) / 255,
  ];
}

export const BatesNumberingDialog: React.FC = () => {
  const {
    batesDialogOpen,
    setBatesDialogOpen,
    activeDocId,
    tabs,
    availableFonts,
    applyBatesActive,
    removeBatesActive,
    applyBatesToFiles,
  } = useWorkspaceStore();

  const activeTab = activeDocId ? tabs[activeDocId] : undefined;
  const pageCount = activeTab?.summary.page_count ?? 1;

  const [mode, setMode] = useState<'single' | 'multi'>(activeTab ? 'single' : 'multi');
  const [prefix, setPrefix] = useState('DOSYA-');
  const [suffix, setSuffix] = useState('');
  const [digits, setDigits] = useState(6);
  const [startNumber, setStartNumber] = useState(1);
  const [position, setPosition] = useState<BatesPosition>('BottomRight');
  const [fontFamily, setFontFamily] = useState('Liberation Sans');
  const [fontSize, setFontSize] = useState(10);
  const [colorHex, setColorHex] = useState('#1e293b');
  const [marginX, setMarginX] = useState(36);
  const [marginY, setMarginY] = useState(24);
  const [rangeMode, setRangeMode] = useState<'all' | 'odd' | 'even' | 'custom'>('all');
  const [rangeStart, setRangeStart] = useState(1);
  const [rangeEnd, setRangeEnd] = useState(pageCount);

  // Çoklu dosya Bates durumu
  const [batchPaths, setBatchPaths] = useState<string[]>([]);
  const [batchOutputDir, setBatchOutputDir] = useState('');
  const [batchReport, setBatchReport] = useState<BatesBatchReport | null>(null);

  useEffect(() => {
    if (!batesDialogOpen) return;
    setMode(activeDocId ? 'single' : 'multi');
    setRangeStart(1);
    setRangeEnd(pageCount);
    setBatchReport(null);
  }, [batesDialogOpen, activeDocId, pageCount]);

  if (!batesDialogOpen) return null;

  const effectiveMode = !activeTab ? 'multi' : mode;

  const buildConfig = (): BatesConfig => {
    let page_range: PageRangeFilter = 'All';
    if (rangeMode === 'even') page_range = 'Even';
    else if (rangeMode === 'odd') page_range = 'Odd';
    else if (rangeMode === 'custom') {
      const s = Math.max(1, Math.min(pageCount, rangeStart));
      const e = Math.max(s, Math.min(pageCount, rangeEnd));
      page_range = { Range: { start: s, end: e } };
    }

    return {
      prefix,
      suffix,
      digits: Math.max(1, Math.min(12, digits)),
      start_number: Math.max(0, startNumber),
      position,
      font_family: fontFamily,
      font_size: Math.max(6, Math.min(36, fontSize)),
      color_rgb: hexToRgb(colorHex),
      margin_x_pt: marginX,
      margin_y_pt: marginY,
      page_range,
    };
  };

  const handlePickBatchPdfs = async () => {
    const picked = await pickMultiPdfFiles();
    if (picked.length > 0) {
      setBatchPaths((prev) => [...prev, ...picked]);
    }
  };

  const handlePickOutputDir = async () => {
    const dir = await pickOutputFolder();
    if (dir) setBatchOutputDir(dir);
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const cfg = buildConfig();
    if (effectiveMode === 'single') {
      await applyBatesActive(cfg);
    } else {
      if (batchPaths.length === 0 || !batchOutputDir.trim()) return;
      const rep = await applyBatesToFiles(batchPaths, batchOutputDir.trim(), cfg);
      if (rep) setBatchReport(rep);
    }
  };

  return (
    <div className="fixed inset-0 z-50 bg-slate-900/45 flex items-center justify-center p-4">
      <form
        onSubmit={handleSubmit}
        className="w-full max-w-2xl bg-white rounded-lg border border-slate-300 shadow-xl overflow-hidden text-xs"
      >
        <div className="flex items-center justify-between px-4 py-3 bg-slate-50 border-b border-slate-200">
          <div className="flex items-center gap-2 font-bold text-slate-900 text-sm">
            <Hash className="w-4 h-4 text-emerald-700" />
            <span>{TR.pagesDialogs.bates.title}</span>
          </div>
          <button
            type="button"
            onClick={() => {
              setBatchReport(null);
              setBatesDialogOpen(false);
            }}
            className="p-1 rounded hover:bg-slate-200 text-slate-600"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="flex border-b border-slate-200 bg-slate-50 px-4 pt-2 gap-2">
          {activeTab && (
            <button
              type="button"
              onClick={() => setMode('single')}
              className={`px-3 py-1.5 font-medium rounded-t ${
                effectiveMode === 'single'
                  ? 'bg-white text-blue-800 border border-b-0 border-slate-200 -mb-px'
                  : 'text-slate-600 hover:text-slate-900'
              }`}
            >
              {TR.pagesDialogs.bates.singleDocMode}
            </button>
          )}
          <button
            type="button"
            onClick={() => setMode('multi')}
            className={`px-3 py-1.5 font-medium rounded-t ${
              effectiveMode === 'multi'
                ? 'bg-white text-blue-800 border border-b-0 border-slate-200 -mb-px'
                : 'text-slate-600 hover:text-slate-900'
            }`}
          >
            {TR.pagesDialogs.bates.multiDocMode}
          </button>
        </div>

        <div className="p-4 space-y-3 max-h-[75vh] overflow-y-auto">
          <div className="grid grid-cols-4 gap-3">
            <div>
              <label className="block font-medium text-slate-700 mb-1">
                {TR.pagesDialogs.bates.prefix}
              </label>
              <input
                type="text"
                value={prefix}
                onChange={(e) => setPrefix(e.target.value)}
                className="w-full px-2 py-1.5 border border-slate-300 rounded"
              />
            </div>
            <div>
              <label className="block font-medium text-slate-700 mb-1">
                {TR.pagesDialogs.bates.suffix}
              </label>
              <input
                type="text"
                value={suffix}
                onChange={(e) => setSuffix(e.target.value)}
                className="w-full px-2 py-1.5 border border-slate-300 rounded"
              />
            </div>
            <div>
              <label className="block font-medium text-slate-700 mb-1">
                {TR.pagesDialogs.bates.digits}
              </label>
              <input
                type="number"
                min={1}
                max={12}
                value={digits}
                onChange={(e) => setDigits(Number(e.target.value))}
                className="w-full px-2 py-1.5 border border-slate-300 rounded"
              />
            </div>
            <div>
              <label className="block font-medium text-slate-700 mb-1">
                {TR.pagesDialogs.bates.startNumber}
              </label>
              <input
                type="number"
                min={0}
                value={startNumber}
                onChange={(e) => setStartNumber(Number(e.target.value))}
                className="w-full px-2 py-1.5 border border-slate-300 rounded"
              />
            </div>
          </div>

          <div className="px-3 py-1.5 rounded bg-blue-50 border border-blue-200 text-blue-900 flex items-center gap-2">
            <span className="font-semibold">{TR.pagesDialogs.bates.preview}</span>
            <span className="font-mono font-bold">
              {formatBatesPreview(prefix, suffix, digits, startNumber)}
            </span>
          </div>

          <div className="grid grid-cols-4 gap-3">
            <div>
              <label className="block font-medium text-slate-700 mb-1">
                {TR.pagesDialogs.bates.position}
              </label>
              <select
                value={position}
                onChange={(e) => setPosition(e.target.value as BatesPosition)}
                className="w-full px-2 py-1.5 border border-slate-300 rounded bg-white"
              >
                <option value="TopLeft">{TR.pagesDialogs.bates.posTopLeft}</option>
                <option value="TopCenter">{TR.pagesDialogs.bates.posTopCenter}</option>
                <option value="TopRight">{TR.pagesDialogs.bates.posTopRight}</option>
                <option value="BottomLeft">{TR.pagesDialogs.bates.posBottomLeft}</option>
                <option value="BottomCenter">{TR.pagesDialogs.bates.posBottomCenter}</option>
                <option value="BottomRight">{TR.pagesDialogs.bates.posBottomRight}</option>
              </select>
            </div>
            <div>
              <label className="block font-medium text-slate-700 mb-1">
                {TR.headerFooterDialog.fontFamily}
              </label>
              <select
                value={fontFamily}
                onChange={(e) => setFontFamily(e.target.value)}
                className="w-full px-2 py-1.5 border border-slate-300 rounded bg-white"
              >
                {availableFonts.map((f) => (
                  <option key={f} value={f}>
                    {f}
                  </option>
                ))}
              </select>
            </div>
            <div>
              <label className="block font-medium text-slate-700 mb-1">
                {TR.headerFooterDialog.fontSize}
              </label>
              <input
                type="number"
                min={6}
                max={36}
                value={fontSize}
                onChange={(e) => setFontSize(Number(e.target.value))}
                className="w-full px-2 py-1.5 border border-slate-300 rounded"
              />
            </div>
            <div>
              <label className="block font-medium text-slate-700 mb-1">
                {TR.headerFooterDialog.color}
              </label>
              <input
                type="color"
                value={colorHex}
                onChange={(e) => setColorHex(e.target.value)}
                className="w-full h-8 p-0.5 border border-slate-300 rounded"
              />
            </div>
          </div>

          <div className="grid grid-cols-3 gap-3">
            <div>
              <label className="block font-medium text-slate-700 mb-1">
                {TR.pagesDialogs.bates.marginX}
              </label>
              <input
                type="number"
                min={8}
                max={180}
                value={marginX}
                onChange={(e) => setMarginX(Number(e.target.value))}
                className="w-full px-2 py-1.5 border border-slate-300 rounded"
              />
            </div>
            <div>
              <label className="block font-medium text-slate-700 mb-1">
                {TR.pagesDialogs.bates.marginY}
              </label>
              <input
                type="number"
                min={8}
                max={180}
                value={marginY}
                onChange={(e) => setMarginY(Number(e.target.value))}
                className="w-full px-2 py-1.5 border border-slate-300 rounded"
              />
            </div>
            <div>
              <label className="block font-medium text-slate-700 mb-1">
                {TR.headerFooterDialog.pageRange}
              </label>
              <select
                value={rangeMode}
                onChange={(e) =>
                  setRangeMode(e.target.value as 'all' | 'odd' | 'even' | 'custom')
                }
                className="w-full px-2 py-1.5 border border-slate-300 rounded bg-white"
              >
                <option value="all">{TR.headerFooterDialog.rangeAll}</option>
                <option value="odd">{TR.headerFooterDialog.rangeOdd}</option>
                <option value="even">{TR.headerFooterDialog.rangeEven}</option>
                {effectiveMode === 'single' && (
                  <option value="custom">{TR.headerFooterDialog.rangeCustom}</option>
                )}
              </select>
            </div>
          </div>

          {effectiveMode === 'single' && rangeMode === 'custom' && (
            <div className="flex items-center gap-2">
              <span>{TR.headerFooterDialog.rangeStart}:</span>
              <input
                type="number"
                min={1}
                max={pageCount}
                value={rangeStart}
                onChange={(e) => setRangeStart(Number(e.target.value))}
                className="w-16 px-2 py-1 border border-slate-300 rounded"
              />
              <span>{TR.headerFooterDialog.rangeEnd}:</span>
              <input
                type="number"
                min={1}
                max={pageCount}
                value={rangeEnd}
                onChange={(e) => setRangeEnd(Number(e.target.value))}
                className="w-16 px-2 py-1 border border-slate-300 rounded"
              />
            </div>
          )}

          {effectiveMode === 'multi' && (
            <div className="border-t border-slate-200 pt-3 space-y-2.5">
              <div className="flex items-center justify-between">
                <button
                  type="button"
                  onClick={() => void handlePickBatchPdfs()}
                  className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded bg-emerald-700 text-white font-semibold hover:bg-emerald-800"
                >
                  <Plus className="w-3.5 h-3.5" />
                  {TR.pagesDialogs.bates.pickBatchPdfs}
                </button>
                <span className="text-slate-600">{batchPaths.length} PDF seçili</span>
              </div>

              {batchPaths.length > 0 && (
                <div className="max-h-32 overflow-y-auto border border-slate-200 rounded divide-y divide-slate-200">
                  {batchPaths.map((p, idx) => (
                    <div
                      key={`${p}-${idx}`}
                      className="px-2 py-1 flex items-center justify-between gap-2 bg-slate-50"
                    >
                      <span className="truncate font-medium" title={p}>
                        {idx + 1}. {p.split(/[\\/]/).pop()}
                      </span>
                      <div className="flex items-center gap-1">
                        <button
                          type="button"
                          disabled={idx === 0}
                          onClick={() =>
                            setBatchPaths((prev) => reorderArray(prev, idx, idx - 1))
                          }
                          className="p-0.5 border border-slate-300 rounded bg-white disabled:opacity-40"
                        >
                          <ArrowUp className="w-3 h-3" />
                        </button>
                        <button
                          type="button"
                          disabled={idx === batchPaths.length - 1}
                          onClick={() =>
                            setBatchPaths((prev) => reorderArray(prev, idx, idx + 1))
                          }
                          className="p-0.5 border border-slate-300 rounded bg-white disabled:opacity-40"
                        >
                          <ArrowDown className="w-3 h-3" />
                        </button>
                        <button
                          type="button"
                          onClick={() =>
                            setBatchPaths((prev) => prev.filter((_, j) => j !== idx))
                          }
                          className="p-0.5 border border-red-200 rounded text-red-700 bg-white"
                        >
                          <Trash2 className="w-3 h-3" />
                        </button>
                      </div>
                    </div>
                  ))}
                </div>
              )}

              <div className="flex items-center gap-2">
                <span className="font-medium text-slate-700 whitespace-nowrap">
                  {TR.pagesDialogs.bates.outputDir}:
                </span>
                <input
                  type="text"
                  value={batchOutputDir}
                  onChange={(e) => setBatchOutputDir(e.target.value)}
                  className="flex-1 px-2 py-1.5 border border-slate-300 rounded"
                />
                <button
                  type="button"
                  onClick={() => void handlePickOutputDir()}
                  className="inline-flex items-center gap-1 px-2.5 py-1.5 rounded border border-slate-300 bg-slate-50 hover:bg-slate-100"
                >
                  <FolderOpen className="w-3.5 h-3.5" />
                  {TR.pagesDialogs.bates.pickOutputDir}
                </button>
              </div>

              {batchReport && (
                <div className="p-2.5 rounded bg-emerald-50 border border-emerald-200 text-emerald-900 space-y-1 text-[11px]">
                  <div className="font-semibold">
                    Tamamlandı: {batchReport.total_pages_stamped} sayfa numaralandırıldı (Sonraki
                    No: {batchReport.next_number})
                  </div>
                  {batchReport.files.map((f, i) => (
                    <div key={i} className="truncate">
                      {f.output_path.split(/[\\/]/).pop()}: {f.first_label ?? '-'} →{' '}
                      {f.last_label ?? '-'}
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}
        </div>

        <div className="px-4 py-3 bg-slate-50 border-t border-slate-200 flex items-center justify-between gap-2">
          {effectiveMode === 'single' ? (
            <button
              type="button"
              onClick={() => void removeBatesActive()}
              className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded border border-red-200 text-red-700 hover:bg-red-50"
            >
              <Trash2 className="w-3.5 h-3.5" />
              {TR.pagesDialogs.bates.removeBatesBtn}
            </button>
          ) : (
            <span />
          )}
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => {
                setBatchReport(null);
                setBatesDialogOpen(false);
              }}
              className="px-3 py-1.5 rounded border border-slate-300 text-slate-700 hover:bg-slate-100"
            >
              {TR.pagesDialogs.common.close}
            </button>
            <button
              type="submit"
              disabled={
                effectiveMode === 'multi' &&
                (batchPaths.length === 0 || !batchOutputDir.trim())
              }
              className="px-3 py-1.5 rounded bg-blue-700 text-white font-semibold hover:bg-blue-800 disabled:opacity-45"
            >
              {effectiveMode === 'single'
                ? TR.pagesDialogs.bates.applySingleBtn
                : TR.pagesDialogs.bates.applyBatchBtn}
            </button>
          </div>
        </div>
      </form>
    </div>
  );
};
