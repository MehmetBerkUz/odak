import React, { useEffect, useState } from 'react';
import { Check, Loader2, ScanSearch, X } from 'lucide-react';
import { TR } from '../../i18n/tr';
import { formFieldKindLabelTr, formFormatKindLabelTr } from '../../lib/formHelpers';
import { useWorkspaceStore } from '../../state/workspaceStore';
import type { DetectedFieldCandidate } from '../../types/pdf';

interface EditableCandidate extends DetectedFieldCandidate {
  selected: boolean;
}

export const FormAutoDetectDialog: React.FC = () => {
  const {
    activeDocId,
    tabs,
    formAutoDetectDialogOpen,
    formBusy,
    setFormAutoDetectDialogOpen,
    detectFormFieldsOnPage,
    applyDetectedFormFields,
  } = useWorkspaceStore();

  const activeTab = activeDocId ? tabs[activeDocId] : undefined;
  const pageCount = activeTab?.summary.page_count ?? 1;
  const currentPage = activeTab?.primaryPage ?? 1;

  const [targetPage, setTargetPage] = useState(currentPage);
  const [items, setItems] = useState<EditableCandidate[]>([]);

  useEffect(() => {
    if (formAutoDetectDialogOpen) {
      setTargetPage(currentPage);
      setItems([]);
    }
  }, [formAutoDetectDialogOpen, currentPage]);

  if (!formAutoDetectDialogOpen) return null;

  const handleScan = async () => {
    const cands = await detectFormFieldsOnPage(targetPage);
    setItems(cands.map((c) => ({ ...c, selected: true })));
  };

  const handleApply = async () => {
    const chosen: DetectedFieldCandidate[] = items
      .filter((it) => it.selected)
      .map(({ selected: _ignored, ...rest }) => rest);
    if (chosen.length === 0) return;
    const ok = await applyDetectedFormFields(chosen);
    if (ok) {
      setFormAutoDetectDialogOpen(false);
    }
  };

  const selectedCount = items.filter((it) => it.selected).length;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/45 p-4">
      <div className="bg-white border border-slate-300 rounded-xl shadow-2xl w-full max-w-2xl max-h-[85vh] flex flex-col overflow-hidden">
        <div className="flex items-center justify-between px-4 py-3 border-b border-slate-200 bg-slate-50">
          <div className="flex items-center gap-2">
            <ScanSearch className="w-4 h-4 text-emerald-700" />
            <h2 className="text-sm font-bold text-slate-900">
              {TR.formsDialogs.autoDetectTitle}
            </h2>
          </div>
          <button
            type="button"
            onClick={() => setFormAutoDetectDialogOpen(false)}
            className="p-1 rounded hover:bg-slate-200 text-slate-600"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 flex flex-col gap-3 overflow-y-auto flex-1 text-xs">
          <p className="text-slate-600">{TR.formsDialogs.autoDetectSubtitle}</p>

          <div className="flex items-center gap-2 bg-slate-50 border border-slate-200 rounded-lg p-2.5">
            <label className="font-semibold text-slate-700">
              {TR.formsDialogs.autoDetectPageLabel}:
            </label>
            <input
              type="number"
              min={1}
              max={Math.max(1, pageCount)}
              value={targetPage}
              onChange={(e) =>
                setTargetPage(Math.max(1, Math.min(pageCount, Number(e.target.value) || 1)))
              }
              className="w-20 px-2 py-1 border border-slate-300 rounded bg-white"
            />
            <span className="text-slate-500">/ {pageCount}</span>
            <button
              type="button"
              disabled={formBusy || !activeDocId}
              onClick={() => void handleScan()}
              className="ml-auto inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md bg-emerald-700 text-white font-semibold hover:bg-emerald-800 disabled:opacity-50"
            >
              {formBusy ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : (
                <ScanSearch className="w-3.5 h-3.5" />
              )}
              {formBusy ? TR.formsDialogs.autoDetectScanning : TR.formsDialogs.autoDetectScanBtn}
            </button>
          </div>

          {items.length === 0 ? (
            <div className="border border-dashed border-slate-300 rounded-lg p-6 text-center text-slate-500">
              {TR.formsDialogs.autoDetectEmpty}
            </div>
          ) : (
            <div className="border border-slate-200 rounded-lg divide-y divide-slate-200 overflow-hidden">
              {items.map((item, idx) => (
                <div
                  key={`${item.page_number}-${idx}-${item.rect.join(',')}`}
                  className="p-2.5 flex items-center gap-2.5 bg-white hover:bg-slate-50"
                >
                  <input
                    type="checkbox"
                    checked={item.selected}
                    onChange={(e) =>
                      setItems((prev) =>
                        prev.map((p, i) =>
                          i === idx ? { ...p, selected: e.target.checked } : p,
                        ),
                      )
                    }
                    className="accent-emerald-700"
                  />
                  <div className="flex-1 grid grid-cols-2 gap-2">
                    <input
                      type="text"
                      value={item.suggested_name}
                      onChange={(e) =>
                        setItems((prev) =>
                          prev.map((p, i) =>
                            i === idx ? { ...p, suggested_name: e.target.value } : p,
                          ),
                        )
                      }
                      className="px-2 py-1 border border-slate-300 rounded text-[11px] font-mono"
                      placeholder={TR.formsDialogs.propName}
                    />
                    <input
                      type="text"
                      value={item.suggested_label}
                      onChange={(e) =>
                        setItems((prev) =>
                          prev.map((p, i) =>
                            i === idx ? { ...p, suggested_label: e.target.value } : p,
                          ),
                        )
                      }
                      className="px-2 py-1 border border-slate-300 rounded text-[11px]"
                      placeholder={TR.formsDialogs.propTooltip}
                    />
                  </div>
                  <div className="flex flex-col items-end gap-0.5 text-[10px] shrink-0">
                    <span className="px-1.5 py-0.5 rounded bg-cyan-100 text-cyan-900 font-semibold">
                      {formFieldKindLabelTr(item.kind)}
                    </span>
                    <span className="text-slate-500">
                      {formFormatKindLabelTr(item.suggested_format)} •{' '}
                      {TR.formsDialogs.autoDetectConfidence}: %{Math.round(item.confidence * 100)}
                    </span>
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>

        <div className="flex items-center justify-end gap-2 px-4 py-3 border-t border-slate-200 bg-slate-50">
          <button
            type="button"
            onClick={() => setFormAutoDetectDialogOpen(false)}
            className="px-3 py-1.5 rounded-md border border-slate-300 bg-white text-slate-700 text-xs font-medium hover:bg-slate-100"
          >
            {TR.pagesDialogs.common.close}
          </button>
          <button
            type="button"
            disabled={formBusy || selectedCount === 0}
            onClick={() => void handleApply()}
            className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md bg-blue-700 text-white text-xs font-semibold hover:bg-blue-800 disabled:opacity-50"
          >
            <Check className="w-3.5 h-3.5" />
            {TR.formsDialogs.autoDetectApplyBtn} ({selectedCount})
          </button>
        </div>
      </div>
    </div>
  );
};
