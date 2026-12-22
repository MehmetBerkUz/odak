import React, { useEffect, useState } from 'react';
import { CheckCircle2, Layers, Loader2, X } from 'lucide-react';
import { TR } from '../../i18n/tr';
import { parseConvertPageRangePreview } from '../../lib/convertHelpers';
import { useWorkspaceStore } from '../../state/workspaceStore';
import type { FlattenOptions, FlattenReport } from '../../types/pdf';

export const FlattenPdfDialog: React.FC = () => {
  const {
    flattenDialogOpen,
    setFlattenDialogOpen,
    activeDocId,
    tabs,
    optimizeBusy,
    runFlattenOnActiveDocument,
  } = useWorkspaceStore();

  const tab = activeDocId ? tabs[activeDocId] : undefined;
  const totalPages = tab?.summary.page_count ?? 1;

  const [flattenAnnotations, setFlattenAnnotations] = useState(true);
  const [flattenStamps, setFlattenStamps] = useState(true);
  const [flattenFormFields, setFlattenFormFields] = useState(true);
  const [flattenOcgLayers, setFlattenOcgLayers] = useState(true);
  const [preserveLinks, setPreserveLinks] = useState(true);
  const [pageRange, setPageRange] = useState('');
  const [report, setReport] = useState<FlattenReport | null>(null);

  useEffect(() => {
    if (flattenDialogOpen) {
      setReport(null);
    }
  }, [flattenDialogOpen]);

  if (!flattenDialogOpen || !tab) return null;

  const rangeCheck = parseConvertPageRangePreview(pageRange, totalPages);
  const anythingSelected =
    flattenAnnotations || flattenStamps || flattenFormFields || flattenOcgLayers;

  const handleRun = async () => {
    if (!rangeCheck.valid || !anythingSelected) return;
    setReport(null);
    const opts: FlattenOptions = {
      flatten_annotations: flattenAnnotations,
      flatten_stamps: flattenStamps,
      flatten_form_fields: flattenFormFields,
      flatten_ocg_layers: flattenOcgLayers,
      preserve_links: preserveLinks,
      page_range: pageRange.trim() || null,
    };
    const rep = await runFlattenOnActiveDocument(opts);
    if (rep) setReport(rep);
  };

  return (
    <div className="fixed inset-0 z-50 bg-slate-900/45 flex items-center justify-center p-4">
      <div className="w-full max-w-xl bg-white rounded-lg border border-slate-300 shadow-xl overflow-hidden text-xs">
        <div className="flex items-center justify-between px-4 py-3 bg-slate-50 border-b border-slate-200">
          <div className="flex items-center gap-2 font-bold text-slate-900 text-sm">
            <Layers className="w-4 h-4 text-amber-700" />
            <span>{TR.optimizeDialogs.flattenTitle}</span>
          </div>
          <button
            type="button"
            onClick={() => setFlattenDialogOpen(false)}
            className="p-1 rounded hover:bg-slate-200 text-slate-600"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 space-y-3 max-h-[75vh] overflow-y-auto">
          <p className="text-slate-600">{TR.optimizeDialogs.flattenSubtitle}</p>

          <div className="p-3 rounded border border-slate-200 bg-slate-50/70 space-y-2">
            <label className="flex items-center gap-2 text-slate-800">
              <input
                type="checkbox"
                checked={flattenAnnotations}
                onChange={(e) => setFlattenAnnotations(e.target.checked)}
              />
              <span>{TR.optimizeDialogs.flattenAnnotations}</span>
            </label>
            <label className="flex items-center gap-2 text-slate-800">
              <input
                type="checkbox"
                checked={flattenStamps}
                onChange={(e) => setFlattenStamps(e.target.checked)}
              />
              <span>{TR.optimizeDialogs.flattenStamps}</span>
            </label>
            <label className="flex items-center gap-2 text-slate-800">
              <input
                type="checkbox"
                checked={flattenFormFields}
                onChange={(e) => setFlattenFormFields(e.target.checked)}
              />
              <span>{TR.optimizeDialogs.flattenFormFields}</span>
            </label>
            <label className="flex items-center gap-2 text-slate-800">
              <input
                type="checkbox"
                checked={flattenOcgLayers}
                onChange={(e) => setFlattenOcgLayers(e.target.checked)}
              />
              <span>{TR.optimizeDialogs.flattenOcgLayers}</span>
            </label>
            <label className="flex items-center gap-2 text-slate-700 pt-1 border-t border-slate-200">
              <input
                type="checkbox"
                checked={preserveLinks}
                onChange={(e) => setPreserveLinks(e.target.checked)}
              />
              <span>{TR.optimizeDialogs.preserveLinks}</span>
            </label>
          </div>

          <div>
            <label className="block font-semibold text-slate-800 mb-1">
              {TR.optimizeDialogs.flattenPageRangeHint}
            </label>
            <input
              type="text"
              value={pageRange}
              onChange={(e) => setPageRange(e.target.value)}
              placeholder={`1-${totalPages}`}
              className={`w-full px-2.5 py-1.5 rounded border bg-white ${
                rangeCheck.valid ? 'border-slate-300' : 'border-rose-500'
              }`}
            />
            {!rangeCheck.valid && rangeCheck.error && (
              <p className="text-rose-700 mt-1">{rangeCheck.error}</p>
            )}
          </div>

          {report && (
            <div className="p-3 rounded border border-emerald-300 bg-emerald-50 text-emerald-950 space-y-1.5">
              <div className="flex items-center gap-1.5 font-bold">
                <CheckCircle2 className="w-4 h-4 text-emerald-700" />
                <span>{TR.optimizeDialogs.flattenPagesModified}: {report.pages_modified}</span>
              </div>
              <div className="grid grid-cols-2 gap-2 text-[11px]">
                <div>
                  {TR.optimizeDialogs.flattenAnnotsCount}:{' '}
                  <strong>{report.annotations_flattened}</strong>
                </div>
                <div>
                  {TR.optimizeDialogs.flattenStampsCount}:{' '}
                  <strong>{report.stamps_flattened}</strong>
                </div>
                <div>
                  {TR.optimizeDialogs.flattenFormsCount}:{' '}
                  <strong>{report.form_fields_flattened}</strong>
                </div>
                <div>
                  {TR.optimizeDialogs.flattenLinksKept}:{' '}
                  <strong>{report.links_preserved}</strong>
                </div>
              </div>
            </div>
          )}
        </div>

        <div className="flex items-center justify-end gap-2 px-4 py-3 bg-slate-50 border-t border-slate-200">
          <button
            type="button"
            onClick={() => setFlattenDialogOpen(false)}
            className="px-3 py-1.5 rounded border border-slate-300 bg-white hover:bg-slate-100 text-slate-700 font-medium"
          >
            {TR.pagesDialogs.common.close}
          </button>
          <button
            type="button"
            disabled={optimizeBusy || !rangeCheck.valid || !anythingSelected}
            onClick={() => void handleRun()}
            className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded bg-amber-700 hover:bg-amber-800 disabled:opacity-50 text-white font-semibold"
          >
            {optimizeBusy ? (
              <Loader2 className="w-3.5 h-3.5 animate-spin" />
            ) : (
              <Layers className="w-3.5 h-3.5" />
            )}
            <span>
              {optimizeBusy ? TR.optimizeDialogs.flattenRunningBtn : TR.optimizeDialogs.flattenRunBtn}
            </span>
          </button>
        </div>
      </div>
    </div>
  );
};
