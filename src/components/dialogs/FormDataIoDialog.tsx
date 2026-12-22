import React, { useEffect, useState } from 'react';
import { Download, FolderOpen, Upload, X } from 'lucide-react';
import { TR } from '../../i18n/tr';
import { pickFormDataImportFile, pickSaveFilePath } from '../../lib/ipc';
import { useWorkspaceStore } from '../../state/workspaceStore';
import type { FormDataFormat, FormImportReport } from '../../types/pdf';

const FORMAT_OPTIONS: { value: FormDataFormat; ext: string; label: string }[] = [
  { value: 'Xfdf', ext: 'xfdf', label: 'XFDF (Adobe Standart XML)' },
  { value: 'Fdf', ext: 'fdf', label: 'FDF (PDF Form Veri Biçimi %FDF-1.2)' },
  { value: 'Xml', ext: 'xml', label: 'XML (UTF-8 Yapılandırılmış)' },
  { value: 'Csv', ext: 'csv', label: 'CSV (UTF-8 BOM Noktalı Virgül)' },
];

export const FormDataIoDialog: React.FC = () => {
  const {
    activeDocId,
    tabs,
    formDataIoDialogOpen,
    formDataIoMode,
    formBusy,
    openFormDataIoDialog,
    closeFormDataIoDialog,
    exportFormData,
    importFormData,
  } = useWorkspaceStore();

  const [format, setFormat] = useState<FormDataFormat>('Xfdf');
  const [importPath, setImportPath] = useState<string | null>(null);
  const [importReport, setImportReport] = useState<FormImportReport | null>(null);
  const [exportCount, setExportCount] = useState<number | null>(null);

  useEffect(() => {
    if (formDataIoDialogOpen) {
      setImportPath(null);
      setImportReport(null);
      setExportCount(null);
    }
  }, [formDataIoDialogOpen, formDataIoMode]);

  if (!formDataIoDialogOpen) return null;

  const activeTab = activeDocId ? tabs[activeDocId] : undefined;
  const baseName =
    activeTab?.summary.display_name.replace(/\.pdf$/i, '') || 'form_verisi';

  const handlePickImport = async () => {
    const p = await pickFormDataImportFile();
    if (p) {
      setImportPath(p);
      setImportReport(null);
      const lower = p.toLowerCase();
      if (lower.endsWith('.fdf')) setFormat('Fdf');
      else if (lower.endsWith('.xfdf')) setFormat('Xfdf');
      else if (lower.endsWith('.xml')) setFormat('Xml');
      else if (lower.endsWith('.csv')) setFormat('Csv');
    }
  };

  const handleRunImport = async () => {
    if (!importPath) return;
    const rep = await importFormData(importPath, format);
    if (rep) {
      setImportReport(rep);
    }
  };

  const handleRunExport = async () => {
    const opt = FORMAT_OPTIONS.find((o) => o.value === format) ?? FORMAT_OPTIONS[0];
    const savePath = await pickSaveFilePath(
      `${baseName}.${opt.ext}`,
      opt.label,
      [opt.ext],
    );
    if (!savePath) return;
    const cnt = await exportFormData(format, savePath);
    if (cnt !== null) {
      setExportCount(cnt);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/45 p-4">
      <div className="bg-white border border-slate-300 rounded-xl shadow-2xl w-full max-w-lg overflow-hidden flex flex-col">
        <div className="flex items-center justify-between px-4 py-3 border-b border-slate-200 bg-slate-50">
          <div className="flex items-center gap-2">
            {formDataIoMode === 'import' ? (
              <Upload className="w-4 h-4 text-blue-700" />
            ) : (
              <Download className="w-4 h-4 text-slate-700" />
            )}
            <h2 className="text-sm font-bold text-slate-900">
              {TR.formsDialogs.dataIoTitle}
            </h2>
          </div>
          <button
            type="button"
            onClick={closeFormDataIoDialog}
            className="p-1 rounded hover:bg-slate-200 text-slate-600"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="flex border-b border-slate-200 bg-slate-50 text-xs">
          <button
            type="button"
            onClick={() => openFormDataIoDialog('import')}
            className={`flex-1 py-2 font-semibold border-b-2 ${
              formDataIoMode === 'import'
                ? 'border-blue-600 text-blue-900 bg-white'
                : 'border-transparent text-slate-600'
            }`}
          >
            {TR.formsDialogs.dataIoTabImport}
          </button>
          <button
            type="button"
            onClick={() => openFormDataIoDialog('export')}
            className={`flex-1 py-2 font-semibold border-b-2 ${
              formDataIoMode === 'export'
                ? 'border-blue-600 text-blue-900 bg-white'
                : 'border-transparent text-slate-600'
            }`}
          >
            {TR.formsDialogs.dataIoTabExport}
          </button>
        </div>

        <div className="p-4 space-y-3 text-xs">
          <p className="text-slate-600">{TR.formsDialogs.dataIoSubtitle}</p>

          <label className="flex flex-col gap-1">
            <span className="font-semibold text-slate-700">
              {TR.formsDialogs.dataIoFormatLabel}
            </span>
            <select
              value={format}
              onChange={(e) => setFormat(e.target.value as FormDataFormat)}
              className="px-2 py-1.5 border border-slate-300 rounded bg-white"
            >
              {FORMAT_OPTIONS.map((opt) => (
                <option key={opt.value} value={opt.value}>
                  {opt.label}
                </option>
              ))}
            </select>
          </label>

          {formDataIoMode === 'import' ? (
            <div className="space-y-2.5">
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={() => void handlePickImport()}
                  className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded border border-slate-300 bg-slate-50 hover:bg-slate-100 font-medium text-slate-800"
                >
                  <FolderOpen className="w-3.5 h-3.5 text-amber-700" />
                  {TR.formsDialogs.dataIoSelectFileBtn}
                </button>
                <span className="truncate text-slate-600 flex-1 text-[11px]">
                  {importPath ?? '—'}
                </span>
              </div>

              {importReport && (
                <div className="p-2.5 rounded-lg border border-emerald-300 bg-emerald-50 text-emerald-950 space-y-1 text-[11px]">
                  <div>
                    {TR.formsDialogs.dataIoImportedCount}:{' '}
                    <strong>{importReport.fields_imported}</strong>
                  </div>
                  <div>
                    {TR.formsDialogs.dataIoUnmatchedCount}:{' '}
                    <strong>{importReport.fields_unmatched}</strong>
                  </div>
                  {importReport.warnings_tr.length > 0 && (
                    <div className="pt-1 text-amber-900">
                      <div className="font-semibold">
                        {TR.formsDialogs.dataIoWarningsTitle}:
                      </div>
                      <ul className="list-disc pl-4">
                        {importReport.warnings_tr.map((w, i) => (
                          <li key={i}>{w}</li>
                        ))}
                      </ul>
                    </div>
                  )}
                </div>
              )}
            </div>
          ) : (
            exportCount !== null && (
              <div className="p-2.5 rounded-lg border border-emerald-300 bg-emerald-50 text-emerald-950 text-[11px]">
                <strong>{exportCount}</strong> form alanı başarıyla dışa aktarıldı.
              </div>
            )
          )}
        </div>

        <div className="flex items-center justify-end gap-2 px-4 py-3 border-t border-slate-200 bg-slate-50">
          <button
            type="button"
            onClick={closeFormDataIoDialog}
            className="px-3 py-1.5 rounded-md border border-slate-300 bg-white text-slate-700 text-xs font-medium hover:bg-slate-100"
          >
            {TR.pagesDialogs.common.close}
          </button>
          {formDataIoMode === 'import' ? (
            <button
              type="button"
              disabled={formBusy || !activeDocId || !importPath}
              onClick={() => void handleRunImport()}
              className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md bg-blue-700 text-white text-xs font-semibold hover:bg-blue-800 disabled:opacity-50"
            >
              <Upload className="w-3.5 h-3.5" />
              {TR.formsDialogs.dataIoImportBtn}
            </button>
          ) : (
            <button
              type="button"
              disabled={formBusy || !activeDocId}
              onClick={() => void handleRunExport()}
              className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md bg-blue-700 text-white text-xs font-semibold hover:bg-blue-800 disabled:opacity-50"
            >
              <Download className="w-3.5 h-3.5" />
              {TR.formsDialogs.dataIoExportBtn}
            </button>
          )}
        </div>
      </div>
    </div>
  );
};
