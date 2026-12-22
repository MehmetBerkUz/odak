import React, { useEffect, useState } from 'react';
import { AlertTriangle, CheckCircle2, Loader2, ScanText, X } from 'lucide-react';
import { TR } from '../../i18n/tr';
import {
  formatOcrConfidenceTr,
  parseConvertPageRangePreview,
} from '../../lib/convertHelpers';
import { useWorkspaceStore } from '../../state/workspaceStore';
import type { OcrLanguage, OcrOutputMode, OcrReport } from '../../types/pdf';

export const OcrDialog: React.FC = () => {
  const {
    ocrDialogOpen,
    setOcrDialogOpen,
    activeDocId,
    tabs,
    convertBusy,
    ocrStatus,
    refreshConvertCapabilities,
    runOcrOnActiveDocument,
  } = useWorkspaceStore();

  const tab = activeDocId ? tabs[activeDocId] : undefined;
  const totalPages = tab?.summary.page_count ?? 1;

  const [language, setLanguage] = useState<OcrLanguage>('TurEng');
  const [outputMode, setOutputMode] = useState<OcrOutputMode>('SearchableImage');
  const [dpi, setDpi] = useState(300);
  const [deskew, setDeskew] = useState(true);
  const [denoise, setDenoise] = useState(true);
  const [enhanceContrast, setEnhanceContrast] = useState(true);
  const [replaceDeskewed, setReplaceDeskewed] = useState(false);
  const [skipExisting, setSkipExisting] = useState(false);
  const [pageRange, setPageRange] = useState('');
  const [report, setReport] = useState<OcrReport | null>(null);

  useEffect(() => {
    if (ocrDialogOpen) {
      setReport(null);
      void refreshConvertCapabilities();
    }
  }, [ocrDialogOpen, refreshConvertCapabilities]);

  if (!ocrDialogOpen || !tab) return null;

  const rangeCheck = parseConvertPageRangePreview(pageRange, totalPages);
  const ready =
    ocrStatus === null ||
    (ocrStatus.tesseract_available && (ocrStatus.has_tur || ocrStatus.has_eng));

  const handleRun = async () => {
    if (!rangeCheck.valid) return;
    setReport(null);
    const rep = await runOcrOnActiveDocument({
      language,
      output_mode: outputMode,
      dpi,
      page_range: pageRange.trim() || null,
      deskew,
      denoise,
      enhance_contrast: enhanceContrast,
      skip_pages_with_existing_text: skipExisting,
      replace_with_deskewed_image: replaceDeskewed && deskew,
    });
    if (rep) setReport(rep);
  };

  return (
    <div className="fixed inset-0 z-50 bg-slate-900/45 flex items-center justify-center p-4">
      <div className="w-full max-w-2xl bg-white rounded-lg border border-slate-300 shadow-xl overflow-hidden text-xs">
        <div className="flex items-center justify-between px-4 py-3 bg-slate-50 border-b border-slate-200">
          <div className="flex items-center gap-2 font-bold text-slate-900 text-sm">
            <ScanText className="w-4 h-4 text-purple-700" />
            <span>{TR.convertDialogs.ocrTitle}</span>
          </div>
          <button
            type="button"
            onClick={() => setOcrDialogOpen(false)}
            className="p-1 rounded hover:bg-slate-200 text-slate-600"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 space-y-3 max-h-[75vh] overflow-y-auto">
          <p className="text-slate-600">{TR.convertDialogs.ocrSubtitle}</p>

          {ocrStatus && (
            <div
              className={`flex items-center justify-between px-3 py-2 rounded border ${
                ready
                  ? 'border-emerald-300 bg-emerald-50 text-emerald-900'
                  : 'border-amber-300 bg-amber-50 text-amber-900'
              }`}
            >
              <div className="flex items-center gap-2 font-medium">
                {ready ? (
                  <CheckCircle2 className="w-4 h-4 shrink-0" />
                ) : (
                  <AlertTriangle className="w-4 h-4 shrink-0" />
                )}
                <span>
                  {ready ? TR.convertDialogs.ocrReadyBadge : TR.convertDialogs.ocrMissingBadge}
                  {ocrStatus.tesseract_version ? ` · ${ocrStatus.tesseract_version}` : ''}
                </span>
              </div>
              <div className="flex items-center gap-1.5 text-[11px] font-mono">
                <span
                  className={`px-1.5 py-0.5 rounded ${
                    ocrStatus.has_tur ? 'bg-emerald-100 text-emerald-900' : 'bg-rose-100 text-rose-800'
                  }`}
                >
                  tur: {ocrStatus.has_tur ? 'OK' : 'Yok'}
                </span>
                <span
                  className={`px-1.5 py-0.5 rounded ${
                    ocrStatus.has_eng ? 'bg-emerald-100 text-emerald-900' : 'bg-rose-100 text-rose-800'
                  }`}
                >
                  eng: {ocrStatus.has_eng ? 'OK' : 'Yok'}
                </span>
              </div>
            </div>
          )}

          <div className="grid grid-cols-2 gap-3">
            <label className="space-y-1">
              <span className="font-semibold text-slate-800 block">
                {TR.convertDialogs.ocrLanguageLabel}
              </span>
              <select
                value={language}
                onChange={(e) => setLanguage(e.target.value as OcrLanguage)}
                className="w-full border border-slate-300 rounded px-2 py-1 bg-white"
              >
                <option value="TurEng">{TR.convertDialogs.ocrLangTurEng}</option>
                <option value="Tur">{TR.convertDialogs.ocrLangTur}</option>
                <option value="Eng">{TR.convertDialogs.ocrLangEng}</option>
              </select>
            </label>
            <label className="space-y-1">
              <span className="font-semibold text-slate-800 block">
                {TR.convertDialogs.imgDpiLabel}
              </span>
              <select
                value={dpi}
                onChange={(e) => setDpi(Number(e.target.value))}
                className="w-full border border-slate-300 rounded px-2 py-1 bg-white"
              >
                <option value={150}>150 DPI (Hızlı)</option>
                <option value={200}>200 DPI</option>
                <option value={300}>300 DPI (Önerilen)</option>
                <option value={400}>400 DPI (Küçük Punto)</option>
              </select>
            </label>
          </div>

          <div className="space-y-1.5 p-3 rounded border border-slate-200 bg-slate-50">
            <div className="font-semibold text-slate-800">{TR.convertDialogs.ocrModeLabel}</div>
            <label className="flex items-start gap-2 cursor-pointer">
              <input
                type="radio"
                checked={outputMode === 'SearchableImage'}
                onChange={() => setOutputMode('SearchableImage')}
                className="mt-0.5"
              />
              <span>{TR.convertDialogs.ocrModeSearchable}</span>
            </label>
            <label className="flex items-start gap-2 cursor-pointer">
              <input
                type="radio"
                checked={outputMode === 'EditableText'}
                onChange={() => setOutputMode('EditableText')}
                className="mt-0.5"
              />
              <span>{TR.convertDialogs.ocrModeEditable}</span>
            </label>
          </div>

          <div className="space-y-1.5 p-3 rounded border border-slate-200 bg-slate-50">
            <div className="font-semibold text-slate-800">
              {TR.convertDialogs.ocrPreprocessLabel}
            </div>
            <label className="flex items-center gap-2 cursor-pointer">
              <input
                type="checkbox"
                checked={deskew}
                onChange={(e) => setDeskew(e.target.checked)}
              />
              <span>{TR.convertDialogs.ocrDeskew}</span>
            </label>
            {deskew && outputMode === 'SearchableImage' && (
              <label className="flex items-center gap-2 pl-5 cursor-pointer">
                <input
                  type="checkbox"
                  checked={replaceDeskewed}
                  onChange={(e) => setReplaceDeskewed(e.target.checked)}
                />
                <span>{TR.convertDialogs.ocrReplaceDeskewed}</span>
              </label>
            )}
            <label className="flex items-center gap-2 cursor-pointer">
              <input
                type="checkbox"
                checked={denoise}
                onChange={(e) => setDenoise(e.target.checked)}
              />
              <span>{TR.convertDialogs.ocrDenoise}</span>
            </label>
            <label className="flex items-center gap-2 cursor-pointer">
              <input
                type="checkbox"
                checked={enhanceContrast}
                onChange={(e) => setEnhanceContrast(e.target.checked)}
              />
              <span>{TR.convertDialogs.ocrContrast}</span>
            </label>
            <label className="flex items-center gap-2 pt-1 cursor-pointer">
              <input
                type="checkbox"
                checked={skipExisting}
                onChange={(e) => setSkipExisting(e.target.checked)}
              />
              <span>{TR.convertDialogs.ocrSkipExisting}</span>
            </label>
          </div>

          <div className="space-y-1">
            <span className="font-semibold text-slate-800 block">
              {TR.convertDialogs.scopeRange} (boş = tümü, {totalPages} sayfa)
            </span>
            <input
              type="text"
              value={pageRange}
              onChange={(e) => setPageRange(e.target.value)}
              placeholder="Örn: 1-3, 5 (veya boş bırakın)"
              className="w-full px-2.5 py-1 border border-slate-300 rounded"
            />
            {!rangeCheck.valid && <p className="text-rose-700 font-medium">{rangeCheck.error}</p>}
          </div>

          {report && (
            <div className="p-3 rounded border border-emerald-300 bg-emerald-50 text-emerald-950 space-y-1.5">
              <div className="flex flex-wrap gap-4 font-semibold">
                <span>
                  {TR.convertDialogs.ocrResultPages}: {report.pages_processed}
                </span>
                <span>
                  {TR.convertDialogs.ocrResultSkipped}: {report.pages_skipped}
                </span>
                <span>
                  {TR.convertDialogs.ocrResultWords}: {report.total_words}
                </span>
                <span>
                  {TR.convertDialogs.ocrResultConf}:{' '}
                  {formatOcrConfidenceTr(report.average_confidence)}
                </span>
              </div>
              {report.detected_skew_angles.length > 0 && (
                <div className="text-[11px]">
                  {TR.convertDialogs.ocrResultSkew}:{' '}
                  {report.detected_skew_angles
                    .map(([p, deg]) => `S${p}: ${deg.toFixed(1).replace('.', ',')}°`)
                    .join(' · ')}
                </div>
              )}
              {report.sample_text && (
                <div className="text-[11px] text-slate-700 bg-white/80 rounded p-1.5 border border-emerald-200 max-h-20 overflow-y-auto">
                  {report.sample_text}
                </div>
              )}
            </div>
          )}
        </div>

        <div className="flex items-center justify-end gap-2 px-4 py-3 bg-slate-50 border-t border-slate-200">
          <button
            type="button"
            onClick={() => setOcrDialogOpen(false)}
            className="px-3 py-1.5 rounded border border-slate-300 text-slate-700 hover:bg-slate-100"
          >
            {TR.pagesDialogs.common.close}
          </button>
          <button
            type="button"
            disabled={convertBusy || !rangeCheck.valid || !ready}
            onClick={() => void handleRun()}
            className="inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded bg-purple-700 text-white font-semibold hover:bg-purple-800 disabled:opacity-50"
          >
            {convertBusy && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
            <span>
              {convertBusy ? TR.convertDialogs.ocrRunningBtn : TR.convertDialogs.ocrRunBtn}
            </span>
          </button>
        </div>
      </div>
    </div>
  );
};
