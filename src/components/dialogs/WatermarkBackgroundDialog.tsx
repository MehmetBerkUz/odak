import React, { useEffect, useState } from 'react';
import { FolderOpen, Trash2, X } from 'lucide-react';
import { TR } from '../../i18n/tr';
import { pickImagePath } from '../../lib/ipc';
import { useWorkspaceStore } from '../../state/workspaceStore';
import type { PageRangeSpec, WatermarkLayer } from '../../types/pdf';

function hexToRgb(hex: string): [number, number, number] {
  const clean = hex.replace('#', '');
  if (clean.length !== 6) return [0.55, 0.12, 0.12];
  return [
    Number.parseInt(clean.slice(0, 2), 16) / 255,
    Number.parseInt(clean.slice(2, 4), 16) / 255,
    Number.parseInt(clean.slice(4, 6), 16) / 255,
  ];
}

export const WatermarkBackgroundDialog: React.FC = () => {
  const {
    watermarkDialogOpen,
    watermarkDialogTab,
    openWatermarkDialog,
    closeWatermarkDialog,
    availableFonts,
    tabs,
    activeDocId,
    applyWatermark,
    removeWatermarks,
    applyBackground,
    removeBackgrounds,
  } = useWorkspaceStore();

  const pageCount = activeDocId ? (tabs[activeDocId]?.summary.page_count ?? 1) : 1;

  // Filigran durumu
  const [wmIsImage, setWmIsImage] = useState(false);
  const [wmText, setWmText] = useState('TASLAK — ÖRNEK');
  const [wmFont, setWmFont] = useState('Liberation Sans');
  const [wmSize, setWmSize] = useState(52);
  const [wmColor, setWmColor] = useState('#b91c1c');
  const [wmImagePath, setWmImagePath] = useState('');
  const [wmScale, setWmScale] = useState(0.55);
  const [wmOpacity, setWmOpacity] = useState(0.28);
  const [wmAngle, setWmAngle] = useState(-35);
  const [wmLayer, setWmLayer] = useState<WatermarkLayer>('BehindContent');

  // Arka plan durumu
  const [bgIsImage, setBgIsImage] = useState(false);
  const [bgColor, setBgColor] = useState('#faf8f0');
  const [bgImagePath, setBgImagePath] = useState('');
  const [bgOpacity, setBgOpacity] = useState(0.25);

  // Ortak sayfa aralığı
  const [rangeMode, setRangeMode] = useState<'all' | 'odd' | 'even' | 'custom'>('all');
  const [rangeStart, setRangeStart] = useState(1);
  const [rangeEnd, setRangeEnd] = useState(pageCount);

  useEffect(() => {
    if (!watermarkDialogOpen) return;
    setRangeStart(1);
    setRangeEnd(pageCount);
  }, [watermarkDialogOpen, activeDocId, pageCount]);

  if (!watermarkDialogOpen || !activeDocId) return null;

  const buildPageRange = (): PageRangeSpec => {
    if (rangeMode === 'even') return 'Even';
    if (rangeMode === 'odd') return 'Odd';
    if (rangeMode === 'custom') {
      const s = Math.max(1, Math.min(pageCount, rangeStart));
      const e = Math.max(s, Math.min(pageCount, rangeEnd));
      return { Range: { start: s, end: e } };
    }
    return 'All';
  };

  const handlePickWmImage = async () => {
    const p = await pickImagePath();
    if (p) setWmImagePath(p);
  };

  const handlePickBgImage = async () => {
    const p = await pickImagePath();
    if (p) setBgImagePath(p);
  };

  const submitWatermark = (e: React.FormEvent) => {
    e.preventDefault();
    void applyWatermark({
      is_image: wmIsImage,
      text: wmIsImage ? null : wmText,
      font_family: wmIsImage ? null : wmFont,
      font_size: wmIsImage ? null : wmSize,
      color_rgb: wmIsImage ? null : hexToRgb(wmColor),
      image_path: wmIsImage ? wmImagePath : null,
      image_scale: wmIsImage ? wmScale : null,
      opacity: wmOpacity,
      angle_deg: wmAngle,
      layer: wmLayer,
      page_range: buildPageRange(),
    });
  };

  const submitBackground = (e: React.FormEvent) => {
    e.preventDefault();
    void applyBackground({
      is_image: bgIsImage,
      color_rgb: bgIsImage ? null : hexToRgb(bgColor),
      image_path: bgIsImage ? bgImagePath : null,
      opacity: bgIsImage ? bgOpacity : null,
      page_range: buildPageRange(),
    });
  };

  return (
    <div className="fixed inset-0 z-50 bg-slate-900/45 flex items-center justify-center p-4">
      <div className="w-full max-w-lg bg-white rounded-lg border border-slate-300 shadow-xl overflow-hidden text-xs">
        <div className="flex items-center justify-between px-4 py-3 bg-slate-50 border-b border-slate-200">
          <h2 className="text-sm font-bold text-slate-900">{TR.watermarkDialog.title}</h2>
          <button
            type="button"
            onClick={closeWatermarkDialog}
            className="p-1 rounded hover:bg-slate-200 text-slate-600"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="flex border-b border-slate-200 bg-slate-50 px-4 pt-2 gap-2">
          <button
            type="button"
            onClick={() => openWatermarkDialog('watermark')}
            className={`px-3 py-1.5 font-medium rounded-t ${
              watermarkDialogTab === 'watermark'
                ? 'bg-white text-blue-800 border border-b-0 border-slate-200 -mb-px'
                : 'text-slate-600 hover:text-slate-900'
            }`}
          >
            {TR.watermarkDialog.tabWatermark}
          </button>
          <button
            type="button"
            onClick={() => openWatermarkDialog('background')}
            className={`px-3 py-1.5 font-medium rounded-t ${
              watermarkDialogTab === 'background'
                ? 'bg-white text-blue-800 border border-b-0 border-slate-200 -mb-px'
                : 'text-slate-600 hover:text-slate-900'
            }`}
          >
            {TR.watermarkDialog.tabBackground}
          </button>
        </div>

        {watermarkDialogTab === 'watermark' ? (
          <form onSubmit={submitWatermark} className="p-4 space-y-3">
            <div className="flex items-center gap-4">
              <span className="font-medium text-slate-700">{TR.watermarkDialog.typeLabel}:</span>
              <label className="inline-flex items-center gap-1.5 cursor-pointer">
                <input
                  type="radio"
                  checked={!wmIsImage}
                  onChange={() => setWmIsImage(false)}
                />
                <span>{TR.watermarkDialog.typeText}</span>
              </label>
              <label className="inline-flex items-center gap-1.5 cursor-pointer">
                <input
                  type="radio"
                  checked={wmIsImage}
                  onChange={() => setWmIsImage(true)}
                />
                <span>{TR.watermarkDialog.typeImage}</span>
              </label>
            </div>

            {!wmIsImage ? (
              <div className="space-y-3">
                <div>
                  <label className="block font-medium text-slate-700 mb-1">
                    {TR.watermarkDialog.watermarkText}
                  </label>
                  <input
                    type="text"
                    required
                    value={wmText}
                    onChange={(e) => setWmText(e.target.value)}
                    className="w-full px-2.5 py-1.5 border border-slate-300 rounded"
                  />
                </div>
                <div className="grid grid-cols-3 gap-2">
                  <div>
                    <label className="block font-medium text-slate-700 mb-1">
                      {TR.headerFooterDialog.fontFamily}
                    </label>
                    <select
                      value={wmFont}
                      onChange={(e) => setWmFont(e.target.value)}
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
                      min={12}
                      max={160}
                      value={wmSize}
                      onChange={(e) => setWmSize(Number(e.target.value))}
                      className="w-full px-2 py-1.5 border border-slate-300 rounded"
                    />
                  </div>
                  <div>
                    <label className="block font-medium text-slate-700 mb-1">
                      {TR.headerFooterDialog.color}
                    </label>
                    <input
                      type="color"
                      value={wmColor}
                      onChange={(e) => setWmColor(e.target.value)}
                      className="w-full h-8 p-0.5 border border-slate-300 rounded"
                    />
                  </div>
                </div>
              </div>
            ) : (
              <div className="space-y-2">
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={() => void handlePickWmImage()}
                    className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded border border-slate-300 bg-slate-50 hover:bg-slate-100"
                  >
                    <FolderOpen className="w-3.5 h-3.5" />
                    {TR.watermarkDialog.pickImage}
                  </button>
                  <span className="truncate text-slate-600">
                    {wmImagePath || TR.watermarkDialog.noImageSelected}
                  </span>
                </div>
                <div>
                  <label className="block font-medium text-slate-700 mb-1">
                    {TR.watermarkDialog.scaleLabel}: %{Math.round(wmScale * 100)}
                  </label>
                  <input
                    type="range"
                    min={0.1}
                    max={1.0}
                    step={0.05}
                    value={wmScale}
                    onChange={(e) => setWmScale(Number(e.target.value))}
                    className="w-full"
                  />
                </div>
              </div>
            )}

            <div className="grid grid-cols-2 gap-3">
              <div>
                <label className="block font-medium text-slate-700 mb-1">
                  {TR.watermarkDialog.opacityLabel}: %{Math.round(wmOpacity * 100)}
                </label>
                <input
                  type="range"
                  min={0.05}
                  max={1.0}
                  step={0.05}
                  value={wmOpacity}
                  onChange={(e) => setWmOpacity(Number(e.target.value))}
                  className="w-full"
                />
              </div>
              <div>
                <label className="block font-medium text-slate-700 mb-1">
                  {TR.watermarkDialog.angleLabel}: {wmAngle}°
                </label>
                <input
                  type="range"
                  min={-90}
                  max={90}
                  step={5}
                  value={wmAngle}
                  onChange={(e) => setWmAngle(Number(e.target.value))}
                  className="w-full"
                />
              </div>
            </div>

            <div className="flex items-center gap-4">
              <span className="font-medium text-slate-700">{TR.watermarkDialog.layerLabel}:</span>
              <label className="inline-flex items-center gap-1.5 cursor-pointer">
                <input
                  type="radio"
                  checked={wmLayer === 'BehindContent'}
                  onChange={() => setWmLayer('BehindContent')}
                />
                <span>{TR.watermarkDialog.layerBehind}</span>
              </label>
              <label className="inline-flex items-center gap-1.5 cursor-pointer">
                <input
                  type="radio"
                  checked={wmLayer === 'InFrontOfContent'}
                  onChange={() => setWmLayer('InFrontOfContent')}
                />
                <span>{TR.watermarkDialog.layerFront}</span>
              </label>
            </div>

            <div className="border-t border-slate-200 pt-2 flex flex-wrap items-center gap-3">
              <span className="font-medium text-slate-700">{TR.headerFooterDialog.pageRange}:</span>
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
                <div className="flex items-center gap-1.5">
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

            <div className="pt-2 border-t border-slate-200 flex items-center justify-between">
              <button
                type="button"
                onClick={() => void removeWatermarks()}
                className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded border border-red-200 text-red-700 hover:bg-red-50"
              >
                <Trash2 className="w-3.5 h-3.5" />
                {TR.watermarkDialog.removeWatermarks}
              </button>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={closeWatermarkDialog}
                  className="px-3 py-1.5 rounded border border-slate-300 text-slate-700 hover:bg-slate-100"
                >
                  {TR.watermarkDialog.close}
                </button>
                <button
                  type="submit"
                  className="px-3 py-1.5 rounded bg-blue-700 text-white font-semibold hover:bg-blue-800"
                >
                  {TR.watermarkDialog.applyWatermark}
                </button>
              </div>
            </div>
          </form>
        ) : (
          <form onSubmit={submitBackground} className="p-4 space-y-3">
            <div className="flex items-center gap-4">
              <span className="font-medium text-slate-700">{TR.watermarkDialog.bgTypeLabel}:</span>
              <label className="inline-flex items-center gap-1.5 cursor-pointer">
                <input
                  type="radio"
                  checked={!bgIsImage}
                  onChange={() => setBgIsImage(false)}
                />
                <span>{TR.watermarkDialog.bgSolid}</span>
              </label>
              <label className="inline-flex items-center gap-1.5 cursor-pointer">
                <input
                  type="radio"
                  checked={bgIsImage}
                  onChange={() => setBgIsImage(true)}
                />
                <span>{TR.watermarkDialog.bgImage}</span>
              </label>
            </div>

            {!bgIsImage ? (
              <div className="flex items-center gap-3">
                <label className="font-medium text-slate-700">
                  {TR.watermarkDialog.bgColor}:
                </label>
                <input
                  type="color"
                  value={bgColor}
                  onChange={(e) => setBgColor(e.target.value)}
                  className="w-16 h-8 p-0.5 border border-slate-300 rounded cursor-pointer"
                />
              </div>
            ) : (
              <div className="space-y-2">
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={() => void handlePickBgImage()}
                    className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded border border-slate-300 bg-slate-50 hover:bg-slate-100"
                  >
                    <FolderOpen className="w-3.5 h-3.5" />
                    {TR.watermarkDialog.pickImage}
                  </button>
                  <span className="truncate text-slate-600">
                    {bgImagePath || TR.watermarkDialog.noImageSelected}
                  </span>
                </div>
                <div>
                  <label className="block font-medium text-slate-700 mb-1">
                    {TR.watermarkDialog.opacityLabel}: %{Math.round(bgOpacity * 100)}
                  </label>
                  <input
                    type="range"
                    min={0.05}
                    max={1.0}
                    step={0.05}
                    value={bgOpacity}
                    onChange={(e) => setBgOpacity(Number(e.target.value))}
                    className="w-full"
                  />
                </div>
              </div>
            )}

            <div className="pt-2 border-t border-slate-200 flex items-center justify-between">
              <button
                type="button"
                onClick={() => void removeBackgrounds()}
                className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded border border-red-200 text-red-700 hover:bg-red-50"
              >
                <Trash2 className="w-3.5 h-3.5" />
                {TR.watermarkDialog.removeBackgrounds}
              </button>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={closeWatermarkDialog}
                  className="px-3 py-1.5 rounded border border-slate-300 text-slate-700 hover:bg-slate-100"
                >
                  {TR.watermarkDialog.close}
                </button>
                <button
                  type="submit"
                  className="px-3 py-1.5 rounded bg-blue-700 text-white font-semibold hover:bg-blue-800"
                >
                  {TR.watermarkDialog.applyBackground}
                </button>
              </div>
            </div>
          </form>
        )}
      </div>
    </div>
  );
};
