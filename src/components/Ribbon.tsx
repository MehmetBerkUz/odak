import React from 'react';
import { StandardsRibbonGroup } from './StandardsRibbonGroup';
import {
  AlignJustify,
  BookOpen,
  Box,
  Columns2,
  Combine,
  Crop,
  Droplets,
  FileOutput,
  FilePlus,
  FilePlus2,
  Files,
  FolderOpen,
  Hash,
  ImagePlus,
  Info,
  LayoutGrid,
  Link2,
  Maximize2,
  MousePointer2,
  Palette,
  PanelTop,
  PlusSquare,
  Redo2,
  RefreshCw,
  Rows2,
  Save,
  SaveAll,
  ScanLine,
  Scissors,
  Shapes,
  Square,
  Type,
  Undo2,
  Video,
  Volume2,
  ZoomIn,
  ZoomOut,
} from 'lucide-react';
import { TR } from '../i18n/tr';
import { useWorkspaceStore } from '../state/workspaceStore';
import { AnnotateRibbonGroup } from './AnnotateRibbonGroup';
import { ConvertRibbonGroup } from './ConvertRibbonGroup';
import { FormsRibbonGroup } from './FormsRibbonGroup';
import type { RibbonTabId, VectorShapeKind } from '../types/pdf';

const RIBBON_ORDER: RibbonTabId[] = [
  'file',
  'view',
  'edit',
  'pages',
  'annotate',
  'convert',
  'forms',
  'standards',
];

interface ToolBtnProps {
  icon: React.ReactNode;
  label: string;
  title?: string;
  active?: boolean;
  disabled?: boolean;
  onClick?: () => void;
}

const ToolBtn: React.FC<ToolBtnProps> = ({
  icon,
  label,
  title,
  active = false,
  disabled = false,
  onClick,
}) => (
  <button
    type="button"
    title={title ?? label}
    disabled={disabled}
    onClick={onClick}
    className={`inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded text-xs font-medium transition-colors whitespace-nowrap ${
      disabled
        ? 'text-slate-400 cursor-not-allowed'
        : active
          ? 'bg-blue-50 text-blue-800 border border-blue-300'
          : 'text-slate-700 hover:bg-slate-100 border border-transparent'
    }`}
  >
    {icon}
    <span>{label}</span>
  </button>
);

