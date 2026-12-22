import React, { useEffect, useState } from 'react';
import { FilePlus, X } from 'lucide-react';
import { TR } from '../../i18n/tr';
import { useWorkspaceStore } from '../../state/workspaceStore';
import type { PageOrientation, StandardPageSize } from '../../types/pdf';

export const InsertBlankPageDialog: React.FC = () => {
  const {
    insertBlankDialogOpen,
    setInsertBlankDialogOpen,
    activeDocId,
    tabs,
    insertBlankPages,
  } = useWorkspaceStore();

  const activeTab = activeDocId ? tabs[activeDocId] : undefined;
  const pageCount = activeTab?.summary.page_count ?? 1;

  const [insertAfter, setInsertAfter] = useState(activeTab?.primaryPage ?? pageCount);
  const [count, setCount] = useState(1);
  const [sizeKind, setSizeKind] = useState<
    'MatchCurrent' | 'A4' | 'A3' | 'A5' | 'Letter' | 'Legal' | 'Custom'
  >('MatchCurrent');
  const [customW, setCustomW] = useState(595.28);
  const [customH, setCustomH] = useState(841.89);
  const [orientation, setOrientation] = useState<PageOrientation>('Preserve');

  useEffect(() => {
    if (insertBlankDialogOpen && activeTab) {
      setInsertAfter(activeTab.primaryPage);
    }
  }, [insertBlankDialogOpen, activeTab]);

  if (!insertBlankDialogOpen || !activeTab) return null;

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    const size: StandardPageSize =
      sizeKind === 'Custom'
        ? { Custom: { width_pt: Math.max(72, customW), height_pt: Math.max(72, customH) } }
        : sizeKind;
    void insertBlankPages(
      Math.max(0, Math.min(pageCount, insertAfter)),
      Math.max(1, Math.min(100, count)),
      size,
      orientation,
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
            <FilePlus className="w-4 h-4 text-emerald-700" />
            <span>{TR.pagesDialogs.insertBlank.title}</span>
          </div>
          <button
            type="button"
            onClick={() => setInsertBlankDialogOpen(false)}
            className="p-1 rounded hover:bg-slate-200 text-slate-600"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 space-y-3">
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="block font-medium text-slate-700 mb-1">
                {TR.pagesDialogs.insertBlank.insertAfter}
              </label>
              <input
                type="number"
                min={0}
                max={pageCount}
                value={insertAfter}
                onChange={(e) => setInsertAfter(Number(e.target.value))}
                className="w-full px-2.5 py-1.5 border border-slate-300 rounded"
              />
            </div>
            <div>
              <label className="block font-medium text-slate-700 mb-1">
                {TR.pagesDialogs.insertBlank.count}
              </label>
              <input
                type="number"
                min={1}
                max={100}
                value={count}
                onChange={(e) => setCount(Number(e.target.value))}
                className="w-full px-2.5 py-1.5 border border-slate-300 rounded"
              />
            </div>
          </div>

          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="block font-medium text-slate-700 mb-1">
                {TR.pagesDialogs.insertBlank.pageSize}
              </label>
              <select
                value={sizeKind}
                onChange={(e) =>
                  setSizeKind(
                    e.target.value as
                      | 'MatchCurrent'
                      | 'A4'
                      | 'A3'
                      | 'A5'
                      | 'Letter'
                      | 'Legal'
                      | 'Custom',
                  )
                }
                className="w-full px-2.5 py-1.5 border border-slate-300 rounded bg-white"
              >
                <option value="MatchCurrent">Mevcut Sayfa ile Aynı</option>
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
                <option value="Preserve">{TR.pagesDialogs.insertBlank.preserve}</option>
                <option value="Portrait">{TR.pagesDialogs.insertBlank.portrait}</option>
                <option value="Landscape">{TR.pagesDialogs.insertBlank.landscape}</option>
              </select>
            </div>
          </div>

          {sizeKind === 'Custom' && (
            <div className="grid grid-cols-2 gap-3 pt-1">
              <div>
                <label className="block font-medium text-slate-700 mb-1">
                  {TR.pagesDialogs.insertBlank.customW}
                </label>
                <input
                  type="number"
                  min={72}
                  max={4000}
                  step={1}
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
                  max={4000}
                  step={1}
                  value={customH}
                  onChange={(e) => setCustomH(Number(e.target.value))}
                  className="w-full px-2.5 py-1.5 border border-slate-300 rounded"
                />
              </div>
            </div>
          )}
        </div>

        <div className="px-4 py-3 bg-slate-50 border-t border-slate-200 flex justify-end gap-2">
          <button
            type="button"
            onClick={() => setInsertBlankDialogOpen(false)}
            className="px-3 py-1.5 rounded border border-slate-300 text-slate-700 hover:bg-slate-100"
          >
            {TR.pagesDialogs.common.cancel}
          </button>
          <button
            type="submit"
            className="px-3 py-1.5 rounded bg-emerald-700 text-white font-semibold hover:bg-emerald-800"
          >
            {TR.pagesDialogs.insertBlank.insertBtn}
          </button>
        </div>
      </form>
    </div>
  );
};
