import React from 'react';
import { TR } from '../i18n/tr';
import { useWorkspaceStore } from '../state/workspaceStore';

export const StatusBar: React.FC = () => {
  const {
    tabs,
    activeDocId,
    zoomPercent,
    splitView,
    reflowMode,
    readingMode,
    renderBackend,
  } = useWorkspaceStore();
  const activeTab = activeDocId ? tabs[activeDocId] : undefined;
  const pageGeom = activeTab?.summary.pages[activeTab.primaryPage - 1];

  return (
    <div className="flex items-center justify-between px-3 py-1 bg-slate-100 border-t border-slate-300 text-[11px] text-slate-600">
      <div className="flex items-center gap-4">
        {activeTab ? (
          <>
            <span>
              <strong>{TR.statusBar.pageOf}:</strong> {activeTab.primaryPage} /{' '}
              {activeTab.summary.page_count}
            </span>
            {pageGeom && (
              <span>
                <strong>{TR.statusBar.dimensions}:</strong>{' '}
                {Math.round(pageGeom.width_pt * 0.352778)} ×{' '}
                {Math.round(pageGeom.height_pt * 0.352778)} mm
              </span>
            )}
            <span>
              <strong>{TR.statusBar.revision}:</strong> #{activeTab.summary.revision}
            </span>
          </>
        ) : (
          <span>{TR.statusBar.offlineReady}</span>
        )}
      </div>

      <div className="flex items-center gap-3">
        {splitView !== 'none' && (
          <span className="px-1.5 py-0.5 rounded bg-blue-100 text-blue-800 font-medium">
            {splitView === 'vertical'
              ? TR.ribbon.view.splitVertical
              : TR.ribbon.view.splitHorizontal}
          </span>
        )}
        {reflowMode && (
          <span className="px-1.5 py-0.5 rounded bg-indigo-100 text-indigo-800 font-medium">
            {TR.ribbon.view.reflowMode}
          </span>
        )}
        {readingMode && (
          <span className="px-1.5 py-0.5 rounded bg-emerald-100 text-emerald-800 font-medium">
            {TR.ribbon.view.readingMode}
          </span>
        )}
        <span>
          <strong>{TR.statusBar.backend}:</strong> {renderBackend}
        </span>
        <span>
          <strong>{TR.statusBar.zoom}:</strong> %{zoomPercent}
        </span>
      </div>
    </div>
  );
};
