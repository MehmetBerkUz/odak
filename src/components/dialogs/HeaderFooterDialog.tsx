import React, { useEffect, useState } from 'react';
import { Trash2, X } from 'lucide-react';
import { TR } from '../../i18n/tr';
import { useWorkspaceStore } from '../../state/workspaceStore';
import type { HeaderFooterConfig, PageRangeSpec } from '../../types/pdf';

type SlotKey =
  | 'top_left'
  | 'top_center'
  | 'top_right'
  | 'bottom_left'
  | 'bottom_center'
  | 'bottom_right';

const MACROS = [
  '{sayfa}',
  '{toplam}',
  '{sayfa_romen}',
  '{sayfa_romen_kucuk}',
  '{tarih}',
  '{saat}',
  '{baslik}',
];

function hexToRgb(hex: string): [number, number, number] {
  const clean = hex.replace('#', '');
  if (clean.length !== 6) return [0.25, 0.3, 0.38];
  const r = Number.parseInt(clean.slice(0, 2), 16) / 255;
  const g = Number.parseInt(clean.slice(2, 4), 16) / 255;
  const b = Number.parseInt(clean.slice(4, 6), 16) / 255;
  return [r, g, b];
}

export const HeaderFooterDialog: React.FC = () => {
  const {
    headerFooterDialogOpen,
    setHeaderFooterDialogOpen,
    availableFonts,
    tabs,
    activeDocId,
    applyHeadersFooters,
    removeHeadersFooters,
  } = useWorkspaceStore();

  const pageCount = activeDocId ? (tabs[activeDocId]?.summary.page_count ?? 1) : 1;

  const [slots, setSlots] = useState<Record<SlotKey, string>>({
    top_left: '',
    top_center: '',
    top_right: '',
    bottom_left: '',
    bottom_center: 'Sayfa {sayfa} / {toplam}',
    bottom_right: '{tarih}',
  });
  const [activeSlot, setActiveSlot] = useState<SlotKey>('bottom_center');
  const [fontFamily, setFontFamily] = useState<string>('Liberation Sans');
  const [fontSize, setFontSize] = useState<number>(10);
  const [colorHex, setColorHex] = useState<string>('#475569');
  const [startPage, setStartPage] = useState<number>(1);
  const [marginTop, setMarginTop] = useState<number>(28);
  const [marginBottom, setMarginBottom] = useState<number>(28);
  const [marginX, setMarginX] = useState<number>(42);
  const [rangeMode, setRangeMode] = useState<'all' | 'odd' | 'even' | 'custom'>('all');
  const [rangeStart, setRangeStart] = useState<number>(1);
  const [rangeEnd, setRangeEnd] = useState<number>(pageCount);

  useEffect(() => {
    if (!headerFooterDialogOpen) return;
    setRangeStart(1);
    setRangeEnd(pageCount);
  }, [headerFooterDialogOpen, activeDocId, pageCount]);

  if (!headerFooterDialogOpen || !activeDocId) return null;

  const insertMacro = (macro: string) => {
    setSlots((prev) => ({
      ...prev,
      [activeSlot]: `${prev[activeSlot]}${prev[activeSlot] ? ' ' : ''}${macro}`,
    }));
  };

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

  const handleApply = (e: React.FormEvent) => {
    e.preventDefault();
    const config: HeaderFooterConfig = {
      ...slots,
      font_family: fontFamily,
      font_size: Math.max(6, Math.min(36, fontSize)),
      color_rgb: hexToRgb(colorHex),
      margin_top_pt: marginTop,
      margin_bottom_pt: marginBottom,
      margin_x_pt: marginX,
      page_range: buildPageRange(),
      start_page_number: Math.max(1, startPage),
    };
    void applyHeadersFooters(config);
  };

  const slotInputs: { key: SlotKey; label: string }[] = [
    { key: 'top_left', label: TR.headerFooterDialog.topLeft },
    { key: 'top_center', label: TR.headerFooterDialog.topCenter },
    { key: 'top_right', label: TR.headerFooterDialog.topRight },
    { key: 'bottom_left', label: TR.headerFooterDialog.bottomLeft },
    { key: 'bottom_center', label: TR.headerFooterDialog.bottomCenter },
    { key: 'bottom_right', label: TR.headerFooterDialog.bottomRight },
  ];

  return (
    <div className="fixed inset-0 z-50 bg-slate-900/45 flex items-center justify-center p-4">
      <form
        onSubmit={handleApply}
        className="w-full max-w-2xl bg-white rounded-lg border border-slate-300 shadow-xl overflow-hidden"
      >
        <div className="flex items-center justify-between px-4 py-3 bg-slate-50 border-b border-slate-200">
          <h2 className="text-sm font-bold text-slate-900">{TR.headerFooterDialog.title}</h2>
          <button
            type="button"
            onClick={() => setHeaderFooterDialogOpen(false)}
            className="p-1 rounded hover:bg-slate-200 text-slate-600"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 space-y-4 max-h-[75vh] overflow-y-auto text-xs">
          <div className="grid grid-cols-3 gap-3">
            {slotInputs.map(({ key, label }) => (
              <div key={key}>
                <label className="block font-medium text-slate-700 mb-1">{label}</label>
                <input
                  type="text"
                  value={slots[key]}
                  onFocus={() => setActiveSlot(key)}
                  onChange={(e) =>
                    setSlots((prev) => ({ ...prev, [key]: e.target.value }))
                  }
                  className={`w-full px-2.5 py-1.5 border rounded ${
                    activeSlot === key
                      ? 'border-blue-600 ring-1 ring-blue-200'
                      : 'border-slate-300'
                  }`}
                />
              </div>
            ))}
          </div>

          <div className="bg-slate-50 border border-slate-200 rounded p-2.5 space-y-1.5">
            <div className="font-medium text-slate-700">
              {TR.headerFooterDialog.macrosTitle}
            </div>
            <div className="flex flex-wrap gap-1.5">
              {MACROS.map((m) => (
                <button
                  key={m}
                  type="button"
                  onClick={() => insertMacro(m)}
                  className="px-2 py-0.5 rounded border border-blue-200 bg-white text-blue-800 hover:bg-blue-50 font-mono text-[11px]"
                >
                  {m}
                </button>
              ))}
            </div>
          </div>

          <div className="grid grid-cols-4 gap-3">
            <div className="col-span-2">
              <label className="block font-medium text-slate-700 mb-1">
                {TR.headerFooterDialog.fontFamily}
              </label>
              <select
                value={fontFamily}
                onChange={(e) => setFontFamily(e.target.value)}
                className="w-full px-2.5 py-1.5 border border-slate-300 rounded bg-white"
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
                step={0.5}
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
                className="w-full h-8 p-0.5 border border-slate-300 rounded cursor-pointer"
              />
            </div>
          </div>

          <div className="grid grid-cols-4 gap-3">
            <div>
              <label className="block font-medium text-slate-700 mb-1">
                {TR.headerFooterDialog.startPageNumber}
              </label>
              <input
                type="number"
                min={1}
                value={startPage}
                onChange={(e) => setStartPage(Number(e.target.value))}
                className="w-full px-2 py-1.5 border border-slate-300 rounded"
              />
            </div>
            <div>
              <label className="block font-medium text-slate-700 mb-1">
                {TR.headerFooterDialog.marginTop}
              </label>
              <input
                type="number"
                min={8}
                max={180}
                value={marginTop}
                onChange={(e) => setMarginTop(Number(e.target.value))}
                className="w-full px-2 py-1.5 border border-slate-300 rounded"
              />
            </div>
            <div>
              <label className="block font-medium text-slate-700 mb-1">
                {TR.headerFooterDialog.marginBottom}
              </label>
              <input
                type="number"
                min={8}
                max={180}
                value={marginBottom}
                onChange={(e) => setMarginBottom(Number(e.target.value))}
                className="w-full px-2 py-1.5 border border-slate-300 rounded"
              />
            </div>
            <div>
              <label className="block font-medium text-slate-700 mb-1">
                {TR.headerFooterDialog.marginX}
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
          </div>

          <div className="border-t border-slate-200 pt-3 space-y-2">
            <label className="block font-medium text-slate-700">
              {TR.headerFooterDialog.pageRange}
            </label>
            <div className="flex flex-wrap items-center gap-3">
              {(
                [
                  ['all', TR.headerFooterDialog.rangeAll],
                  ['odd', TR.headerFooterDialog.rangeOdd],
                  ['even', TR.headerFooterDialog.rangeEven],
                  ['custom', TR.headerFooterDialog.rangeCustom],
                ] as const
              ).map(([val, lbl]) => (
                <label key={val} className="inline-flex items-center gap-1.5 cursor-pointer">
                  <input
                    type="radio"
                    name="hf-range"
                    checked={rangeMode === val}
                    onChange={() => setRangeMode(val)}
                  />
                  <span>{lbl}</span>
                </label>
              ))}
              {rangeMode === 'custom' && (
                <div className="flex items-center gap-2 ml-2">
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
            </div>
          </div>
        </div>

        <div className="px-4 py-3 bg-slate-50 border-t border-slate-200 flex items-center justify-between gap-2">
          <button
            type="button"
            onClick={() => void removeHeadersFooters()}
            className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded border border-red-200 text-red-700 text-xs font-medium hover:bg-red-50"
          >
            <Trash2 className="w-3.5 h-3.5" />
            {TR.headerFooterDialog.removeAll}
          </button>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => setHeaderFooterDialogOpen(false)}
              className="px-3 py-1.5 rounded border border-slate-300 text-xs text-slate-700 hover:bg-slate-100"
            >
              {TR.headerFooterDialog.cancel}
            </button>
            <button
              type="submit"
              className="px-3 py-1.5 rounded bg-blue-700 text-white text-xs font-semibold hover:bg-blue-800"
            >
              {TR.headerFooterDialog.apply}
            </button>
          </div>
        </div>
      </form>
    </div>
  );
};
