import React, { useEffect, useState } from 'react';
import {
  AlertTriangle,
  CheckCircle2,
  FolderOpen,
  Loader2,
  Printer,
  Save,
  ShieldCheck,
  X,
} from 'lucide-react';
import { TR } from '../../i18n/tr';
import { pickIccProfilePath, pickSavePdfPath } from '../../lib/ipc';
import { useWorkspaceStore } from '../../state/workspaceStore';
import type {
  ColorRenderingIntent,
  PdfAConformance,
  PdfXConformance,
  StandardConversionReport,
} from '../../types/pdf';

export const StandardsConvertDialog: React.FC = () => {
  const {
    standardsDialogOpen,
    standardsDialogMode,
    setStandardsDialogOpen,
    openStandardsDialog,
    activeDocId,
    tabs,
    optimizeBusy,
    iccStatus,
    refreshIccStatus,
    runConvertPdfAOnActiveDocument,
    runConvertPdfXOnActiveDocument,
  } = useWorkspaceStore();

  const tab = activeDocId ? tabs[activeDocId] : undefined;
  const displayName = tab?.summary.display_name ?? 'belge.pdf';

  // PDF/A
  const [pdfAConf, setPdfAConf] = useState<PdfAConformance>('PdfA1b');
  const [pdfAFlattenAnnots, setPdfAFlattenAnnots] = useState(false);
  const [pdfAFlattenForms, setPdfAFlattenForms] = useState(true);
  const [pdfAFlattenOcg, setPdfAFlattenOcg] = useState(true);
  const [pdfAEmbedFonts, setPdfAEmbedFonts] = useState(true);

  // PDF/X
  const [pdfXConf, setPdfXConf] = useState<PdfXConformance>('PdfX1a');
  const [intent, setIntent] = useState<ColorRenderingIntent>('Perceptual');
  const [convertRgbToCmyk, setConvertRgbToCmyk] = useState(true);
  const [flattenTransp, setFlattenTransp] = useState(true);
  const [flattenFormsAnnots, setFlattenFormsAnnots] = useState(true);
  const [bleedMm, setBleedMm] = useState(3);
  const [outputConditionId, setOutputConditionId] = useState('FOGRA39');
  const [customCmykIcc, setCustomCmykIcc] = useState<string | null>(null);

  const [report, setReport] = useState<StandardConversionReport | null>(null);

  useEffect(() => {
    if (standardsDialogOpen) {
      setReport(null);
      void refreshIccStatus();
    }
  }, [standardsDialogOpen, standardsDialogMode, refreshIccStatus]);

  if (!standardsDialogOpen || !tab) return null;

  const iccReady = iccStatus === null || (iccStatus.srgb_available && iccStatus.cmyk_available);

  const handleBrowseCustomIcc = async () => {
    const chosen = await pickIccProfilePath();
    if (chosen) setCustomCmykIcc(chosen);
  };

  const handleConvert = async (saveCopy: boolean) => {
    const stem = displayName.replace(/\.pdf$/i, '') || 'belge';
    let outPath: string | null = null;
    if (saveCopy) {
      const suffix = standardsDialogMode === 'pdfa' ? 'pdfa' : 'pdfx_cmyk';
      outPath = await pickSavePdfPath(`${stem}_${suffix}.pdf`);
      if (!outPath) return;
    }
    setReport(null);
    if (standardsDialogMode === 'pdfa') {
      const rep = await runConvertPdfAOnActiveDocument(
        {
          conformance: pdfAConf,
          flatten_annotations: pdfAFlattenAnnots,
          flatten_form_fields: pdfAFlattenForms,
          flatten_ocg_layers: pdfAFlattenOcg || pdfAConf === 'PdfA1b',
          embed_standard_fonts: pdfAEmbedFonts,
          custom_srgb_icc_path: null,
        },
        outPath,
      );
      if (rep) setReport(rep);
    } else {
      const rep = await runConvertPdfXOnActiveDocument(
        {
          conformance: pdfXConf,
          rendering_intent: intent,
          convert_rgb_to_cmyk: convertRgbToCmyk || pdfXConf === 'PdfX1a',
          flatten_transparency: flattenTransp || pdfXConf !== 'PdfX4',
          flatten_annotations_and_forms: flattenFormsAnnots,
          bleed_mm: Math.max(0, Math.min(25, bleedMm)),
          output_condition_id: outputConditionId.trim() || 'FOGRA39',
          custom_cmyk_icc_path: customCmykIcc,
        },
        outPath,
      );
      if (rep) setReport(rep);
    }
  };

  return (
    <div className="fixed inset-0 z-50 bg-slate-900/45 flex items-center justify-center p-4">
      <div className="w-full max-w-2xl bg-white rounded-lg border border-slate-300 shadow-xl overflow-hidden text-xs">
        <div className="flex items-center justify-between px-4 py-3 bg-slate-50 border-b border-slate-200">
          <div className="flex items-center gap-2 font-bold text-slate-900 text-sm">
            {standardsDialogMode === 'pdfa' ? (
              <ShieldCheck className="w-4 h-4 text-blue-700" />
            ) : (
              <Printer className="w-4 h-4 text-rose-700" />
            )}
            <span>{TR.optimizeDialogs.standardsTitle}</span>
          </div>
          <button
            type="button"
            onClick={() => setStandardsDialogOpen(false)}
            className="p-1 rounded hover:bg-slate-200 text-slate-600"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 space-y-3 max-h-[75vh] overflow-y-auto">
          <p className="text-slate-600">{TR.optimizeDialogs.standardsSubtitle}</p>

          <div className="grid grid-cols-2 gap-2">
            <button
              type="button"
              onClick={() => openStandardsDialog('pdfa')}
              className={`px-3 py-2 rounded border font-semibold transition flex items-center justify-center gap-2 ${
                standardsDialogMode === 'pdfa'
                  ? 'border-blue-600 bg-blue-50 text-blue-900'
                  : 'border-slate-300 bg-white text-slate-700 hover:bg-slate-50'
              }`}
            >
              <ShieldCheck className="w-4 h-4" />
              <span>{TR.optimizeDialogs.modePdfA}</span>
            </button>
            <button
              type="button"
              onClick={() => openStandardsDialog('pdfx')}
              className={`px-3 py-2 rounded border font-semibold transition flex items-center justify-center gap-2 ${
                standardsDialogMode === 'pdfx'
                  ? 'border-rose-600 bg-rose-50 text-rose-900'
                  : 'border-slate-300 bg-white text-slate-700 hover:bg-slate-50'
              }`}
            >
              <Printer className="w-4 h-4" />
              <span>{TR.optimizeDialogs.modePdfX}</span>
            </button>
          </div>

          {iccStatus && (
            <div
              className={`flex items-center justify-between px-3 py-2 rounded border ${
                iccReady
                  ? 'border-emerald-300 bg-emerald-50 text-emerald-900'
                  : 'border-amber-300 bg-amber-50 text-amber-900'
              }`}
            >
              <div className="flex items-center gap-1.5 font-semibold">
                {iccReady ? (
                  <CheckCircle2 className="w-4 h-4 text-emerald-700" />
                ) : (
                  <AlertTriangle className="w-4 h-4 text-amber-700" />
                )}
                <span>
                  {iccReady ? TR.optimizeDialogs.iccStatusReady : TR.optimizeDialogs.iccStatusMissing}
                </span>
              </div>
              <span className="text-[11px] opacity-80">
                {iccStatus.srgb_name ?? 'sRGB'} · {iccStatus.cmyk_name ?? 'CMYK'}
              </span>
            </div>
          )}

          {standardsDialogMode === 'pdfa' ? (
            <div className="p-3 rounded border border-slate-200 bg-slate-50/70 space-y-2.5">
              <div>
                <label className="block font-semibold text-slate-800 mb-1">
                  {TR.optimizeDialogs.pdfAConformanceLabel}
                </label>
                <select
                  value={pdfAConf}
                  onChange={(e) => setPdfAConf(e.target.value as PdfAConformance)}
                  className="w-full px-2.5 py-1.5 rounded border border-slate-300 bg-white"
                >
                  <option value="PdfA1b">{TR.optimizeDialogs.pdfA1bOpt}</option>
                  <option value="PdfA2b">{TR.optimizeDialogs.pdfA2bOpt}</option>
                  <option value="PdfA2u">{TR.optimizeDialogs.pdfA2uOpt}</option>
                  <option value="PdfA3b">{TR.optimizeDialogs.pdfA3bOpt}</option>
                </select>
              </div>
              <label className="flex items-center gap-2 text-slate-800">
                <input
                  type="checkbox"
                  checked={pdfAEmbedFonts}
                  onChange={(e) => setPdfAEmbedFonts(e.target.checked)}
                />
                <span>{TR.optimizeDialogs.pdfAEmbedFonts}</span>
              </label>
              <label className="flex items-center gap-2 text-slate-800">
                <input
                  type="checkbox"
                  checked={pdfAFlattenForms}
                  onChange={(e) => setPdfAFlattenForms(e.target.checked)}
                />
                <span>{TR.optimizeDialogs.pdfAFlattenForms}</span>
              </label>
              <label className="flex items-center gap-2 text-slate-800">
                <input
                  type="checkbox"
                  checked={pdfAFlattenOcg || pdfAConf === 'PdfA1b'}
                  disabled={pdfAConf === 'PdfA1b'}
                  onChange={(e) => setPdfAFlattenOcg(e.target.checked)}
                />
                <span>{TR.optimizeDialogs.pdfAFlattenOcg}</span>
              </label>
              <label className="flex items-center gap-2 text-slate-800">
                <input
                  type="checkbox"
                  checked={pdfAFlattenAnnots}
                  onChange={(e) => setPdfAFlattenAnnots(e.target.checked)}
                />
                <span>{TR.optimizeDialogs.pdfAFlattenAnnots}</span>
              </label>
            </div>
          ) : (
            <div className="p-3 rounded border border-slate-200 bg-slate-50/70 space-y-2.5">
              <div className="grid grid-cols-2 gap-2.5">
                <div>
                  <label className="block font-semibold text-slate-800 mb-1">
                    {TR.optimizeDialogs.pdfXConformanceLabel}
                  </label>
                  <select
                    value={pdfXConf}
                    onChange={(e) => setPdfXConf(e.target.value as PdfXConformance)}
                    className="w-full px-2 py-1.5 rounded border border-slate-300 bg-white"
                  >
                    <option value="PdfX1a">{TR.optimizeDialogs.pdfX1aOpt}</option>
                    <option value="PdfX3">{TR.optimizeDialogs.pdfX3Opt}</option>
                    <option value="PdfX4">{TR.optimizeDialogs.pdfX4Opt}</option>
                  </select>
                </div>
                <div>
                  <label className="block font-semibold text-slate-800 mb-1">
                    {TR.optimizeDialogs.renderingIntentLabel}
                  </label>
                  <select
                    value={intent}
                    onChange={(e) => setIntent(e.target.value as ColorRenderingIntent)}
                    className="w-full px-2 py-1.5 rounded border border-slate-300 bg-white"
                  >
                    <option value="Perceptual">{TR.optimizeDialogs.intentPerceptual}</option>
                    <option value="RelativeColorimetric">{TR.optimizeDialogs.intentRelative}</option>
                    <option value="Saturation">{TR.optimizeDialogs.intentSaturation}</option>
                    <option value="AbsoluteColorimetric">{TR.optimizeDialogs.intentAbsolute}</option>
                  </select>
                </div>
              </div>

              <div className="grid grid-cols-2 gap-2.5">
                <div>
                  <label className="block font-semibold text-slate-800 mb-1">
                    {TR.optimizeDialogs.bleedMmLabel}
                  </label>
                  <input
                    type="number"
                    min={0}
                    max={25}
                    step={0.5}
                    value={bleedMm}
                    onChange={(e) => setBleedMm(Number(e.target.value) || 0)}
                    className="w-full px-2 py-1.5 rounded border border-slate-300 bg-white"
                  />
                </div>
                <div>
                  <label className="block font-semibold text-slate-800 mb-1">
                    {TR.optimizeDialogs.outputConditionLabel}
                  </label>
                  <input
                    type="text"
                    value={outputConditionId}
                    onChange={(e) => setOutputConditionId(e.target.value)}
                    className="w-full px-2 py-1.5 rounded border border-slate-300 bg-white"
                  />
                </div>
              </div>

              <div className="space-y-1.5 pt-1">
                <label className="flex items-center gap-2 text-slate-800">
                  <input
                    type="checkbox"
                    checked={convertRgbToCmyk || pdfXConf === 'PdfX1a'}
                    disabled={pdfXConf === 'PdfX1a'}
                    onChange={(e) => setConvertRgbToCmyk(e.target.checked)}
                  />
                  <span>{TR.optimizeDialogs.convertRgbToCmyk}</span>
                </label>
                <label className="flex items-center gap-2 text-slate-800">
                  <input
                    type="checkbox"
                    checked={flattenTransp || pdfXConf !== 'PdfX4'}
                    disabled={pdfXConf !== 'PdfX4'}
                    onChange={(e) => setFlattenTransp(e.target.checked)}
                  />
                  <span>{TR.optimizeDialogs.flattenTransparency}</span>
                </label>
                <label className="flex items-center gap-2 text-slate-800">
                  <input
                    type="checkbox"
                    checked={flattenFormsAnnots}
                    onChange={(e) => setFlattenFormsAnnots(e.target.checked)}
                  />
                  <span>{TR.optimizeDialogs.flattenFormsAndAnnots}</span>
                </label>
              </div>

              <div className="pt-1 border-t border-slate-200 flex items-center justify-between gap-2">
                <div className="truncate text-[11px] text-slate-600">
                  <span className="font-semibold text-slate-800">
                    {TR.optimizeDialogs.customIccLabel}:{' '}
                  </span>
                  {customCmykIcc ?? TR.optimizeDialogs.customIccDefault}
                </div>
                <div className="flex items-center gap-1.5 shrink-0">
                  {customCmykIcc && (
                    <button
                      type="button"
                      onClick={() => setCustomCmykIcc(null)}
                      className="px-2 py-1 rounded border border-slate-300 bg-white hover:bg-slate-100"
                    >
                      {TR.optimizeDialogs.customIccClear}
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={() => void handleBrowseCustomIcc()}
                    className="inline-flex items-center gap-1 px-2.5 py-1 rounded border border-slate-300 bg-white hover:bg-slate-100 font-medium"
                  >
                    <FolderOpen className="w-3.5 h-3.5 text-slate-600" />
                    <span>{TR.optimizeDialogs.customIccBrowse}</span>
                  </button>
                </div>
              </div>
            </div>
          )}

          {report && (
            <div
              className={`p-3 rounded border space-y-1.5 ${
                report.preflight_after.passed
                  ? 'border-emerald-300 bg-emerald-50 text-emerald-950'
                  : 'border-amber-300 bg-amber-50 text-amber-950'
              }`}
            >
              <div className="flex items-center justify-between font-bold">
                <span>{report.standard_label_tr}</span>
                <span>
                  {report.preflight_after.passed
                    ? TR.optimizeDialogs.preflightPassedBadge
                    : TR.optimizeDialogs.preflightFailedBadge}
                </span>
              </div>
              {report.actions_applied_tr.length > 0 && (
                <ul className="list-disc pl-4 text-[11px] space-y-0.5">
                  {report.actions_applied_tr.map((act, idx) => (
                    <li key={idx}>{act}</li>
                  ))}
                </ul>
              )}
            </div>
          )}
        </div>

        <div className="flex items-center justify-end gap-2 px-4 py-3 bg-slate-50 border-t border-slate-200">
          <button
            type="button"
            onClick={() => setStandardsDialogOpen(false)}
            className="px-3 py-1.5 rounded border border-slate-300 bg-white hover:bg-slate-100 text-slate-700 font-medium"
          >
            {TR.pagesDialogs.common.close}
          </button>
          <button
            type="button"
            disabled={optimizeBusy}
            onClick={() => void handleConvert(false)}
            className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded bg-slate-800 hover:bg-slate-900 disabled:opacity-50 text-white font-semibold"
          >
            {optimizeBusy ? (
              <Loader2 className="w-3.5 h-3.5 animate-spin" />
            ) : (
              <ShieldCheck className="w-3.5 h-3.5" />
            )}
            <span>
              {optimizeBusy
                ? TR.optimizeDialogs.convertingBtn
                : TR.optimizeDialogs.convertInPlaceBtn}
            </span>
          </button>
          <button
            type="button"
            disabled={optimizeBusy}
            onClick={() => void handleConvert(true)}
            className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded bg-blue-700 hover:bg-blue-800 disabled:opacity-50 text-white font-semibold"
          >
            <Save className="w-3.5 h-3.5" />
            <span>{TR.optimizeDialogs.convertSaveAsBtn}</span>
          </button>
        </div>
      </div>
    </div>
  );
};
