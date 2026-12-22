import React from 'react';
import { FileText, Plus, X } from 'lucide-react';
import { useWorkspaceStore } from '../state/workspaceStore';
import { TR } from '../i18n/tr';

export const TabBar: React.FC = () => {
  const {
    tabs,
    tabOrder,
    activeDocId,
    setActiveDoc,
    closeDocument,
    createBlankDocument,
  } = useWorkspaceStore();

  return (
    <div className="flex items-center bg-slate-200/80 border-b border-slate-300 px-2 pt-1.5 gap-1 overflow-x-auto">
      <div className="flex items-center gap-1.5 pr-3 mr-1 border-r border-slate-300 pb-1.5">
        <span className="inline-flex items-center justify-center w-6 h-6 rounded bg-blue-700 text-white text-xs font-bold tracking-tight">
          OP
        </span>
        <span className="text-xs font-semibold text-slate-800">{TR.app.name}</span>
        <span className="hidden sm:inline-block text-[10px] font-medium px-1.5 py-0.5 rounded-full bg-emerald-100 text-emerald-800 border border-emerald-200">
          {TR.app.offlineBadge}
        </span>
      </div>

      {tabOrder.map((docId) => {
        const tab = tabs[docId];
        if (!tab) return null;
        const active = docId === activeDocId;
        return (
          <div
            key={docId}
            onClick={() => setActiveDoc(docId)}
            className={`group flex items-center gap-2 max-w-[220px] px-3 py-1.5 rounded-t-md text-xs cursor-pointer border border-b-0 transition-colors ${
              active
                ? 'bg-white text-slate-900 border-slate-300 font-medium shadow-sm'
                : 'bg-slate-100/70 text-slate-600 border-transparent hover:bg-slate-100'
            }`}
          >
            <FileText className="w-3.5 h-3.5 shrink-0 text-blue-700" />
            <span className="truncate">{tab.summary.display_name}</span>
            {tab.summary.dirty && (
              <span
                title={TR.tabs.unsavedTooltip}
                className="w-2 h-2 rounded-full bg-amber-500 shrink-0"
              />
            )}
            <button
              type="button"
              title={TR.tabs.closeTab}
              onClick={(e) => {
                e.stopPropagation();
                void closeDocument(docId);
              }}
              className="ml-auto p-0.5 rounded hover:bg-slate-200 text-slate-400 hover:text-slate-700"
            >
              <X className="w-3 h-3" />
            </button>
          </div>
        );
      })}

      <button
        type="button"
        onClick={() => void createBlankDocument()}
        title={TR.ribbon.file.newBlankTip}
        className="ml-1 mb-1 p-1 rounded hover:bg-slate-300/70 text-slate-600 hover:text-slate-900"
      >
        <Plus className="w-4 h-4" />
      </button>
    </div>
  );
};
