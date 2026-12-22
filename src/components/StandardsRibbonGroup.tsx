import React from 'react';
import { Accessibility, CheckCircle2, Printer, ShieldCheck, Tags } from 'lucide-react';
import { TR } from '../i18n/tr';
import { useWorkspaceStore } from '../state/workspaceStore';

const btnCls = (disabled: boolean) =>
  `inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded text-xs font-medium transition-colors whitespace-nowrap ${
    disabled
      ? 'text-slate-400 cursor-not-allowed'
      : 'text-slate-700 hover:bg-slate-100 border border-transparent'
  }`;

export const StandardsRibbonGroup: React.FC = () => {
  const {
    activeDocId,
    tabs,
    setPreflightDialogOpen,
    openStandardsDialog,
    setAccessibilityDialogOpen,
    setSidebar,
    refreshStructureTree,
  } = useWorkspaceStore();

  const hasDoc = Boolean(activeDocId && tabs[activeDocId]);

  return (
    <>
      <button
        type="button"
        disabled={!hasDoc}
        onClick={() => setPreflightDialogOpen(true)}
        className={btnCls(!hasDoc)}
      >
        <CheckCircle2 className="w-4 h-4 text-rose-700" />
        <span>{TR.ribbon.standards.preflight}</span>
      </button>

      <button
        type="button"
        disabled={!hasDoc}
        onClick={() => openStandardsDialog('pdfa')}
        className={btnCls(!hasDoc)}
      >
        <ShieldCheck className="w-4 h-4 text-blue-700" />
        <span>{TR.ribbon.standards.pdfA}</span>
      </button>

      <button
        type="button"
        disabled={!hasDoc}
        onClick={() => openStandardsDialog('pdfx')}
        className={btnCls(!hasDoc)}
      >
        <Printer className="w-4 h-4 text-emerald-700" />
        <span>{TR.ribbon.standards.pdfX}</span>
      </button>

      <span className="mx-1 h-6 w-px bg-slate-200 shrink-0" />

      <button
        type="button"
        disabled={!hasDoc}
        onClick={() => setAccessibilityDialogOpen(true)}
        className={btnCls(!hasDoc)}
      >
        <Accessibility className="w-4 h-4 text-indigo-700" />
        <span>{TR.ribbon.standards.accessibilityCheck}</span>
      </button>

      <button
        type="button"
        disabled={!hasDoc}
        onClick={() => {
          setSidebar('accessibility');
          void refreshStructureTree();
        }}
        className={btnCls(!hasDoc)}
      >
        <Tags className="w-4 h-4 text-cyan-700" />
        <span>{TR.ribbon.standards.structureTags}</span>
      </button>
    </>
  );
};
