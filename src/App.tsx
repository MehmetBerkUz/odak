import React, { useEffect } from 'react';
import { FilePlus2, FolderOpen, X } from 'lucide-react';
import { TR } from './i18n/tr';
import { useWorkspaceStore } from './state/workspaceStore';
import { TabBar } from './components/TabBar';
import { Ribbon } from './components/Ribbon';
import { Sidebar } from './components/Sidebar';
import { StatusBar } from './components/StatusBar';
import { MetadataDialog } from './components/MetadataDialog';
import { ViewportPane } from './components/ViewportPane';
import { HeaderFooterDialog } from './components/dialogs/HeaderFooterDialog';
import { WatermarkBackgroundDialog } from './components/dialogs/WatermarkBackgroundDialog';
import { HyperlinkDialog } from './components/dialogs/HyperlinkDialog';
import { MultimediaViewerModal } from './components/dialogs/MultimediaViewerModal';
import { MergeFilesDialog } from './components/dialogs/MergeFilesDialog';
import { SplitDocumentDialog } from './components/dialogs/SplitDocumentDialog';
import { PageOrganizerModal } from './components/dialogs/PageOrganizerModal';
import { ReplacePagesDialog } from './components/dialogs/ReplacePagesDialog';
import { InsertBlankPageDialog } from './components/dialogs/InsertBlankPageDialog';
import { ScanInsertDialog } from './components/dialogs/ScanInsertDialog';
import { CropResizeDialog } from './components/dialogs/CropResizeDialog';
import { BatesNumberingDialog } from './components/dialogs/BatesNumberingDialog';
import { ScaleCalibrationDialog } from './components/dialogs/ScaleCalibrationDialog';
import { StampPickerDialog } from './components/dialogs/StampPickerDialog';
import { CompareFilesModal } from './components/dialogs/CompareFilesModal';
import { CommentSummaryDialog } from './components/dialogs/CommentSummaryDialog';
import { ExportConvertDialog } from './components/dialogs/ExportConvertDialog';
import { ConvertFromFilesDialog } from './components/dialogs/ConvertFromFilesDialog';
import { OcrDialog } from './components/dialogs/OcrDialog';
import { OptimizePdfDialog } from './components/dialogs/OptimizePdfDialog';
import { FlattenPdfDialog } from './components/dialogs/FlattenPdfDialog';
import { StandardsConvertDialog } from './components/dialogs/StandardsConvertDialog';
import { PreflightDialog } from './components/dialogs/PreflightDialog';
import { FormAutoDetectDialog } from './components/dialogs/FormAutoDetectDialog';
import { FormCalcValidateDialog } from './components/dialogs/FormCalcValidateDialog';
import { FormDataIoDialog } from './components/dialogs/FormDataIoDialog';
import { FormAggregateDialog } from './components/dialogs/FormAggregateDialog';
import { AccessibilityDialog } from './components/dialogs/AccessibilityDialog';
import { ReadOutLoudBar } from './components/ReadOutLoudBar';

