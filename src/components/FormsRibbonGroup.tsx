import React from 'react';
import {
  Calculator,
  CheckSquare,
  ChevronDownSquare,
  CircleDot,
  Download,
  Eraser,
  FileSpreadsheet,
  List,
  PenTool,
  RefreshCw,
  ScanSearch,
  TextCursorInput,
  Upload,
} from 'lucide-react';
import { TR } from '../i18n/tr';
import { useWorkspaceStore } from '../state/workspaceStore';

interface RibbonActionBtnProps {
  icon: React.ReactNode;
  label: string;
  active?: boolean;
  disabled?: boolean;
  onClick: () => void;
}

const RibbonActionBtn: React.FC<RibbonActionBtnProps> = ({
  icon,
  label,
  active,
  disabled,
  onClick,
}) => (
  <button
    type="button"
    disabled={disabled}
    onClick={onClick}
    title={label}
    className={`flex items-center gap-1.5 px-2.5 py-1.5 rounded text-xs font-medium whitespace-nowrap transition-colors border ${
      active
        ? 'bg-cyan-100 text-cyan-950 border-cyan-500'
        : disabled
          ? 'text-slate-400 border-transparent cursor-not-allowed'
          : 'text-slate-700 border-transparent hover:bg-slate-200 hover:border-slate-300'
    }`}
  >
    {icon}
    <span>{label}</span>
  </button>
);

export const FormsRibbonGroup: React.FC = () => {
  const {
    activeDocId,
    formDesignerMode,
    activeFormTool,
    formBusy,
    setFormDesignerMode,
    setFormTool,
    setFormAutoDetectDialogOpen,
    setFormCalcDialogOpen,
    openFormDataIoDialog,
    setFormAggregateDialogOpen,
    recalculateForm,
    clearFormValues,
  } = useWorkspaceStore();

  const hasDoc = Boolean(activeDocId);

  return (
    <>
      <RibbonActionBtn
        icon={<PenTool className="w-4 h-4 text-cyan-700" />}
        label={TR.ribbon.forms.formMode}
        active={formDesignerMode}
        disabled={!hasDoc}
        onClick={() => setFormDesignerMode(!formDesignerMode)}
      />
      <RibbonActionBtn
        icon={<ScanSearch className="w-4 h-4 text-emerald-700" />}
        label={TR.ribbon.forms.autoDetect}
        disabled={!hasDoc}
        onClick={() => setFormAutoDetectDialogOpen(true)}
      />

      <div className="w-px h-6 bg-slate-300 mx-1" />

      <RibbonActionBtn
        icon={<TextCursorInput className="w-4 h-4 text-blue-700" />}
        label={TR.ribbon.forms.textField}
        active={activeFormTool === 'Text'}
        disabled={!hasDoc}
        onClick={() => setFormTool('Text')}
      />
      <RibbonActionBtn
        icon={<CheckSquare className="w-4 h-4 text-sky-700" />}
        label={TR.ribbon.forms.checkbox}
        active={activeFormTool === 'Checkbox'}
        disabled={!hasDoc}
        onClick={() => setFormTool('Checkbox')}
      />
      <RibbonActionBtn
        icon={<CircleDot className="w-4 h-4 text-violet-700" />}
        label={TR.ribbon.forms.radio}
        active={activeFormTool === 'Radio'}
        disabled={!hasDoc}
        onClick={() => setFormTool('Radio')}
      />
      <RibbonActionBtn
        icon={<ChevronDownSquare className="w-4 h-4 text-indigo-700" />}
        label={TR.ribbon.forms.dropdown}
        active={activeFormTool === 'Dropdown'}
        disabled={!hasDoc}
        onClick={() => setFormTool('Dropdown')}
      />
      <RibbonActionBtn
        icon={<List className="w-4 h-4 text-teal-700" />}
        label={TR.formsDialogs.listBoxTool}
        active={activeFormTool === 'ListBox'}
        disabled={!hasDoc}
        onClick={() => setFormTool('ListBox')}
      />

      <div className="w-px h-6 bg-slate-300 mx-1" />

      <RibbonActionBtn
        icon={<Calculator className="w-4 h-4 text-indigo-700" />}
        label={TR.ribbon.forms.calculations}
        disabled={!hasDoc}
        onClick={() => setFormCalcDialogOpen(true)}
      />
      <RibbonActionBtn
        icon={<RefreshCw className={`w-4 h-4 text-emerald-700 ${formBusy ? 'animate-spin' : ''}`} />}
        label={TR.formsDialogs.recalculateBtn}
        disabled={!hasDoc || formBusy}
        onClick={() => void recalculateForm()}
      />
      <RibbonActionBtn
        icon={<Eraser className="w-4 h-4 text-amber-700" />}
        label={TR.formsDialogs.clearFormBtn}
        disabled={!hasDoc || formBusy}
        onClick={() => void clearFormValues()}
      />

      <div className="w-px h-6 bg-slate-300 mx-1" />

      <RibbonActionBtn
        icon={<Upload className="w-4 h-4 text-blue-700" />}
        label={TR.ribbon.forms.importData}
        disabled={!hasDoc}
        onClick={() => openFormDataIoDialog('import')}
      />
      <RibbonActionBtn
        icon={<Download className="w-4 h-4 text-slate-700" />}
        label={TR.ribbon.forms.exportData}
        disabled={!hasDoc}
        onClick={() => openFormDataIoDialog('export')}
      />
      <RibbonActionBtn
        icon={<FileSpreadsheet className="w-4 h-4 text-emerald-800" />}
        label={TR.ribbon.forms.aggregateSpreadsheet}
        onClick={() => setFormAggregateDialogOpen(true)}
      />
    </>
  );
};
