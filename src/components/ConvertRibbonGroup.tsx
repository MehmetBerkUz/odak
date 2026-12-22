import React from 'react';
import {
  Archive,
  FileCode2,
  FilePlus2,
  FileSpreadsheet,
  FileText,
  Image as ImageIcon,
  Layers,
  Presentation,
  ScanText,
} from 'lucide-react';
import { TR } from '../i18n/tr';
import { useWorkspaceStore } from '../state/workspaceStore';

const ic = 'w-4 h-4';

interface BtnProps {
  icon: React.ReactNode;
  label: string;
  disabled?: boolean;
  onClick: () => void;
}

const ConvertBtn: React.FC<BtnProps> = ({ icon, label, disabled = false, onClick }) => (
  <button
    type="button"
    title={label}
    disabled={disabled}
    onClick={onClick}
    className={`inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded text-xs font-medium transition-colors whitespace-nowrap ${
      disabled
        ? 'text-slate-400 cursor-not-allowed'
        : 'text-slate-700 hover:bg-slate-100 border border-transparent'
    }`}
  >
    {icon}
    <span>{label}</span>
  </button>
);

export const ConvertRibbonGroup: React.FC = () => {
  const {
    tabs,
    activeDocId,
    openExportConvertDialog,
    setFromFilesDialogOpen,
    setOcrDialogOpen,
  } = useWorkspaceStore();

  const hasDoc = Boolean(activeDocId && tabs[activeDocId]);

  return (
    <>
      <ConvertBtn
        icon={<FileText className={`${ic} text-blue-700`} />}
        label={TR.ribbon.convert.toWord}
        disabled={!hasDoc}
        onClick={() => openExportConvertDialog('docx')}
      />
      <ConvertBtn
        icon={<FileSpreadsheet className={`${ic} text-emerald-700`} />}
        label={TR.ribbon.convert.toExcel}
        disabled={!hasDoc}
        onClick={() => openExportConvertDialog('xlsx')}
      />
      <ConvertBtn
        icon={<Presentation className={`${ic} text-amber-700`} />}
        label={TR.ribbon.convert.toPowerPoint}
        disabled={!hasDoc}
        onClick={() => openExportConvertDialog('pptx')}
      />
      <ConvertBtn
        icon={<FileCode2 className={`${ic} text-indigo-700`} />}
        label={TR.ribbon.convert.toHtml}
        disabled={!hasDoc}
        onClick={() => openExportConvertDialog('html')}
      />
      <ConvertBtn
        icon={<ImageIcon className={`${ic} text-purple-700`} />}
        label={TR.ribbon.convert.toImage}
        disabled={!hasDoc}
        onClick={() => openExportConvertDialog('images')}
      />

      <span className="mx-1 h-6 w-px bg-slate-200 shrink-0" />

      <ConvertBtn
        icon={<FilePlus2 className={`${ic} text-purple-700`} />}
        label={TR.ribbon.convert.fromFiles}
        onClick={() => setFromFilesDialogOpen(true)}
      />
      <ConvertBtn
        icon={<ScanText className={`${ic} text-purple-700`} />}
        label={TR.ribbon.convert.ocr}
        disabled={!hasDoc}
        onClick={() => setOcrDialogOpen(true)}
      />

      <span className="mx-1 h-6 w-px bg-slate-200 shrink-0" />

      <ConvertBtn
        icon={<Archive className={`${ic} text-emerald-700`} />}
        label={TR.ribbon.convert.compress}
        disabled={!hasDoc}
        onClick={() => useWorkspaceStore.getState().setOptimizeDialogOpen(true)}
      />
      <ConvertBtn
        icon={<Layers className={`${ic} text-amber-700`} />}
        label={TR.ribbon.convert.flatten}
        disabled={!hasDoc}
        onClick={() => useWorkspaceStore.getState().setFlattenDialogOpen(true)}
      />
    </>
  );
};