export const App: React.FC = () => {
  const {
    tabs,
    activeDocId,
    splitView,
    readingMode,
    toast,
    setReadingMode,
    setPrimaryPage,
    setSecondaryPage,
    initBackendInfo,
    createBlankDocument,
    openDocumentFromDialog,
    saveActiveDocument,
    saveActiveDocumentAs,
    undoActive,
    redoActive,
    clearToast,
  } = useWorkspaceStore();

  const activeTab = activeDocId ? tabs[activeDocId] : undefined;

  useEffect(() => {
    void initBackendInfo();
  }, [initBackendInfo]);

  useEffect(() => {
    const isEditableTarget = (target: EventTarget | null): boolean => {
      if (!(target instanceof HTMLElement)) return false;
      const tag = target.tagName;
      return (
        tag === 'INPUT' ||
        tag === 'TEXTAREA' ||
        tag === 'SELECT' ||
        target.isContentEditable
      );
    };

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && readingMode) {
        setReadingMode(false);
        return;
      }
      const key = e.key.toLowerCase();
      if ((e.ctrlKey || e.metaKey) && key === 's') {
        e.preventDefault();
        if (e.shiftKey) void saveActiveDocumentAs();
        else void saveActiveDocument();
      } else if ((e.ctrlKey || e.metaKey) && key === 'o') {
        e.preventDefault();
        void openDocumentFromDialog();
      } else if ((e.ctrlKey || e.metaKey) && key === 'z') {
        if (isEditableTarget(e.target)) return;
        e.preventDefault();
        if (e.shiftKey) void redoActive();
        else void undoActive();
      } else if ((e.ctrlKey || e.metaKey) && key === 'y') {
        if (isEditableTarget(e.target)) return;
        e.preventDefault();
        void redoActive();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    readingMode,
    setReadingMode,
    saveActiveDocument,
    saveActiveDocumentAs,
    openDocumentFromDialog,
    undoActive,
    redoActive,
  ]);

  return (
    <div className="flex flex-col h-screen w-screen bg-slate-100 text-slate-900">
      {!readingMode && (
        <>
          <TabBar />
          <Ribbon />
        </>
      )}

      {readingMode && (
        <div className="fixed top-3 right-4 z-40">
          <button
            type="button"
            onClick={() => setReadingMode(false)}
            className="px-3 py-1.5 rounded-full bg-slate-900/80 text-white text-xs font-medium shadow hover:bg-slate-900"
          >
            {TR.viewport.exitReadingMode}
          </button>
        </div>
      )}

      <div className="flex-1 flex min-h-0 overflow-hidden">
        {!readingMode && <Sidebar />}

        {activeTab ? (
          <div
            className={`flex-1 flex min-w-0 min-h-0 ${
              splitView === 'horizontal' ? 'flex-col' : 'flex-row'
            }`}
          >
            <ViewportPane
              paneLabel={TR.viewport.activePanePrimary}
              pageNumber={activeTab.primaryPage}
              pageCount={activeTab.summary.page_count}
              isPrimary={true}
              onChangePage={setPrimaryPage}
            />
            {splitView !== 'none' && (
              <div
                className={`${
                  splitView === 'horizontal'
                    ? 'h-1 border-y border-slate-400'
                    : 'w-1 border-x border-slate-400'
                } bg-slate-300`}
              />
            )}
            {splitView !== 'none' && (
              <ViewportPane
                paneLabel={TR.viewport.activePaneSecondary}
                pageNumber={activeTab.secondaryPage}
                pageCount={activeTab.summary.page_count}
                isPrimary={false}
                onChangePage={setSecondaryPage}
              />
            )}
          </div>
        ) : (
          <div className="flex-1 flex flex-col items-center justify-center p-8 text-center bg-slate-100">
            <div className="max-w-md space-y-4">
              <div className="mx-auto w-12 h-12 rounded-xl bg-blue-700 text-white flex items-center justify-center text-lg font-bold shadow">
                OP
              </div>
              <h1 className="text-lg font-bold text-slate-900">{TR.app.emptyTitle}</h1>
              <p className="text-xs text-slate-600 leading-relaxed">{TR.app.emptySubtitle}</p>
              <div className="flex items-center justify-center gap-3 pt-2">
                <button
                  type="button"
                  onClick={() => void createBlankDocument()}
                  className="inline-flex items-center gap-2 px-4 py-2 rounded-md bg-blue-700 text-white text-xs font-semibold hover:bg-blue-800 shadow-sm"
                >
                  <FilePlus2 className="w-4 h-4" />
                  {TR.app.newBlankBtn}
                </button>
                <button
                  type="button"
                  onClick={() => void openDocumentFromDialog()}
                  className="inline-flex items-center gap-2 px-4 py-2 rounded-md bg-white border border-slate-300 text-slate-800 text-xs font-semibold hover:bg-slate-50 shadow-sm"
                >
                  <FolderOpen className="w-4 h-4 text-amber-700" />
                  {TR.app.openPdfBtn}
                </button>
              </div>
            </div>
          </div>
        )}
      </div>

      {!readingMode && <StatusBar />}
      <MetadataDialog />
      <HeaderFooterDialog />
      <WatermarkBackgroundDialog />
      <HyperlinkDialog />
      <MultimediaViewerModal />
      <MergeFilesDialog />
      <SplitDocumentDialog />
      <PageOrganizerModal />
      <ReplacePagesDialog />
      <InsertBlankPageDialog />
      <ScanInsertDialog />
      <CropResizeDialog />
      <BatesNumberingDialog />
      <ScaleCalibrationDialog />
      <StampPickerDialog />
      <CompareFilesModal />
      <CommentSummaryDialog />
      <ExportConvertDialog />
      <ConvertFromFilesDialog />
      <OcrDialog />
      <OptimizePdfDialog />
      <FlattenPdfDialog />
      <StandardsConvertDialog />
      <PreflightDialog />
      <FormAutoDetectDialog />
      <FormCalcValidateDialog />
      <FormDataIoDialog />
      <FormAggregateDialog />
      <AccessibilityDialog />
      <ReadOutLoudBar />

      {toast && (
        <div
          className={`fixed bottom-9 right-4 z-50 flex items-center gap-2 px-3 py-2 rounded-md shadow-lg text-xs font-medium border ${
            toast.kind === 'error'
              ? 'bg-rose-50 text-rose-900 border-rose-300'
              : toast.kind === 'success'
                ? 'bg-emerald-50 text-emerald-900 border-emerald-300'
                : 'bg-slate-900 text-white border-slate-700'
          }`}
        >
          <span>{toast.text}</span>
          <button type="button" onClick={clearToast} className="opacity-70 hover:opacity-100">
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      )}
    </div>
  );
};

export default App;
