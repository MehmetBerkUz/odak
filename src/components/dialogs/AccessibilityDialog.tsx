import React, { useEffect, useState } from 'react';
import {
  Accessibility,
  CheckCircle2,
  Download,
  Loader2,
  Save,
  Tags,
  Wand2,
  X,
} from 'lucide-react';
import { TR } from '../../i18n/tr';
import {
  accessibilityCategoryLabelTr,
  accessibilitySeverityLabelTr,
} from '../../lib/accessibilityHelpers';
import { pickSaveFilePath } from '../../lib/ipc';
import { useWorkspaceStore } from '../../state/workspaceStore';

export const AccessibilityDialog: React.FC = () => {
  const {
    activeDocId,
    tabs,
    accessibilityDialogOpen,
    accessibilityBusy,
    lastAccessibilityReport,
    setAccessibilityDialogOpen,
    runAccessibilityCheck,
    runAccessibilityAutofix,
    autoTagActiveDocument,
    updateAccessibilityMeta,
    exportAccessibilityReportHtml,
    setPrimaryPage,
  } = useWorkspaceStore();

  const activeTab = activeDocId ? tabs[activeDocId] : undefined;

  const [metaLang, setMetaLang] = useState('tr-TR');
  const [metaTitle, setMetaTitle] = useState('');
  const [displayDocTitle, setDisplayDocTitle] = useState(true);
  const [markXmp, setMarkXmp] = useState(true);

  useEffect(() => {
    if (!accessibilityDialogOpen) return;
    setMetaLang(lastAccessibilityReport?.document_lang || 'tr-TR');
    setMetaTitle(
      lastAccessibilityReport?.document_title ||
        activeTab?.summary.metadata.title ||
        '',
    );
    setDisplayDocTitle(lastAccessibilityReport?.display_doc_title ?? true);
    setMarkXmp(lastAccessibilityReport?.pdf_ua_identifier_present ?? true);
  }, [accessibilityDialogOpen, lastAccessibilityReport, activeTab]);

  if (!accessibilityDialogOpen) return null;

  const handleExportHtml = async () => {
    if (!lastAccessibilityReport) return;
    const base =
      activeTab?.summary.display_name.replace(/\.pdf$/i, '') || 'belge';
    const savePath = await pickSaveFilePath(
      `${base}_erisilebilirlik_raporu.html`,
      'HTML Raporu',
      ['html'],
    );
    if (!savePath) return;
    await exportAccessibilityReportHtml(lastAccessibilityReport, savePath);
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/45 p-4">
      <div className="bg-white border border-slate-300 rounded-xl shadow-2xl w-full max-w-4xl max-h-[88vh] flex flex-col overflow-hidden">
        <div className="flex items-center justify-between px-4 py-3 border-b border-slate-200 bg-slate-50">
          <div className="flex items-center gap-2">
            <Accessibility className="w-4 h-4 text-emerald-700" />
            <h2 className="text-sm font-bold text-slate-900">
              {TR.accessibilityUi.dialogTitle}
            </h2>
          </div>
          <button
            type="button"
            onClick={() => setAccessibilityDialogOpen(false)}
            className="p-1 rounded hover:bg-slate-200 text-slate-600"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 space-y-3 overflow-y-auto flex-1 text-xs">
          <p className="text-slate-600">{TR.accessibilityUi.dialogSubtitle}</p>

          {/* Hızlı Eylem Çubuğu */}
          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              disabled={accessibilityBusy || !activeDocId}
              onClick={() => void runAccessibilityCheck()}
              className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded bg-blue-700 text-white font-semibold hover:bg-blue-800 disabled:opacity-50"
            >
              {accessibilityBusy ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : (
                <CheckCircle2 className="w-3.5 h-3.5" />
              )}
              {accessibilityBusy
                ? TR.accessibilityUi.checkingBtn
                : TR.accessibilityUi.runCheckBtn}
            </button>

            <button
              type="button"
              disabled={accessibilityBusy || !activeDocId}
              onClick={() =>
                void autoTagActiveDocument({
                  document_lang: metaLang.trim() || 'tr-TR',
                  document_title: metaTitle.trim() || null,
                  mark_pdf_ua_xmp: markXmp,
                  set_display_doc_title: displayDocTitle,
                  overwrite_existing: true,
                })
              }
              className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded border border-slate-300 bg-white text-slate-800 font-semibold hover:bg-slate-50 disabled:opacity-50"
            >
              <Tags className="w-3.5 h-3.5 text-blue-700" />
              {TR.accessibilityUi.autoTagBtn}
            </button>

            <button
              type="button"
              disabled={accessibilityBusy || !activeDocId}
              onClick={() => void runAccessibilityAutofix(metaLang.trim() || 'tr-TR')}
              className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded bg-emerald-700 text-white font-semibold hover:bg-emerald-800 disabled:opacity-50"
            >
              <Wand2 className="w-3.5 h-3.5" />
              {TR.accessibilityUi.autofixBtn}
            </button>

            {lastAccessibilityReport && (
              <button
                type="button"
                onClick={() => void handleExportHtml()}
                className="ml-auto inline-flex items-center gap-1.5 px-3 py-1.5 rounded border border-slate-300 bg-slate-50 text-slate-800 font-medium hover:bg-slate-100"
              >
                <Download className="w-3.5 h-3.5" />
                {TR.accessibilityUi.exportHtmlBtn}
              </button>
            )}
          </div>

          {/* Üstveri Hızlı Düzenleyici */}
          <div className="p-3 rounded-lg bg-slate-50 border border-slate-200 space-y-2">
            <div className="font-bold text-slate-800">
              {TR.accessibilityUi.metaSectionTitle}
            </div>
            <div className="grid grid-cols-3 gap-2">
              <label className="flex flex-col gap-0.5">
                <span className="font-semibold text-slate-600">
                  {TR.accessibilityUi.metaLangLabel}
                </span>
                <input
                  type="text"
                  value={metaLang}
                  onChange={(e) => setMetaLang(e.target.value)}
                  placeholder="tr-TR"
                  className="px-2 py-1 border border-slate-300 rounded bg-white"
                />
              </label>
              <label className="flex flex-col gap-0.5 col-span-2">
                <span className="font-semibold text-slate-600">
                  {TR.accessibilityUi.metaTitleLabel}
                </span>
                <input
                  type="text"
                  value={metaTitle}
                  onChange={(e) => setMetaTitle(e.target.value)}
                  className="px-2 py-1 border border-slate-300 rounded bg-white"
                />
              </label>
            </div>
            <div className="flex flex-wrap items-center gap-4 pt-1">
              <label className="inline-flex items-center gap-1.5">
                <input
                  type="checkbox"
                  checked={displayDocTitle}
                  onChange={(e) => setDisplayDocTitle(e.target.checked)}
                />
                {TR.accessibilityUi.metaDisplayTitle}
              </label>
              <label className="inline-flex items-center gap-1.5">
                <input
                  type="checkbox"
                  checked={markXmp}
                  onChange={(e) => setMarkXmp(e.target.checked)}
                />
                {TR.accessibilityUi.metaMarkXmp}
              </label>
              <button
                type="button"
                disabled={accessibilityBusy || !activeDocId}
                onClick={() =>
                  void updateAccessibilityMeta(
                    metaLang.trim() || 'tr-TR',
                    metaTitle.trim() || null,
                    displayDocTitle,
                    markXmp,
                  )
                }
                className="ml-auto inline-flex items-center gap-1 px-2.5 py-1 rounded bg-slate-800 text-white font-semibold hover:bg-slate-900 disabled:opacity-50"
              >
                <Save className="w-3 h-3" />
                {TR.accessibilityUi.saveMetaBtn}
              </button>
            </div>
          </div>

          {/* Rapor Sonuçları */}
          {!lastAccessibilityReport ? (
            <div className="border border-dashed border-slate-300 rounded-lg p-6 text-center text-slate-500">
              {TR.accessibilityUi.noReportYet}
            </div>
          ) : (
            <div className="space-y-3">
              <div
                className={`px-3 py-2 rounded-lg font-bold text-center border ${
                  lastAccessibilityReport.passed
                    ? 'bg-emerald-50 border-emerald-300 text-emerald-900'
                    : 'bg-rose-50 border-rose-300 text-rose-900'
                }`}
              >
                {lastAccessibilityReport.passed
                  ? TR.accessibilityUi.passedBadge
                  : TR.accessibilityUi.failedBadge}
              </div>

              <div className="grid grid-cols-4 gap-2">
                <div className="p-2.5 rounded-lg border border-slate-200 bg-slate-50">
                  <div className="text-[10px] text-slate-500">
                    {TR.accessibilityUi.kpiScore}
                  </div>
                  <div className="text-lg font-bold text-slate-900">
                    %{lastAccessibilityReport.score_percent}
                  </div>
                </div>
                <div className="p-2.5 rounded-lg border border-slate-200 bg-slate-50">
                  <div className="text-[10px] text-slate-500">
                    {TR.accessibilityUi.kpiErrors}
                  </div>
                  <div className="text-lg font-bold text-slate-900">
                    {lastAccessibilityReport.error_count} /{' '}
                    {lastAccessibilityReport.warning_count}
                  </div>
                </div>
                <div className="p-2.5 rounded-lg border border-slate-200 bg-slate-50">
                  <div className="text-[10px] text-slate-500">
                    {TR.accessibilityUi.kpiTags}
                  </div>
                  <div className="text-lg font-bold text-slate-900">
                    {lastAccessibilityReport.total_tags}
                  </div>
                </div>
                <div className="p-2.5 rounded-lg border border-slate-200 bg-slate-50">
                  <div className="text-[10px] text-slate-500">
                    {TR.accessibilityUi.kpiFigures}
                  </div>
                  <div className="text-lg font-bold text-slate-900">
                    {lastAccessibilityReport.figures_count} /{' '}
                    {lastAccessibilityReport.figures_missing_alt}
                  </div>
                </div>
              </div>

              <div className="border border-slate-200 rounded-lg divide-y divide-slate-200 overflow-hidden">
                {lastAccessibilityReport.issues.map((issue) => (
                  <div
                    key={issue.rule_id}
                    className="p-2.5 flex items-start gap-2.5 bg-white"
                  >
                    <span
                      className={`px-2 py-0.5 rounded-full text-[10px] font-bold shrink-0 ${
                        issue.severity === 'Error'
                          ? 'bg-rose-100 text-rose-800'
                          : issue.severity === 'Warning'
                            ? 'bg-amber-100 text-amber-900'
                            : issue.severity === 'Pass'
                              ? 'bg-emerald-100 text-emerald-800'
                              : 'bg-sky-100 text-sky-900'
                      }`}
                    >
                      {accessibilitySeverityLabelTr(issue.severity)}
                    </span>
                    <div className="flex-1 space-y-0.5">
                      <div className="flex items-center gap-2 flex-wrap">
                        <span className="font-semibold text-slate-900">
                          {issue.title_tr}
                        </span>
                        <span className="font-mono text-[10px] text-slate-500">
                          {issue.rule_id} • {issue.clause_pdf_ua}
                        </span>
                        <span className="px-1.5 py-0.5 rounded bg-slate-100 text-slate-600 text-[10px]">
                          {accessibilityCategoryLabelTr(issue.category)}
                        </span>
                      </div>
                      <p className="text-[11px] text-slate-600">
                        {issue.description_tr}
                      </p>
                      {issue.fix_hint_tr && (
                        <p className="text-[10px] text-indigo-700 font-medium">
                          Öneri: {issue.fix_hint_tr}
                        </p>
                      )}
                    </div>
                    {issue.page_numbers.length > 0 && (
                      <div className="flex flex-wrap gap-1 shrink-0">
                        {issue.page_numbers.slice(0, 5).map((pn) => (
                          <button
                            key={pn}
                            type="button"
                            onClick={() => {
                              setPrimaryPage(pn);
                              setAccessibilityDialogOpen(false);
                            }}
                            className="px-1.5 py-0.5 rounded border border-slate-300 bg-slate-50 text-[10px] font-medium hover:bg-blue-50"
                          >
                            {TR.accessibilityUi.jumpPage} {pn}
                          </button>
                        ))}
                      </div>
                    )}
                  </div>
                ))}
              </div>
            </div>
          )}
        </div>

        <div className="flex items-center justify-end gap-2 px-4 py-3 border-t border-slate-200 bg-slate-50">
          <button
            type="button"
            onClick={() => setAccessibilityDialogOpen(false)}
            className="px-3 py-1.5 rounded-md border border-slate-300 bg-white text-slate-700 text-xs font-medium hover:bg-slate-100"
          >
            {TR.pagesDialogs.common.close}
          </button>
        </div>
      </div>
    </div>
  );
};
