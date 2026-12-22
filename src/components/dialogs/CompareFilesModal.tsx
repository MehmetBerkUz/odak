import React, { useEffect, useState } from 'react';
import { FileDiff, FolderOpen, Loader2, X } from 'lucide-react';
import { TR } from '../../i18n/tr';
import { isTauriRuntime, pdfApi, pickOpenPdfPath, pickSaveFilePath } from '../../lib/ipc';
import { useWorkspaceStore } from '../../state/workspaceStore';
import type { CompareOptions, ComparePageRenderPairBase64, CompareReport, CompareSource } from '../../types/pdf';

interface SideSelectorProps {
  label: string;
  sourceKind: 'tab' | 'file';
  tabId: string;
  filePath: string;
  tabList: { id: string; name: string }[];
  onChangeKind: (k: 'tab' | 'file') => void;
  onChangeTab: (id: string) => void;
  onPickFile: () => void;
}

const SideSelector: React.FC<SideSelectorProps> = ({
  label,
  sourceKind,
  tabId,
  filePath,
  tabList,
  onChangeKind,
  onChangeTab,
  onPickFile,
}) => (
  <div className="p-2.5 rounded border border-slate-200 bg-slate-50 space-y-1.5">
    <div className="font-semibold text-slate-800">{label}</div>
    <div className="flex items-center gap-2">
      <select
        value={sourceKind}
        onChange={(e) => onChangeKind(e.target.value as 'tab' | 'file')}
        className="px-2 py-1 border border-slate-300 rounded bg-white text-xs"
      >
        <option value="tab" disabled={tabList.length === 0}>
          {TR.compareModal.sourceOpenTab}
        </option>
        <option value="file">{TR.compareModal.sourceFile}</option>
      </select>

      {sourceKind === 'tab' ? (
        <select
          value={tabId}
          onChange={(e) => onChangeTab(e.target.value)}
          className="flex-1 px-2 py-1 border border-slate-300 rounded bg-white text-xs truncate"
        >
          {tabList.map((t) => (
            <option key={t.id} value={t.id}>
              {t.name}
            </option>
          ))}
        </select>
      ) : (
        <div className="flex-1 flex items-center gap-1.5 min-w-0">
          <button
            type="button"
            onClick={onPickFile}
            className="inline-flex items-center gap-1 px-2.5 py-1 rounded border border-slate-300 bg-white hover:bg-slate-100 shrink-0"
          >
            <FolderOpen className="w-3.5 h-3.5 text-amber-700" />
            {TR.compareModal.pickFileBtn}
          </button>
          <span className="truncate text-[11px] text-slate-600">{filePath || '—'}</span>
        </div>
      )}
    </div>
  </div>
);

