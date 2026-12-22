import React, { useEffect, useState } from 'react';
import {
  AlertCircle,
  AlertTriangle,
  CheckCircle2,
  FileCode2,
  Info,
  Loader2,
  Play,
  Wrench,
  X,
} from 'lucide-react';
import { TR } from '../../i18n/tr';
import { pickSaveFilePath } from '../../lib/ipc';
import {
  preflightCategoryLabelTr,
  preflightProfileLabelTr,
  preflightSeverityLabelTr,
} from '../../lib/optimizeHelpers';
import { useWorkspaceStore } from '../../state/workspaceStore';
import type { PreflightProfile, PreflightSeverity, PreflightSummary } from '../../types/pdf';

const PROFILES: PreflightProfile[] = [
  'PdfA1b',
  'PdfA2b',
  'PdfA2u',
  'PdfA3b',
  'PdfX1a',
  'PdfX3',
  'PdfX4',
  'GeneralPrint',
];

export const PreflightDialog: React.FC = () => {
  const {
    preflightDialogOpen,
    setPreflightDialogOpen,
    activeDocId,
    tabs,
    optimizeBusy,
    lastPreflightSummary,
    setPrimaryPage,
    runPreflightOnActiveDocument,
    runPreflightAutofixOnActiveDocument,
    exportPreflightReportHtml,
  } = useWorkspaceStore();

  const tab = activeDocId ? tabs[activeDocId] : undefined;
  const displayName = tab?.summary.display_name ?? 'belge.pdf';

  const [profile, setProfile] = useState<PreflightProfile>('PdfA1b');
  const [minDpi, setMinDpi] = useState(150);
  const [requireBleed, setRequireBleed] = useState(true);
  const [summary, setSummary] = useState<PreflightSummary | null>(null);

  useEffect(() => {
    if (preflightDialogOpen) {
      setSummary(lastPreflightSummary);
    }
  }, [preflightDialogOpen, lastPreflightSummary]);

  if (!preflightDialogOpen || !tab) return null;

  const handleRun = async () => {
    const res = await runPreflightOnActiveDocument({
      profile,
      min_image_dpi: Math.max(72, Math.min(600, minDpi)),
      require_bleed_box: requireBleed,
    });
    if (res) setSummary(res);
  };

  const handleAutofix = async () => {
    const rep = await runPreflightAutofixOnActiveDocument(profile);
    if (rep) setSummary(rep.preflight_after);
  };

  const handleExportHtml = async () => {
    if (!summary) return;
    const stem = displayName.replace(/\.pdf$/i, '') || 'belge';
    const path = await pickSaveFilePath(
      `${stem}_on_kontrol_raporu.html`,
      'HTML Raporu',
      ['html'],
    );
    if (!path) return;
    await exportPreflightReportHtml(summary, path);
  };

  const hasFixableIssue = Boolean(summary?.issues.some((i) => i.fixable));

  const renderSeverityIcon = (sev: PreflightSeverity) => {
    if (sev === 'Error') return <AlertCircle className="w-3.5 h-3.5 text-rose-600 shrink-0" />;
    if (sev === 'Warning') {
      return <AlertTriangle className="w-3.5 h-3.5 text-amber-600 shrink-0" />;
    }
    return <Info className="w-3.5 h-3.5 text-blue-600 shrink-0" />;
  };

  return (
    <div className="fixed inset-0 z-50 bg-slate-900/45 flex items-center justify-center p-4">
      <div className="w-full max-w-3xl bg-white rounded-lg border border-slate-300 shadow-xl overflow-hidden text-xs">
        <div className="flex items-center justify-between px-4 py-3 bg-slate-50 border-b border-slate-200">
          <div className="flex items-center gap-2 font-bold text-slate-900 text-sm">
            <CheckCircle2 className="w-4 h-4 text-rose-700" />
            <span>{TR.optimizeDialogs.preflightTitle}</span>
          </div>
          <button
            type="button"
            onClick={() => setPreflightDialogOpen(false)}
            className="p-1 rounded hover:bg-slate-200 text-slate-600"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 space-y-3 max-h-[76vh] overflow-y-auto">
          <p className="text-slate-600">{TR.optimizeDialogs.preflightSubtitle}</p>

          <div className="grid grid-cols-12 gap-2.5 items-end p-3 rounded border border-slate-200 bg-slate-50/70">
            <div className="col-span-6">
              <label className="block font-semibold text-slate-800 mb-1">
                {TR.optimizeDialogs.preflightProfileLabel}
              </label>
              <select
                value={profile}
                onChange={(e) => setProfile(e.target.value as PreflightProfile)}
                className="w-full px-2.5 py-1.5 rounded border border-slate-300 bg-white"
              >
                {PROFILES.map((p) => (
                  <option key={p} value={p}>
                    {preflightProfileLabelTr(p)}
                  </option>
                ))}
              </select>
            </div>
            <div className="col-span-3">
              <label className="block font-semibold text-slate-800 mb-1">
                {TR.optimizeDialogs.preflightMinDpiLabel}
              </label>
              <input
                type="number"
                min={72}
                max={600}
                value={minDpi}
                onChange={(e) => setMinDpi(Number(e.target.value) || 150)}
                className="w-full px-2 py-1.5 rounded border border-slate-300 bg-white"
              />
            </div>
            <div className="col-span-3">
              <button
                type="button"
                disabled={optimizeBusy}
                onClick={() => void handleRun()}
                className="w-full inline-flex items-center justify-center gap-1.5 px-3 py-1.5 rounded bg-rose-700 hover:bg-rose-800 disabled:opacity-50 text-white font-semibold"
              >
                {optimizeBusy ? (
                  <Loader2 className="w-3.5 h-3.5 animate-spin" />
                ) : (
                  <Play className="w-3.5 h-3.5" />
                )}
                <span>
                  {optimizeBusy
                    ? TR.optimizeDialogs.preflightRunningBtn
                    : TR.optimizeDialogs.preflightRunBtn}
                </span>
              </button>
            </div>
            <div className="col-span-12">
              <label className="inline-flex items-center gap-2 text-slate-700">
                <input
                  type="checkbox"
                  checked={requireBleed}
                  onChange={(e) => setRequireBleed(e.target.checked)}
                />
                <span>{TR.optimizeDialogs.preflightRequireBleed}</span>
              </label>
            </div>
          </div>

          {summary && (
            <div className="space-y-3">
              <div
                className={`flex items-center justify-between px-3 py-2 rounded border font-bold ${
                  summary.passed
                    ? 'border-emerald-300 bg-emerald-50 text-emerald-900'
                    : 'border-rose-300 bg-rose-50 text-rose-900'
                }`}
              >
                <span>
                  {summary.passed
                    ? TR.optimizeDialogs.preflightPassedBadge
                    : TR.optimizeDialogs.preflightFailedBadge}
                </span>
                <span className="text-[11px] font-medium">
                  {TR.optimizeDialogs.preflightHistoryTitle}: {summary.checked_at_tr}
                </span>
              </div>

              <div className="grid grid-cols-4 gap-2">
                <div className="p-2.5 rounded bg-slate-100 border border-slate-200">
                  <div className="text-[10px] text-slate-500 uppercase">
                    {TR.optimizeDialogs.preflightKpiErrors}
                  </div>
                  <div className="font-bold text-slate-900 mt-0.5">
                    {summary.error_count} Hata · {summary.warning_count} Uyarı
                  </div>
                </div>
                <div className="p-2.5 rounded bg-slate-100 border border-slate-200">
                  <div className="text-[10px] text-slate-500 uppercase">
                    {TR.optimizeDialogs.preflightKpiFonts}
                  </div>
                  <div className="font-bold text-slate-900 mt-0.5">
                    {summary.fonts_embedded} / {summary.fonts_checked} gömülü
                  </div>
                </div>
                <div className="p-2.5 rounded bg-slate-100 border border-slate-200">
                  <div className="text-[10px] text-slate-500 uppercase">
                    {TR.optimizeDialogs.preflightKpiDpi}
                  </div>
                  <div className="font-bold text-slate-900 mt-0.5">
                    {summary.min_image_dpi !== null
                      ? `${Math.round(summary.min_image_dpi)} DPI`
                      : 'Görsel yok'}
                  </div>
                </div>
                <div className="p-2.5 rounded bg-slate-100 border border-slate-200">
                  <div className="text-[10px] text-slate-500 uppercase">
                    {TR.optimizeDialogs.preflightKpiIntent}
                  </div>
                  <div className="font-bold text-slate-900 mt-0.5 truncate">
                    {summary.output_intent_name ?? (summary.has_output_intent ? 'Mevcut' : 'Yok')}
                  </div>
                </div>
              </div>

              {summary.issues.length === 0 ? (
                <div className="p-4 text-center rounded border border-emerald-200 bg-emerald-50/50 text-emerald-800 font-semibold">
                  {TR.optimizeDialogs.preflightNoIssues}
                </div>
              ) : (
                <div className="border border-slate-200 rounded divide-y divide-slate-200">
                  {summary.issues.map((issue, idx) => (
                    <div key={`${issue.rule_id}-${idx}`} className="p-2.5 space-y-1">
                      <div className="flex items-start justify-between gap-2">
                        <div className="flex items-center gap-1.5 font-semibold text-slate-900">
                          {renderSeverityIcon(issue.severity)}
                          <span>{issue.title_tr}</span>
                        </div>
                        <span className="px-1.5 py-0.5 rounded bg-slate-100 text-slate-700 text-[10px] font-medium shrink-0">
                          {preflightSeverityLabelTr(issue.severity)} ·{' '}
                          {preflightCategoryLabelTr(issue.category)}
                        </span>
                      </div>
                      <p className="text-slate-600 pl-5">{issue.description_tr}</p>
                      {issue.autofix_hint_tr && (
                        <p className="text-blue-700 pl-5 text-[11px]">{issue.autofix_hint_tr}</p>
                      )}
                      {issue.page_numbers.length > 0 && (
                        <div className="pl-5 flex flex-wrap items-center gap-1 pt-0.5">
                          <span className="text-[11px] text-slate-500">
                            {TR.optimizeDialogs.preflightJumpPage}:
                          </span>
                          {issue.page_numbers.slice(0, 12).map((p) => (
                            <button
                              key={p}
                              type="button"
                              onClick={() => setPrimaryPage(p)}
                              className="px-1.5 py-0.5 rounded bg-blue-50 hover:bg-blue-100 text-blue-800 font-medium text-[11px]"
                            >
                              {p}
                            </button>
                          ))}
                        </div>
                      )}
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}
        </div>

        <div className="flex items-center justify-between gap-2 px-4 py-3 bg-slate-50 border-t border-slate-200">
          <div className="flex items-center gap-2">
            {summary && (
              <button
                type="button"
                onClick={() => void handleExportHtml()}
                className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded border border-slate-300 bg-white hover:bg-slate-100 text-slate-800 font-medium"
              >
                <FileCode2 className="w-3.5 h-3.5 text-slate-600" />
                <span>{TR.optimizeDialogs.preflightExportHtmlBtn}</span>
              </button>
            )}
          </div>
          <div className="flex items-center gap-2">
            {hasFixableIssue && (
              <button
                type="button"
                disabled={optimizeBusy}
                onClick={() => void handleAutofix()}
                className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded bg-blue-700 hover:bg-blue-800 disabled:opacity-50 text-white font-semibold"
              >
                <Wrench className="w-3.5 h-3.5" />
                <span>{TR.optimizeDialogs.preflightAutofixBtn}</span>
              </button>
            )}
            <button
              type="button"
              onClick={() => setPreflightDialogOpen(false)}
              className="px-3 py-1.5 rounded border border-slate-300 bg-white hover:bg-slate-100 text-slate-700 font-medium"
            >
              {TR.pagesDialogs.common.close}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
};
