import React, { useEffect, useState } from 'react';
import { ArrowDown, ArrowUp, Files, Plus, Trash2, X } from 'lucide-react';
import { TR } from '../../i18n/tr';
import { pickMultiMergeFiles } from '../../lib/ipc';
import { reorderArray } from '../../lib/pageHelpers';
import { useWorkspaceStore } from '../../state/workspaceStore';
import type { MergeSourceInput } from '../../types/pdf';

interface QueueItem {
  id: string;
  path: string;
  bookmarkTitle: string;
}

function fileBasename(p: string): string {
  const parts = p.split(/[\\/]/);
  return parts[parts.length - 1] || p;
}

function fileStem(p: string): string {
  const base = fileBasename(p);
  const dot = base.lastIndexOf('.');
  return dot > 0 ? base.slice(0, dot) : base;
}

export const MergeFilesDialog: React.FC = () => {
  const {
    mergeDialogOpen,
    setMergeDialogOpen,
    activeDocId,
    tabs,
    mergeFilesToNewDoc,
    appendFilesToActiveDoc,
  } = useWorkspaceStore();

  const activeTab = activeDocId ? tabs[activeDocId] : undefined;
  const pageCount = activeTab?.summary.page_count ?? 1;

  const [items, setItems] = useState<QueueItem[]>([]);
  const [addBookmarks, setAddBookmarks] = useState<boolean>(true);
  const [insertAfterPage, setInsertAfterPage] = useState<number>(pageCount);

  useEffect(() => {
    if (!mergeDialogOpen) return;
    setInsertAfterPage(pageCount);
  }, [mergeDialogOpen, activeDocId, pageCount]);

  if (!mergeDialogOpen) return null;

  const handleAddFiles = async () => {
    const picked = await pickMultiMergeFiles();
    if (picked.length === 0) return;
    setItems((prev) => [
      ...prev,
      ...picked.map((p, i) => ({
        id: `${Date.now()}-${i}-${Math.random().toString(36).slice(2, 7)}`,
        path: p,
        bookmarkTitle: fileStem(p),
      })),
    ]);
  };

  const toSources = (): MergeSourceInput[] =>
    items.map((it) => ({
      path: it.path,
      bookmark_title: it.bookmarkTitle.trim() || null,
    }));

  return (
    <div className="fixed inset-0 z-50 bg-slate-900/45 flex items-center justify-center p-4">
      <div className="w-full max-w-2xl bg-white rounded-lg border border-slate-300 shadow-xl overflow-hidden text-xs">
        <div className="flex items-center justify-between px-4 py-3 bg-slate-50 border-b border-slate-200">
          <div className="flex items-center gap-2 font-bold text-slate-900 text-sm">
            <Files className="w-4 h-4 text-emerald-700" />
            <span>{TR.pagesDialogs.merge.title}</span>
          </div>
          <button
            type="button"
            onClick={() => setMergeDialogOpen(false)}
            className="p-1 rounded hover:bg-slate-200 text-slate-600"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 space-y-3">
          <p className="text-slate-600">{TR.pagesDialogs.merge.subtitle}</p>

          <div className="flex items-center justify-between">
            <button
              type="button"
              onClick={() => void handleAddFiles()}
              className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded bg-emerald-700 text-white font-semibold hover:bg-emerald-800"
            >
              <Plus className="w-3.5 h-3.5" />
              {TR.pagesDialogs.merge.addFiles}
            </button>
            <label className="inline-flex items-center gap-2 cursor-pointer text-slate-700">
              <input
                type="checkbox"
                checked={addBookmarks}
                onChange={(e) => setAddBookmarks(e.target.checked)}
              />
              <span>{TR.pagesDialogs.merge.addBookmarks}</span>
            </label>
          </div>

          <div className="border border-slate-200 rounded max-h-64 overflow-y-auto divide-y divide-slate-200 bg-slate-50">
            {items.length === 0 ? (
              <div className="p-6 text-center text-slate-500">
                {TR.pagesDialogs.merge.emptyList}
              </div>
            ) : (
              items.map((item, idx) => (
                <div
                  key={item.id}
                  className="p-2 bg-white flex items-center gap-2"
                >
                  <span className="w-6 text-center font-semibold text-slate-500">
                    {idx + 1}.
                  </span>
                  <div className="flex-1 min-w-0 space-y-1">
                    <div className="truncate font-medium text-slate-800" title={item.path}>
                      {fileBasename(item.path)}
                    </div>
                    <input
                      type="text"
                      value={item.bookmarkTitle}
                      placeholder={TR.pagesDialogs.merge.bookmarkLabelPlaceholder}
                      onChange={(e) => {
                        const val = e.target.value;
                        setItems((prev) =>
                          prev.map((row) =>
                            row.id === item.id ? { ...row, bookmarkTitle: val } : row,
                          ),
                        );
                      }}
                      className="w-full px-2 py-1 border border-slate-300 rounded text-[11px]"
                    />
                  </div>
                  <div className="flex items-center gap-1">
                    <button
                      type="button"
                      disabled={idx === 0}
                      title={TR.pagesDialogs.merge.moveUp}
                      onClick={() =>
                        setItems((prev) => reorderArray(prev, idx, idx - 1))
                      }
                      className="p-1 rounded border border-slate-300 hover:bg-slate-100 disabled:opacity-40"
                    >
                      <ArrowUp className="w-3.5 h-3.5" />
                    </button>
                    <button
                      type="button"
                      disabled={idx === items.length - 1}
                      title={TR.pagesDialogs.merge.moveDown}
                      onClick={() =>
                        setItems((prev) => reorderArray(prev, idx, idx + 1))
                      }
                      className="p-1 rounded border border-slate-300 hover:bg-slate-100 disabled:opacity-40"
                    >
                      <ArrowDown className="w-3.5 h-3.5" />
                    </button>
                    <button
                      type="button"
                      title={TR.pagesDialogs.common.remove}
                      onClick={() =>
                        setItems((prev) => prev.filter((row) => row.id !== item.id))
                      }
                      className="p-1 rounded border border-red-200 text-red-700 hover:bg-red-50"
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                    </button>
                  </div>
                </div>
              ))
            )}
          </div>

          {activeTab && (
            <div className="flex items-center gap-2 pt-1">
              <label className="font-medium text-slate-700">
                {TR.pagesDialogs.merge.insertAfter}
              </label>
              <input
                type="number"
                min={0}
                max={pageCount}
                value={Math.min(insertAfterPage, pageCount)}
                onChange={(e) => setInsertAfterPage(Number(e.target.value))}
                className="w-20 px-2 py-1 border border-slate-300 rounded"
              />
            </div>
          )}
        </div>

        <div className="px-4 py-3 bg-slate-50 border-t border-slate-200 flex items-center justify-end gap-2">
          <button
            type="button"
            onClick={() => setMergeDialogOpen(false)}
            className="px-3 py-1.5 rounded border border-slate-300 text-slate-700 hover:bg-slate-100"
          >
            {TR.pagesDialogs.common.cancel}
          </button>
          {activeTab && (
            <button
              type="button"
              disabled={items.length === 0}
              onClick={() =>
                void appendFilesToActiveDoc(
                  toSources(),
                  Math.max(0, Math.min(pageCount, insertAfterPage)),
                  addBookmarks,
                )
              }
              className="px-3 py-1.5 rounded border border-emerald-600 text-emerald-800 font-semibold hover:bg-emerald-50 disabled:opacity-45"
            >
              {TR.pagesDialogs.merge.appendCurrentBtn}
            </button>
          )}
          <button
            type="button"
            disabled={items.length === 0}
            onClick={() => void mergeFilesToNewDoc(toSources(), addBookmarks)}
            className="px-3 py-1.5 rounded bg-blue-700 text-white font-semibold hover:bg-blue-800 disabled:opacity-45"
          >
            {TR.pagesDialogs.merge.mergeToNewBtn}
          </button>
        </div>
      </div>
    </div>
  );
};