export const CompareFilesModal: React.FC = () => {
  const { compareModalOpen, setCompareModalOpen, tabs, tabOrder, activeDocId, showToast } =
    useWorkspaceStore();

  const openTabsList = tabOrder
    .map((id) => ({ id, name: tabs[id]?.summary.display_name ?? id }))
    .filter((t) => Boolean(tabs[t.id]));

  const [oldKind, setOldKind] = useState<'tab' | 'file'>('tab');
  const [oldTabId, setOldTabId] = useState<string>(activeDocId ?? openTabsList[0]?.id ?? '');
  const [oldPath, setOldPath] = useState<string>('');

  const [newKind, setNewKind] = useState<'tab' | 'file'>(
    openTabsList.length > 1 ? 'tab' : 'file',
  );
  const [newTabId, setNewTabId] = useState<string>(
    openTabsList.find((t) => t.id !== activeDocId)?.id ?? activeDocId ?? '',
  );
  const [newPath, setNewPath] = useState<string>('');

  const [options, setOptions] = useState<CompareOptions>({
    case_sensitive: true,
    turkish_locale: true,
    ignore_whitespace: true,
    include_formatting: true,
    include_visual_diff: true,
    visual_dpi: 96,
    pixel_threshold: 24,
  });

  const [running, setRunning] = useState(false);
  const [report, setReport] = useState<CompareReport | null>(null);
  const [selectedPage, setSelectedPage] = useState<number>(1);
  const [viewMode, setViewMode] = useState<'sideBySide' | 'overlay'>('sideBySide');
  const [renderPair, setRenderPair] = useState<ComparePageRenderPairBase64 | null>(null);
  const [loadingImages, setLoadingImages] = useState(false);

  useEffect(() => {
    if (!compareModalOpen) return;
    if (openTabsList.length === 0) {
      setOldKind('file');
      setNewKind('file');
      setOldTabId('');
      setNewTabId('');
      return;
    }
    const nextOld = tabs[oldTabId] ? oldTabId : (activeDocId ?? openTabsList[0].id);
    if (nextOld !== oldTabId) setOldTabId(nextOld);
    if (!tabs[newTabId]) {
      const nextNew = openTabsList.find((t) => t.id !== nextOld)?.id ?? nextOld;
      setNewTabId(nextNew);
    }
  }, [compareModalOpen, activeDocId, oldTabId, newTabId, openTabsList.length, tabs]);

  const resolveSources = (): [CompareSource, CompareSource] | null => {
    const srcA: CompareSource | null =
      oldKind === 'tab' && oldTabId
        ? { OpenDoc: { doc_id: oldTabId } }
        : oldKind === 'file' && oldPath
          ? { FilePath: { path: oldPath } }
          : null;
    const srcB: CompareSource | null =
      newKind === 'tab' && newTabId
        ? { OpenDoc: { doc_id: newTabId } }
        : newKind === 'file' && newPath
          ? { FilePath: { path: newPath } }
          : null;
    if (!srcA || !srcB) return null;
    return [srcA, srcB];
  };

  const loadPageImages = async (pageNum: number) => {
    const srcs = resolveSources();
    if (!srcs || !isTauriRuntime()) return;
    setLoadingImages(true);
    try {
      const pair = await pdfApi.renderComparePagePair(
        srcs[0],
        srcs[1],
        pageNum,
        options.visual_dpi,
        options.pixel_threshold,
      );
      setRenderPair(pair);
    } catch (err) {
      showToast('error', String(err));
    } finally {
      setLoadingImages(false);
    }
  };

  const handleRunCompare = async () => {
    const srcs = resolveSources();
    if (!srcs) {
      showToast('error', 'Lütfen eski ve yeni PDF belgelerinin her ikisini de seçin.');
      return;
    }
    if (!isTauriRuntime()) return;
    setRunning(true);
    try {
      const res = await pdfApi.compareDocuments(srcs[0], srcs[1], options);
      setReport(res);
      setSelectedPage(1);
      await loadPageImages(1);
    } catch (err) {
      showToast('error', String(err));
    } finally {
      setRunning(false);
    }
  };

  const handleExportReport = async (fmt: 'Pdf' | 'Html') => {
    if (!report || !isTauriRuntime()) return;
    const ext = fmt === 'Pdf' ? 'pdf' : 'html';
    const out = await pickSaveFilePath(
      `karsilastirma_raporu.${ext}`,
      fmt === 'Pdf' ? 'PDF Raporu' : 'HTML Raporu',
      [ext],
    );
    if (!out) return;
    try {
      await pdfApi.exportCompareReport(report, fmt, out);
      showToast('success', 'Karşılaştırma raporu kaydedildi.');
    } catch (err) {
      showToast('error', String(err));
    }
  };

  if (!compareModalOpen) return null;

  const pageResult = report?.pages.find((p) => p.page_number === selectedPage);

  return (
    <div className="fixed inset-0 z-50 bg-slate-900/60 flex items-center justify-center p-4">
      <div className="bg-white rounded-lg shadow-2xl border border-slate-300 w-full max-w-6xl h-[88vh] flex flex-col overflow-hidden">
        <div className="flex items-center justify-between px-4 py-3 bg-slate-50 border-b border-slate-200 shrink-0">
          <div className="flex items-center gap-2 text-sm font-semibold text-slate-900">
            <FileDiff className="w-4 h-4 text-blue-700" />
            <span>{TR.compareModal.title}</span>
          </div>
          <button
            type="button"
            onClick={() => setCompareModalOpen(false)}
            className="p-1 rounded hover:bg-slate-200 text-slate-500"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-3 border-b border-slate-200 space-y-2.5 text-xs shrink-0">
          <div className="grid grid-cols-2 gap-3">
            <SideSelector
              label={TR.compareModal.oldDocLabel}
              sourceKind={oldKind}
              tabId={oldTabId}
              filePath={oldPath}
              tabList={openTabsList}
              onChangeKind={setOldKind}
              onChangeTab={setOldTabId}
              onPickFile={async () => {
                const p = await pickOpenPdfPath();
                if (p) setOldPath(p);
              }}
            />
            <SideSelector
              label={TR.compareModal.newDocLabel}
              sourceKind={newKind}
              tabId={newTabId}
              filePath={newPath}
              tabList={openTabsList}
              onChangeKind={setNewKind}
              onChangeTab={setNewTabId}
              onPickFile={async () => {
                const p = await pickOpenPdfPath();
                if (p) setNewPath(p);
              }}
            />
          </div>

          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex flex-wrap items-center gap-4 text-slate-700">
              <label className="flex items-center gap-1.5">
                <input
                  type="checkbox"
                  checked={options.turkish_locale}
                  onChange={(e) => setOptions({ ...options, turkish_locale: e.target.checked })}
                />
                <span>{TR.compareModal.turkishLocaleOpt}</span>
              </label>
              <label className="flex items-center gap-1.5">
                <input
                  type="checkbox"
                  checked={options.case_sensitive}
                  onChange={(e) => setOptions({ ...options, case_sensitive: e.target.checked })}
                />
                <span>{TR.compareModal.caseSensitiveOpt}</span>
              </label>
              <label className="flex items-center gap-1.5">
                <input
                  type="checkbox"
                  checked={options.include_formatting}
                  onChange={(e) => setOptions({ ...options, include_formatting: e.target.checked })}
                />
                <span>{TR.compareModal.formattingOpt}</span>
              </label>
              <label className="flex items-center gap-1.5">
                <input
                  type="checkbox"
                  checked={options.include_visual_diff}
                  onChange={(e) => setOptions({ ...options, include_visual_diff: e.target.checked })}
                />
                <span>{TR.compareModal.visualDiffOpt}</span>
              </label>
            </div>

            <button
              type="button"
              disabled={running}
              onClick={() => void handleRunCompare()}
              className="inline-flex items-center gap-1.5 px-4 py-1.5 rounded bg-blue-700 text-white font-semibold hover:bg-blue-800 disabled:opacity-50"
            >
              {running && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
              <span>{running ? TR.compareModal.comparingNow : TR.compareModal.runCompareBtn}</span>
            </button>
          </div>
        </div>

        {report ? (
          <div className="flex-1 flex min-h-0 overflow-hidden text-xs">
            {/* Sol: Değişiklik Listesi ve Sayfa Seçici */}
            <div className="w-80 border-r border-slate-200 flex flex-col bg-slate-50/70">
              <div className="p-2.5 border-b border-slate-200 grid grid-cols-3 gap-1.5 text-center">
                <div className="p-1.5 rounded bg-amber-50 border border-amber-200">
                  <div className="text-sm font-bold text-amber-800">{report.total_text_changes}</div>
                  <div className="text-[10px] text-amber-700">{TR.compareModal.summaryTextChanges}</div>
                </div>
                <div className="p-1.5 rounded bg-blue-50 border border-blue-200">
                  <div className="text-sm font-bold text-blue-800">
                    {report.total_formatting_changes}
                  </div>
                  <div className="text-[10px] text-blue-700">
                    {TR.compareModal.summaryFormatChanges}
                  </div>
                </div>
                <div className="p-1.5 rounded bg-rose-50 border border-rose-200">
                  <div className="text-sm font-bold text-rose-800">
                    {report.total_visual_regions}
                  </div>
                  <div className="text-[10px] text-rose-700">
                    {TR.compareModal.summaryVisualRegions}
                  </div>
                </div>
              </div>

              <div className="p-2 border-b border-slate-200 flex items-center gap-1 overflow-x-auto">
                {report.pages.map((p) => (
                  <button
                    key={p.page_number}
                    type="button"
                    onClick={() => {
                      setSelectedPage(p.page_number);
                      void loadPageImages(p.page_number);
                    }}
                    className={`px-2 py-1 rounded text-[11px] font-medium shrink-0 border ${
                      selectedPage === p.page_number
                        ? 'bg-blue-700 text-white border-blue-700'
                        : p.status === 'Identical'
                          ? 'bg-white border-slate-200 text-slate-600'
                          : 'bg-amber-50 border-amber-300 text-amber-900'
                    }`}
                  >
                    S.{p.page_number}
                  </button>
                ))}
              </div>

              <div className="flex-1 overflow-y-auto p-2.5 space-y-2">
                {pageResult &&
                pageResult.text_diffs.length === 0 &&
                pageResult.formatting_diffs.length === 0 &&
                pageResult.visual_diff_boxes.length === 0 ? (
                  <p className="text-slate-500">{TR.compareModal.pageChangesEmpty}</p>
                ) : (
                  <>
                    {pageResult?.text_diffs.map((td) => (
                      <div
                        key={td.id}
                        className="p-2 rounded border border-slate-200 bg-white space-y-1"
                      >
                        <span
                          className={`inline-block px-1.5 py-0.5 rounded text-[10px] font-semibold ${
                            td.kind === 'Added'
                              ? 'bg-emerald-100 text-emerald-800'
                              : td.kind === 'Removed'
                                ? 'bg-rose-100 text-rose-800'
                                : 'bg-amber-100 text-amber-800'
                          }`}
                        >
                          {td.kind === 'Added'
                            ? TR.compareModal.diffAdded
                            : td.kind === 'Removed'
                              ? TR.compareModal.diffRemoved
                              : TR.compareModal.diffModified}
                        </span>
                        {td.old_text && (
                          <div className="text-[11px] text-rose-700 line-through">{td.old_text}</div>
                        )}
                        {td.new_text && (
                          <div className="text-[11px] text-emerald-800 font-medium">{td.new_text}</div>
                        )}
                      </div>
                    ))}
                    {pageResult?.formatting_diffs.map((fd, idx) => (
                      <div
                        key={idx}
                        className="p-2 rounded border border-blue-200 bg-blue-50/50 space-y-0.5"
                      >
                        <div className="text-[10px] font-semibold text-blue-800">
                          {TR.compareModal.diffFormatting}
                        </div>
                        <div className="text-[11px] font-medium text-slate-800">“{fd.text}”</div>
                        <div className="text-[11px] text-slate-600">{fd.description_tr}</div>
                      </div>
                    ))}
                    {pageResult && pageResult.visual_diff_boxes.length > 0 && (
                      <div className="p-2 rounded border border-rose-200 bg-rose-50 text-[11px] text-rose-900">
                        Görsel fark: {pageResult.visual_diff_boxes.length} bölge (
                        %{(pageResult.visual_diff_ratio * 100).toFixed(2)} piksel değişimi)
                      </div>
                    )}
                  </>
                )}
              </div>
            </div>

            {/* Sağ: Yan Yana veya Bindirmeli Sayfa Görünümü */}
            <div className="flex-1 flex flex-col bg-slate-200/70 min-w-0">
              <div className="px-3 py-2 bg-white border-b border-slate-200 flex items-center justify-between">
                <div className="flex items-center gap-1.5">
                  <button
                    type="button"
                    onClick={() => setViewMode('sideBySide')}
                    className={`px-2.5 py-1 rounded text-xs font-medium ${
                      viewMode === 'sideBySide'
                        ? 'bg-blue-700 text-white'
                        : 'bg-slate-100 text-slate-700'
                    }`}
                  >
                    {TR.compareModal.viewSideBySide}
                  </button>
                  <button
                    type="button"
                    onClick={() => setViewMode('overlay')}
                    className={`px-2.5 py-1 rounded text-xs font-medium ${
                      viewMode === 'overlay'
                        ? 'bg-blue-700 text-white'
                        : 'bg-slate-100 text-slate-700'
                    }`}
                  >
                    {TR.compareModal.viewOverlay}
                  </button>
                </div>

                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={() => void handleExportReport('Pdf')}
                    className="px-2.5 py-1 rounded border border-slate-300 bg-white hover:bg-slate-50 font-medium"
                  >
                    {TR.compareModal.exportPdfBtn}
                  </button>
                  <button
                    type="button"
                    onClick={() => void handleExportReport('Html')}
                    className="px-2.5 py-1 rounded border border-slate-300 bg-white hover:bg-slate-50 font-medium"
                  >
                    {TR.compareModal.exportHtmlBtn}
                  </button>
                </div>
              </div>

              <div className="flex-1 overflow-auto p-4 flex justify-center items-start">
                {loadingImages ? (
                  <div className="flex items-center gap-2 text-slate-600 mt-12">
                    <Loader2 className="w-5 h-5 animate-spin" />
                    <span>{TR.viewport.renderingPage}</span>
                  </div>
                ) : renderPair ? (
                  viewMode === 'sideBySide' ? (
                    <div className="grid grid-cols-2 gap-4 w-full max-w-4xl">
                      <div className="bg-white p-2 rounded border border-slate-300 shadow-sm">
                        <div className="text-[11px] font-semibold text-slate-600 mb-1">
                          {report.old_name} — {TR.viewport.pageLabel} {selectedPage}
                        </div>
                        <img
                          src={`data:image/png;base64,${renderPair.old_png_base64}`}
                          alt="Eski sürüm"
                          className="w-full h-auto border border-slate-200"
                        />
                      </div>
                      <div className="bg-white p-2 rounded border border-slate-300 shadow-sm">
                        <div className="text-[11px] font-semibold text-slate-600 mb-1">
                          {report.new_name} — {TR.viewport.pageLabel} {selectedPage}
                        </div>
                        <img
                          src={`data:image/png;base64,${renderPair.new_png_base64}`}
                          alt="Yeni sürüm"
                          className="w-full h-auto border border-slate-200"
                        />
                      </div>
                    </div>
                  ) : (
                    <div className="bg-white p-2 rounded border border-slate-300 shadow-sm max-w-xl">
                      <div className="text-[11px] font-semibold text-rose-700 mb-1">
                        {TR.compareModal.viewOverlay} (%{(renderPair.diff_ratio * 100).toFixed(2)})
                      </div>
                      <img
                        src={`data:image/png;base64,${renderPair.diff_overlay_png_base64}`}
                        alt="Görsel fark bindirmesi"
                        className="w-full h-auto border border-slate-200"
                      />
                    </div>
                  )
                ) : null}
              </div>
            </div>
          </div>
        ) : (
          <div className="flex-1 flex items-center justify-center text-xs text-slate-500">
            Karşılaştırmak istediğiniz iki belgeyi seçip &ldquo;{TR.compareModal.runCompareBtn}&rdquo; düğmesine tıklayın.
          </div>
        )}
      </div>
    </div>
  );
};
