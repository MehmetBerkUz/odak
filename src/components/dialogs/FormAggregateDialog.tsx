import React, { useEffect, useState } from 'react';
import { FileSpreadsheet, FolderPlus, Loader2, Trash2, X } from 'lucide-react';
import { TR } from '../../i18n/tr';
import { pickMultiPdfFiles, pickSaveFilePath } from '../../lib/ipc';
import { useWorkspaceStore } from '../../state/workspaceStore';
import type { FormAggregateFormat, FormAggregationReport } from '../../types/pdf';

export const FormAggregateDialog: React.FC = () => {
  const {
    formAggregateDialogOpen,
    formBusy,
    setFormAggregateDialogOpen,
    aggregateFormsSpreadsheet,
  } = useWorkspaceStore();

  const [paths, setPaths] = useState<string[]>([]);
  const [format, setFormat] = useState<FormAggregateFormat>('Xlsx');
  const [parseTrNumbers, setParseTrNumbers] = useState(true);
  const [includeFilename, setIncludeFilename] = useState(true);
  const [csvDelimiter, setCsvDelimiter] = useState(';');
  const [report, setReport] = useState<FormAggregationReport | null>(null);

  useEffect(() => {
    if (!formAggregateDialogOpen) return;
    setReport(null);
  }, [formAggregateDialogOpen]);

  if (!formAggregateDialogOpen) return null;

  const handleAddFiles = async () => {
    const picked = await pickMultiPdfFiles();
    if (picked.length === 0) return;
    setPaths((prev) => {
      const set = new Set(prev);
      for (const p of picked) set.add(p);
      return Array.from(set);
    });
    setReport(null);
  };

  const handleRun = async () => {
    if (paths.length === 0) return;
    const ext = format === 'Xlsx' ? 'xlsx' : 'csv';
    const label =
      format === 'Xlsx'
        ? TR.formsDialogs.aggregateFormatXlsx
        : TR.formsDialogs.aggregateFormatCsv;
    const savePath = await pickSaveFilePath(`form_verileri_toplu.${ext}`, label, [ext]);
    if (!savePath) return;

    const res = await aggregateFormsSpreadsheet(paths, savePath, {
      format,
      parse_turkish_numbers: parseTrNumbers,
      csv_delimiter: csvDelimiter,
      include_source_filename: includeFilename,
    });
    if (res) {
      setReport(res);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/45 p-4">
      <div className="bg-white border border-slate-300 rounded-xl shadow-2xl w-full max-w-2xl max-h-[85vh] flex flex-col overflow-hidden">
        <div className="flex items-center justify-between px-4 py-3 border-b border-slate-200 bg-slate-50">
          <div className="flex items-center gap-2">
            <FileSpreadsheet className="w-4 h-4 text-emerald-800" />
            <h2 className="text-sm font-bold text-slate-900">
              {TR.formsDialogs.aggregateTitle}
            </h2>
          </div>
          <button
            type="button"
            onClick={() => setFormAggregateDialogOpen(false)}
            className="p-1 rounded hover:bg-slate-200 text-slate-600"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 space-y-3 overflow-y-auto flex-1 text-xs">
          <p className="text-slate-600">{TR.formsDialogs.aggregateSubtitle}</p>

          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => void handleAddFiles()}
              className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded bg-emerald-700 text-white font-semibold hover:bg-emerald-800"
            >
              <FolderPlus className="w-3.5 h-3.5" />
              {TR.formsDialogs.aggregateAddFilesBtn}
            </button>
            {paths.length > 0 && (
              <button
                type="button"
                onClick={() => {
                  setPaths([]);
                  setReport(null);
                }}
                className="inline-flex items-center gap-1 px-2.5 py-1.5 rounded border border-slate-300 bg-white text-slate-700 hover:bg-slate-100"
              >
                <Trash2 className="w-3.5 h-3.5" />
                {TR.formsDialogs.aggregateClearListBtn}
              </button>
            )}
            <span className="ml-auto text-slate-500 font-medium">
              {paths.length} dosya seçildi
            </span>
          </div>

          <div className="border border-slate-200 rounded-lg max-h-40 overflow-y-auto divide-y divide-slate-100 bg-slate-50">
            {paths.length === 0 ? (
              <div className="p-4 text-center text-slate-500">
                {TR.formsDialogs.aggregateNoFiles}
              </div>
            ) : (
              paths.map((p) => (
                <div key={p} className="px-3 py-1.5 flex items-center gap-2 bg-white">
                  <span className="truncate flex-1 font-mono text-[11px] text-slate-800">
                    {p}
                  </span>
                  <button
                    type="button"
                    onClick={() => setPaths((prev) => prev.filter((item) => item !== p))}
                    className="p-1 text-slate-400 hover:text-rose-600"
                  >
                    <X className="w-3.5 h-3.5" />
                  </button>
                </div>
              ))
            )}
          </div>

          <div className="grid grid-cols-2 gap-3 p-3 rounded-lg bg-slate-50 border border-slate-200">
            <label className="flex flex-col gap-1">
              <span className="font-semibold text-slate-700">
                {TR.formsDialogs.aggregateFormatLabel}
              </span>
              <select
                value={format}
                onChange={(e) => setFormat(e.target.value as FormAggregateFormat)}
                className="px-2 py-1.5 border border-slate-300 rounded bg-white"
              >
                <option value="Xlsx">{TR.formsDialogs.aggregateFormatXlsx}</option>
                <option value="Csv">{TR.formsDialogs.aggregateFormatCsv}</option>
              </select>
            </label>

            {format === 'Csv' && (
              <label className="flex flex-col gap-1">
                <span className="font-semibold text-slate-700">
                  {TR.formsDialogs.aggregateCsvDelimiter}
                </span>
                <select
                  value={csvDelimiter}
                  onChange={(e) => setCsvDelimiter(e.target.value)}
                  className="px-2 py-1.5 border border-slate-300 rounded bg-white"
                >
                  <option value=";">Noktalı Virgül (;) — Türkiye Excel uyumlu</option>
                  <option value=",">Virgül (,)</option>
                </select>
              </label>
            )}

            <div className="col-span-2 flex flex-col gap-1.5">
              <label className="inline-flex items-center gap-2">
                <input
                  type="checkbox"
                  checked={parseTrNumbers}
                  onChange={(e) => setParseTrNumbers(e.target.checked)}
                />
                {TR.formsDialogs.aggregateParseTrNumbers}
              </label>
              <label className="inline-flex items-center gap-2">
                <input
                  type="checkbox"
                  checked={includeFilename}
                  onChange={(e) => setIncludeFilename(e.target.checked)}
                />
                {TR.formsDialogs.aggregateIncludeFilename}
              </label>
            </div>
          </div>

          {report && (
            <div className="p-3 rounded-lg border border-emerald-300 bg-emerald-50 text-emerald-950 space-y-1 text-[11px]">
              <div className="font-bold">{TR.formsDialogs.aggregateDoneTitle}</div>
              <div>
                İşlenen form: <strong>{report.files_processed}</strong> • Atlanan:{' '}
                <strong>{report.files_skipped}</strong> • Sütun:{' '}
                <strong>{report.columns_count}</strong> • Satır:{' '}
                <strong>{report.rows_exported}</strong>
              </div>
              <div className="font-mono text-[10px] truncate">{report.output_path}</div>
              {report.warnings_tr.length > 0 && (
                <ul className="list-disc pl-4 text-amber-900 pt-1">
                  {report.warnings_tr.map((w, i) => (
                    <li key={i}>{w}</li>
                  ))}
                </ul>
              )}
            </div>
          )}
        </div>

        <div className="flex items-center justify-end gap-2 px-4 py-3 border-t border-slate-200 bg-slate-50">
          <button
            type="button"
            onClick={() => setFormAggregateDialogOpen(false)}
            className="px-3 py-1.5 rounded-md border border-slate-300 bg-white text-slate-700 text-xs font-medium hover:bg-slate-100"
          >
            {TR.pagesDialogs.common.close}
          </button>
          <button
            type="button"
            disabled={formBusy || paths.length === 0}
            onClick={() => void handleRun()}
            className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md bg-emerald-700 text-white text-xs font-semibold hover:bg-emerald-800 disabled:opacity-50"
          >
            {formBusy ? (
              <Loader2 className="w-3.5 h-3.5 animate-spin" />
            ) : (
              <FileSpreadsheet className="w-3.5 h-3.5" />
            )}
            {formBusy ? TR.formsDialogs.aggregateRunning : TR.formsDialogs.aggregateRunBtn}
          </button>
        </div>
      </div>
    </div>
  );
};