export const Ribbon: React.FC = () => {
  const {
    tabs,
    activeDocId,
    activeRibbonTab,
    splitView,
    readingMode,
    reflowMode,
    zoomPercent,
    editTool,
    activeShapeKind,
    setRibbonTab,
    createBlankDocument,
    openDocumentFromDialog,
    saveActiveDocument,
    saveActiveDocumentAs,
    undoActive,
    redoActive,
    setMetadataDialogOpen,
    setSplitView,
    toggleReadingMode,
    toggleReflowMode,
    setZoomPercent,
    setEditTool,
    setActiveShapeKind,
    joinSelectedBlocks,
    insertImageFromDialog,
    setHeaderFooterDialogOpen,
    openWatermarkDialog,
    embedMultimediaFromDialog,
    setMergeDialogOpen,
    setSplitDialogOpen,
    setOrganizerModalOpen,
    openReplacePagesDialog,
    setInsertBlankDialogOpen,
    setScanDialogOpen,
    openCropResizeDialog,
    setBatesDialogOpen,
    ttsBarOpen,
    setTtsBarOpen,
  } = useWorkspaceStore();

  const activeTab = activeDocId ? tabs[activeDocId] : undefined;
  const hasDoc = Boolean(activeTab);

  return (
    <div className="bg-white border-b border-slate-300 shadow-xs">
      {/* Sekme Başlıkları */}
      <div className="flex items-center gap-1 px-3 pt-1 border-b border-slate-200 bg-slate-50 overflow-x-auto">
        {RIBBON_ORDER.map((tabId) => {
          const isCurrent = activeRibbonTab === tabId;
          return (
            <button
              key={tabId}
              type="button"
              onClick={() => setRibbonTab(tabId)}
              className={`px-3 py-1.5 text-xs font-medium rounded-t transition-colors whitespace-nowrap ${
                isCurrent
                  ? 'bg-white text-blue-800 border border-b-0 border-slate-200 -mb-px'
                  : 'text-slate-600 hover:text-slate-900 hover:bg-slate-100'
              }`}
            >
              {TR.ribbonTabs[tabId]}
            </button>
          );
        })}

        {/* Hızlı Geri Al / Yinele */}
        <div className="ml-auto flex items-center gap-1 pb-1">
          <ToolBtn
            icon={<Undo2 className="w-3.5 h-3.5" />}
            label={
              activeTab?.summary.undo_label
                ? `${TR.ribbon.file.undo}: ${activeTab.summary.undo_label}`
                : TR.ribbon.file.undo
            }
            disabled={!activeTab?.summary.can_undo}
            onClick={() => void undoActive()}
          />
          <ToolBtn
            icon={<Redo2 className="w-3.5 h-3.5" />}
            label={
              activeTab?.summary.redo_label
                ? `${TR.ribbon.file.redo}: ${activeTab.summary.redo_label}`
                : TR.ribbon.file.redo
            }
            disabled={!activeTab?.summary.can_redo}
            onClick={() => void redoActive()}
          />
        </div>
      </div>

      {/* Etkin Şerit Komutları */}
      <div className="flex items-center gap-1.5 px-3 py-2 overflow-x-auto min-h-[46px]">
        {activeRibbonTab === 'file' && (
          <>
            <ToolBtn
              icon={<FilePlus2 className="w-4 h-4 text-blue-700" />}
              label={TR.ribbon.file.newBlank}
              title={TR.ribbon.file.newBlankTip}
              onClick={() => void createBlankDocument()}
            />
            <ToolBtn
              icon={<FolderOpen className="w-4 h-4 text-amber-700" />}
              label={TR.ribbon.file.open}
              title={TR.ribbon.file.openTip}
              onClick={() => void openDocumentFromDialog()}
            />
            <div className="w-px h-5 bg-slate-200 mx-1" />
            <ToolBtn
              icon={<Save className="w-4 h-4 text-emerald-700" />}
              label={TR.ribbon.file.save}
              title={TR.ribbon.file.saveTip}
              disabled={!hasDoc}
              onClick={() => void saveActiveDocument()}
            />
            <ToolBtn
              icon={<SaveAll className="w-4 h-4 text-emerald-700" />}
              label={TR.ribbon.file.saveAs}
              title={TR.ribbon.file.saveAsTip}
              disabled={!hasDoc}
              onClick={() => void saveActiveDocumentAs()}
            />
            <div className="w-px h-5 bg-slate-200 mx-1" />
            <ToolBtn
              icon={<Info className="w-4 h-4 text-slate-700" />}
              label={TR.ribbon.file.properties}
              title={TR.ribbon.file.propertiesTip}
              disabled={!hasDoc}
              onClick={() => setMetadataDialogOpen(true)}
            />
          </>
        )}

        {activeRibbonTab === 'view' && (
          <>
            <ToolBtn
              icon={<Square className="w-4 h-4" />}
              label={TR.ribbon.view.splitNone}
              active={splitView === 'none'}
              onClick={() => setSplitView('none')}
            />
            <ToolBtn
              icon={<Columns2 className="w-4 h-4" />}
              label={TR.ribbon.view.splitVertical}
              active={splitView === 'vertical'}
              onClick={() => setSplitView('vertical')}
            />
            <ToolBtn
              icon={<Rows2 className="w-4 h-4" />}
              label={TR.ribbon.view.splitHorizontal}
              active={splitView === 'horizontal'}
              onClick={() => setSplitView('horizontal')}
            />
            <div className="w-px h-5 bg-slate-200 mx-1" />
            <ToolBtn
              icon={<BookOpen className="w-4 h-4 text-indigo-700" />}
              label={TR.ribbon.view.readingMode}
              title={TR.ribbon.view.readingModeTip}
              active={readingMode}
              disabled={!hasDoc}
              onClick={toggleReadingMode}
            />
            <ToolBtn
              icon={<AlignJustify className="w-4 h-4 text-indigo-700" />}
              label={TR.ribbon.view.reflowMode}
              title={TR.ribbon.view.reflowModeTip}
              active={reflowMode}
              disabled={!hasDoc}
              onClick={toggleReflowMode}
            />
            <div className="w-px h-5 bg-slate-200 mx-1" />
            <ToolBtn
              icon={<ZoomOut className="w-4 h-4" />}
              label={TR.ribbon.view.zoomOut}
              disabled={!hasDoc}
              onClick={() => setZoomPercent(zoomPercent - 15)}
            />
            <span className="text-xs font-semibold text-slate-700 px-1.5 min-w-[44px] text-center">
              %{zoomPercent}
            </span>
            <ToolBtn
              icon={<ZoomIn className="w-4 h-4" />}
              label={TR.ribbon.view.zoomIn}
              disabled={!hasDoc}
              onClick={() => setZoomPercent(zoomPercent + 15)}
            />
            <ToolBtn
              icon={<Maximize2 className="w-4 h-4" />}
              label={TR.ribbon.view.fitPage}
              disabled={!hasDoc}
              onClick={() => setZoomPercent(100)}
            />
            <div className="w-px h-5 bg-slate-200 mx-1" />
            <ToolBtn
              icon={<Volume2 className="w-4 h-4 text-indigo-700" />}
              label={TR.ribbon.view.readOutLoud}
              title={TR.ribbon.view.readOutLoudTip}
              active={ttsBarOpen}
              disabled={!hasDoc}
              onClick={() => setTtsBarOpen(!ttsBarOpen)}
            />
          </>
        )}

        {activeRibbonTab === 'edit' && (
          <>
            <ToolBtn
              icon={<Type className="w-4 h-4 text-blue-700" />}
              label={TR.ribbon.edit.editParagraph}
              title={TR.ribbon.edit.editParagraphTip}
              active={editTool === 'editText'}
              disabled={!hasDoc}
              onClick={() => setEditTool('editText')}
            />
            <ToolBtn
              icon={<PlusSquare className="w-4 h-4 text-blue-700" />}
              label={TR.editor.addText}
              title={TR.editor.addTextTip}
              active={editTool === 'addText'}
              disabled={!hasDoc}
              onClick={() => setEditTool('addText')}
            />
            <ToolBtn
              icon={<Link2 className="w-4 h-4 text-indigo-700" />}
              label={TR.ribbon.edit.linkBlocks}
              active={editTool === 'linkBlocks'}
              disabled={!hasDoc}
              onClick={() => setEditTool('linkBlocks')}
            />
            <ToolBtn
              icon={<Combine className="w-4 h-4 text-indigo-700" />}
              label={TR.ribbon.edit.joinBlocks}
              disabled={!hasDoc}
              onClick={() => void joinSelectedBlocks()}
            />
            <div className="w-px h-5 bg-slate-200 mx-1" />
            <ToolBtn
              icon={<MousePointer2 className="w-4 h-4 text-emerald-700" />}
              label={TR.ribbon.edit.editObjects}
              active={editTool === 'editObjects'}
              disabled={!hasDoc}
              onClick={() => setEditTool('editObjects')}
            />
            <ToolBtn
              icon={<ImagePlus className="w-4 h-4 text-emerald-700" />}
              label={TR.editor.insertImage}
              title={TR.editor.insertImageTip}
              disabled={!hasDoc}
              onClick={() => void insertImageFromDialog()}
            />
            <ToolBtn
              icon={<Shapes className="w-4 h-4 text-purple-700" />}
              label={TR.editor.addShape}
              title={TR.editor.addShapeTip}
              active={editTool === 'addShape'}
              disabled={!hasDoc}
              onClick={() => setEditTool('addShape')}
            />
            {editTool === 'addShape' && (
              <div className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded bg-purple-50 border border-purple-200">
                {(
                  [
                    ['Rectangle', TR.editor.shapeRect],
                    ['Ellipse', TR.editor.shapeEllipse],
                    ['Line', TR.editor.shapeLine],
                    ['Arrow', TR.editor.shapeArrow],
                  ] as [VectorShapeKind, string][]
                ).map(([kind, lbl]) => (
                  <button
                    key={kind}
                    type="button"
                    onClick={() => setActiveShapeKind(kind)}
                    className={`px-2 py-0.5 rounded text-[11px] font-medium ${
                      activeShapeKind === kind
                        ? 'bg-purple-700 text-white'
                        : 'text-purple-900 hover:bg-purple-100'
                    }`}
                  >
                    {lbl}
                  </button>
                ))}
              </div>
            )}
            <div className="w-px h-5 bg-slate-200 mx-1" />
            <ToolBtn
              icon={<PanelTop className="w-4 h-4 text-slate-700" />}
              label={TR.ribbon.edit.headersFooters}
              disabled={!hasDoc}
              onClick={() => setHeaderFooterDialogOpen(true)}
            />
            <ToolBtn
              icon={<Droplets className="w-4 h-4 text-rose-700" />}
              label={TR.ribbon.edit.watermark}
              disabled={!hasDoc}
              onClick={() => openWatermarkDialog('watermark')}
            />
            <ToolBtn
              icon={<Palette className="w-4 h-4 text-amber-700" />}
              label={TR.ribbon.edit.background}
              disabled={!hasDoc}
              onClick={() => openWatermarkDialog('background')}
            />
            <div className="w-px h-5 bg-slate-200 mx-1" />
            <ToolBtn
              icon={<Link2 className="w-4 h-4 text-blue-700" />}
              label={TR.ribbon.edit.hyperlink}
              active={editTool === 'hyperlink'}
              disabled={!hasDoc}
              onClick={() => setEditTool('hyperlink')}
            />
            <ToolBtn
              icon={<Volume2 className="w-4 h-4 text-indigo-700" />}
              label={TR.editor.insertAudio}
              disabled={!hasDoc}
              onClick={() => void embedMultimediaFromDialog('Audio')}
            />
            <ToolBtn
              icon={<Video className="w-4 h-4 text-indigo-700" />}
              label={TR.editor.insertVideo}
              disabled={!hasDoc}
              onClick={() => void embedMultimediaFromDialog('Video')}
            />
            <ToolBtn
              icon={<Box className="w-4 h-4 text-indigo-700" />}
              label={TR.editor.insert3D}
              disabled={!hasDoc}
              onClick={() => void embedMultimediaFromDialog('Model3D')}
            />
          </>
        )}

        {activeRibbonTab === 'pages' && (
          <>
            <ToolBtn
              icon={<Files className="w-4 h-4 text-emerald-700" />}
              label={TR.ribbon.pages.merge}
              onClick={() => setMergeDialogOpen(true)}
            />
            <ToolBtn
              icon={<Scissors className="w-4 h-4 text-emerald-700" />}
              label={TR.ribbon.pages.split}
              disabled={!hasDoc}
              onClick={() => setSplitDialogOpen(true)}
            />
            <div className="w-px h-5 bg-slate-200 mx-1" />
            <ToolBtn
              icon={<LayoutGrid className="w-4 h-4 text-blue-700" />}
              label={TR.ribbon.pages.organize}
              disabled={!hasDoc}
              onClick={() => setOrganizerModalOpen(true)}
            />
            <ToolBtn
              icon={<FileOutput className="w-4 h-4 text-blue-700" />}
              label={TR.ribbon.pages.extract}
              disabled={!hasDoc}
              onClick={() => setOrganizerModalOpen(true)}
            />
            <ToolBtn
              icon={<RefreshCw className="w-4 h-4 text-emerald-700" />}
              label={TR.ribbon.pages.replace}
              disabled={!hasDoc}
              onClick={() => openReplacePagesDialog(activeTab?.primaryPage ?? 1)}
            />
            <div className="w-px h-5 bg-slate-200 mx-1" />
            <ToolBtn
              icon={<FilePlus className="w-4 h-4 text-emerald-700" />}
              label={TR.ribbon.pages.insertBlank}
              disabled={!hasDoc}
              onClick={() => setInsertBlankDialogOpen(true)}
            />
            <ToolBtn
              icon={<ScanLine className="w-4 h-4 text-emerald-700" />}
              label={TR.ribbon.pages.insertScan}
              disabled={!hasDoc}
              onClick={() => setScanDialogOpen(true)}
            />
            <ToolBtn
              icon={<Crop className="w-4 h-4 text-amber-700" />}
              label={TR.ribbon.pages.cropResize}
              disabled={!hasDoc}
              onClick={() => openCropResizeDialog('crop')}
            />
            <ToolBtn
              icon={<Hash className="w-4 h-4 text-indigo-700" />}
              label={TR.ribbon.pages.bates}
              onClick={() => setBatesDialogOpen(true)}
            />
          </>
        )}

        {activeRibbonTab === 'annotate' && <AnnotateRibbonGroup />}

        {activeRibbonTab === 'convert' && <ConvertRibbonGroup />}

        {activeRibbonTab === 'forms' && <FormsRibbonGroup />}

        {activeRibbonTab === 'standards' && <StandardsRibbonGroup />}
      </div>
    </div>
  );
};
