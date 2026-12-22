import React, { useEffect, useState } from 'react';
import { Crop, X } from 'lucide-react';
import { TR } from '../../i18n/tr';
import { mmToPt } from '../../lib/pageHelpers';
import { useWorkspaceStore } from '../../state/workspaceStore';
import type {
  PageOrientation,
  PageRangeFilter,
  StandardPageSize,
} from '../../types/pdf';

export const CropResizeDialog: React.FC = () => {
  const {
    cropResizeDialogOpen,
    cropResizeTab,
    openCropResizeDialog,
    closeCropResizeDialog,
    activeDocId,
    tabs,
    cropActivePages,
    resizeActivePages,
  } = useWorkspaceStore();

  const activeTab = activeDocId ? tabs[activeDocId] : undefined;
  const pageCount = activeTab?.summary.page_count ?? 1;

  // Kırpma durumu
  const [unit, setUnit] = useState<'mm' | 'pt'>('mm');
  const [topVal, setTopVal] = useState(10);
  const [bottomVal, setBottomVal] = useState(10);
  const [leftVal, setLeftVal] = useState(10);
  const [rightVal, setRightVal] = useState(10);
  const [updateMediaBox, setUpdateMediaBox] = useState(false);

  // Boyutlandırma durumu
  const [targetSizeKind, setTargetSizeKind] = useState<
    'A4' | 'A3' | 'A5' | 'Letter' | 'Legal' | 'Custom'
  >('A4');
  const [customW, setCustomW] = useState(595.28);
  const [customH, setCustomH] = useState(841.89);
  const [orientation, setOrientation] = useState<PageOrientation>('Portrait');
  const [scaleContent, setScaleContent] = useState(true);

  // Ortak aralık
  const [rangeMode, setRangeMode] = useState<'all' | 'odd' | 'even' | 'custom'>('all');
  const [rangeStart, setRangeStart] = useState(1);
  const [rangeEnd, setRangeEnd] = useState(pageCount);

  useEffect(() => {
    if (!cropResizeDialogOpen) return;
    setRangeStart(1);
    setRangeEnd(pageCount);
  }, [cropResizeDialogOpen, activeDocId, pageCount]);

  if (!cropResizeDialogOpen || !activeTab) return null;

  const toPt = (val: number) => (unit === 'mm' ? mmToPt(val) : val);

  const buildRange = (): PageRangeFilter => {
    if (rangeMode === 'even') return 'Even';
    if (rangeMode === 'odd') return 'Odd';
    if (rangeMode === 'custom') {
      const s = Math.max(1, Math.min(pageCount, rangeStart));
      const e = Math.max(s, Math.min(pageCount, rangeEnd));
      return { Range: { start: s, end: e } };
    }
    return 'All';
  };

  const submitCrop = (e: React.FormEvent) => {
    e.preventDefault();
    void cropActivePages(
      {
        Margins: {
          top_pt: Math.max(0, toPt(topVal)),
          bottom_pt: Math.max(0, toPt(bottomVal)),
          left_pt: Math.max(0, toPt(leftVal)),
          right_pt: Math.max(0, toPt(rightVal)),
        },
      },
      buildRange(),
      updateMediaBox,
    );
  };

  const submitResize = (e: React.FormEvent) => {
    e.preventDefault();
    const size: StandardPageSize =
      targetSizeKind === 'Custom'
        ? { Custom: { width_pt: Math.max(72, customW), height_pt: Math.max(72, customH) } }
        : targetSizeKind;
    void resizeActivePages(size, orientation, scaleContent, buildRange());
  };

  return (
    <div className="fixed inset-0 z-50 bg-slate-900/45 flex items-center justify-center p-4">
      <div className="w-full max-w-lg bg-white rounded-lg border border-slate-300 shadow-xl overflow-hidden text-xs">
        <div className="flex items-center justify-between px-4 py-3 bg-slate-50 border-b border-slate-200">
          <div className="flex items-center gap-2 font-bold text-slate-900 text-sm">
            <Crop className="w-4 h-4 text-emerald-700" />
            <span>{TR.pagesDialogs.cropResize.title}</span>
          </div>
          <button
            type="button"
            onClick={closeCropResizeDialog}
            className="p-1 rounded hover:bg-slate-200 text-slate-600"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="flex border-b border-slate-200 bg-slate-50 px-4 pt-2 gap-2">
          <button
            type="button"
            onClick={() => openCropResizeDialog('crop')}
            className={`px-3 py-1.5 font-medium rounded-t ${
              cropResizeTab === 'crop'
                ? 'bg-white text-blue-800 border border-b-0 border-slate-200 -mb-px'
                : 'text-slate-600 hover:text-slate-900'
            }`}
          >
            {TR.pagesDialogs.cropResize.tabCrop}
          </button>
          <button
            type="button"
            onClick={() => openCropResizeDialog('resize')}
            className={`px-3 py-1.5 font-medium rounded-t ${
              cropResizeTab === 'resize'
                ? 'bg-white text-blue-800 border border-b-0 border-slate-200 -mb-px'
                : 'text-slate-600 hover:text-slate-900'
            }`}
          >
            {TR.pagesDialogs.cropResize.tabResize}
          </button>
        </div>

        {cropResizeTab === 'crop' ? (
          <form onSubmit={submitCrop} className="p-4 space-y-3">
            <div className="flex items-center gap-3">
              <span className="font-medium text-slate-700">
                {TR.pagesDialogs.cropResize.unitLabel}:
              </span>
              <label className="inline-flex items-center gap-1 cursor-pointer">
                <input
                  type="radio"
                  checked={unit === 'mm'}
                  onChange={() => setUnit('mm')}
                />
                <span>Milimetre (mm)</span>
              </label>
              <label className="inline-flex items-center gap-1 cursor-pointer">
                <input
                  type="radio"
                  checked={unit === 'pt'}
                  onChange={() => setUnit('pt')}
                />
                <span>PDF Noktası (pt)</span>
              </label>
            </div>

            <div className="flex items-center gap-4">
              <div className="grid grid-cols-2 gap-2 flex-1">
                <div>
                  <label className="block font-medium text-slate-700 mb-1">
                    {TR.pagesDialogs.cropResize.top} ({unit})
                  </label>
                  <input
                    type="number"
                    min={0}
                    step={0.5}
                    value={topVal}
                    onChange={(e) => setTopVal(Number(e.target.value))}
                    className="w-full px-2 py-1.5 border border-slate-300 rounded"
                  />
                </div>
                <div>
                  <label className="block font-medium text-slate-700 mb-1">
                    {TR.pagesDialogs.cropResize.bottom} ({unit})
                  </label>
                  <input
                    type="number"
                    min={0}
                    step={0.5}
                    value={bottomVal}
                    onChange={(e) => setBottomVal(Number(e.target.value))}
                    className="w-full px-2 py-1.5 border border-slate-300 rounded"
                  />
                </div>
                <div>
                  <label className="block font-medium text-slate-700 mb-1">
                    {TR.pagesDialogs.cropResize.left} ({unit})
                  </label>
                  <input
                    type="number"
                    min={0}
                    step={0.5}
                    value={leftVal}
                    onChange={(e) => setLeftVal(Number(e.target.value))}
                    className="w-full px-2 py-1.5 border border-slate-300 rounded"
                  />
                </div>
                <div>
                  <label className="block font-medium text-slate-700 mb-1">
                    {TR.pagesDialogs.cropResize.right} ({unit})
                  </label>
                  <input
                    type="number"
                    min={0}
                    step={0.5}
                    value={rightVal}
                    onChange={(e) => setRightVal(Number(e.target.value))}
                    className="w-full px-2 py-1.5 border border-slate-300 rounded"
                  />
                </div>
              </div>

              {/* Kırpma Önizleme Şeması */}
              <div className="w-24 h-32 bg-slate-100 border border-slate-300 rounded relative shrink-0 overflow-hidden">
                <div
                  style={{
                    top: `${Math.min(35, toPt(topVal) * 0.12)}%`,
                    bottom: `${Math.min(35, toPt(bottomVal) * 0.12)}%`,
                    left: `${Math.min(35, toPt(leftVal) * 0.16)}%`,
                    right: `${Math.min(35, toPt(rightVal) * 0.16)}%`,
                  }}
                  className="absolute bg-white border-2 border-dashed border-emerald-600"
                />
              </div>
            </div>

            <label className="inline-flex items-center gap-2 cursor-pointer text-slate-700">
              <input
                type="checkbox"
                checked={updateMediaBox}
                onChange={(e) => setUpdateMediaBox(e.target.checked)}
              />
              <span>{TR.pagesDialogs.cropResize.updateMediaBox}</span>
            </label>

            <div className="border-t border-slate-200 pt-2 flex flex-wrap items-center gap-2">
              <span className="font-medium text-slate-700">
                {TR.headerFooterDialog.pageRange}:
              </span>
              <select
                value={rangeMode}
                onChange={(e) =>
                  setRangeMode(e.target.value as 'all' | 'odd' | 'even' | 'custom')
                }
                className="px-2 py-1 border border-slate-300 rounded bg-white"
              >
                <option value="all">{TR.headerFooterDialog.rangeAll}</option>
                <option value="odd">{TR.headerFooterDialog.rangeOdd}</option>
                <option value="even">{TR.headerFooterDialog.rangeEven}</option>
                <option value="custom">{TR.headerFooterDialog.rangeCustom}</option>
              </select>
              {rangeMode === 'custom' && (
                <div className="flex items-center gap-1">
                  <input
                    type="number"
                    min={1}
                    max={pageCount}
                    value={rangeStart}
                    onChange={(e) => setRangeStart(Number(e.target.value))}
                    className="w-14 px-1.5 py-1 border border-slate-300 rounded"
                  />
                  <span>-</span>
                  <input
                    type="number"
                    min={1}
                    max={pageCount}
                    value={rangeEnd}
                    onChange={(e) => setRangeEnd(Number(e.target.value))}
                    className="w-14 px-1.5 py-1 border border-slate-300 rounded"
                  />
                </div>
              )}
            </div>

            <div className="pt-2 border-t border-slate-200 flex justify-end gap-2">
              <button
                type="button"
                onClick={closeCropResizeDialog}
                className="px-3 py-1.5 rounded border border-slate-300 text-slate-700 hover:bg-slate-100"
              >
                {TR.pagesDialogs.common.cancel}
              </button>
              <button
                type="submit"
                className="px-3 py-1.5 rounded bg-emerald-700 text-white font-semibold hover:bg-emerald-800"
              >
                {TR.pagesDialogs.cropResize.applyCropBtn}
              </button>
            </div>
          </form>
        ) : (
          <form onSubmit={submitResize} className="p-4 space-y-3">
            <div className="grid grid-cols-2 gap-3">
              <div>
                <label className="block font-medium text-slate-700 mb-1">
                  {TR.pagesDialogs.cropResize.targetSize}
                </label>
                <select
                  value={targetSizeKind}
                  onChange={(e) =>
                    setTargetSizeKind(
                      e.target.value as 'A4' | 'A3' | 'A5' | 'Letter' | 'Legal' | 'Custom',
                    )
                  }
                  className="w-full px-2.5 py-1.5 border border-slate-300 rounded bg-white"
                >
                  <option value="A4">A4 (210 × 297 mm)</option>
                  <option value="A3">A3 (297 × 420 mm)</option>
                  <option value="A5">A5 (148 × 210 mm)</option>
                  <option value="Letter">Letter (8.5 × 11 inç)</option>
                  <option value="Legal">Legal (8.5 × 14 inç)</option>
                  <option value="Custom">Özel Boyut (pt)</option>
                </select>
              </div>
              <div>
                <label className="block font-medium text-slate-700 mb-1">
                  {TR.pagesDialogs.insertBlank.orientation}
                </label>
                <select
                  value={orientation}
                  onChange={(e) => setOrientation(e.target.value as PageOrientation)}
                  className="w-full px-2.5 py-1.5 border border-slate-300 rounded bg-white"
                >
                  <option value="Portrait">{TR.pagesDialogs.insertBlank.portrait}</option>
                  <option value="Landscape">{TR.pagesDialogs.insertBlank.landscape}</option>
                  <option value="Preserve">{TR.pagesDialogs.insertBlank.preserve}</option>
                </select>
              </div>
            </div>

            {targetSizeKind === 'Custom' && (
              <div className="grid grid-cols-2 gap-3">
                <div>
                  <label className="block font-medium text-slate-700 mb-1">
                    {TR.pagesDialogs.insertBlank.customW}
                  </label>
                  <input
                    type="number"
                    min={72}
                    value={customW}
                    onChange={(e) => setCustomW(Number(e.target.value))}
                    className="w-full px-2.5 py-1.5 border border-slate-300 rounded"
                  />
                </div>
                <div>
                  <label className="block font-medium text-slate-700 mb-1">
                    {TR.pagesDialogs.insertBlank.customH}
                  </label>
                  <input
                    type="number"
                    min={72}
                    value={customH}
                    onChange={(e) => setCustomH(Number(e.target.value))}
                    className="w-full px-2.5 py-1.5 border border-slate-300 rounded"
                  />
                </div>
              </div>
            )}

            <label className="inline-flex items-center gap-2 cursor-pointer text-slate-700">
              <input
                type="checkbox"
                checked={scaleContent}
                onChange={(e) => setScaleContent(e.target.checked)}
              />
              <span>{TR.pagesDialogs.cropResize.scaleContent}</span>
            </label>

            <div className="border-t border-slate-200 pt-2 flex flex-wrap items-center gap-2">
              <span className="font-medium text-slate-700">
                {TR.headerFooterDialog.pageRange}:
              </span>
              <select
                value={rangeMode}
                onChange={(e) =>
                  setRangeMode(e.target.value as 'all' | 'odd' | 'even' | 'custom')
                }
                className="px-2 py-1 border border-slate-300 rounded bg-white"
              >
                <option value="all">{TR.headerFooterDialog.rangeAll}</option>
                <option value="odd">{TR.headerFooterDialog.rangeOdd}</option>
                <option value="even">{TR.headerFooterDialog.rangeEven}</option>
                <option value="custom">{TR.headerFooterDialog.rangeCustom}</option>
              </select>
              {rangeMode === 'custom' && (
                <div className="flex items-center gap-1">
                  <input
                    type="number"
                    min={1}
                    max={pageCount}
                    value={rangeStart}
                    onChange={(e) => setRangeStart(Number(e.target.value))}
                    className="w-14 px-1.5 py-1 border border-slate-300 rounded"
                  />
                  <span>-</span>
                  <input
                    type="number"
                    min={1}
                    max={pageCount}
                    value={rangeEnd}
                    onChange={(e) => setRangeEnd(Number(e.target.value))}
                    className="w-14 px-1.5 py-1 border border-slate-300 rounded"
                  />
                </div>
              )}
            </div>

            <div className="pt-2 border-t border-slate-200 flex justify-end gap-2">
              <button
                type="button"
                onClick={closeCropResizeDialog}
                className="px-3 py-1.5 rounded border border-slate-300 text-slate-700 hover:bg-slate-100"
              >
                {TR.pagesDialogs.common.cancel}
              </button>
              <button
                type="submit"
                className="px-3 py-1.5 rounded bg-blue-700 text-white font-semibold hover:bg-blue-800"
              >
                {TR.pagesDialogs.cropResize.applyResizeBtn}
              </button>
            </div>
          </form>
        )}
      </div>
    </div>
  );
};
