import React, { useEffect, useState } from 'react';
import { X } from 'lucide-react';
import { TR } from '../i18n/tr';
import { useWorkspaceStore } from '../state/workspaceStore';
import type { DocumentMetadata } from '../types/pdf';

export const MetadataDialog: React.FC = () => {
  const {
    tabs,
    activeDocId,
    metadataDialogOpen,
    setMetadataDialogOpen,
    updateActiveMetadata,
  } = useWorkspaceStore();

  const activeTab = activeDocId ? tabs[activeDocId] : undefined;
  const [form, setForm] = useState<DocumentMetadata>({
    title: '',
    author: '',
    subject: '',
    keywords: '',
    creator: '',
    producer: '',
    creation_date: '',
    mod_date: '',
  });

  useEffect(() => {
    if (activeTab && metadataDialogOpen) {
      setForm(activeTab.summary.metadata);
    }
  }, [activeTab, metadataDialogOpen]);

  if (!metadataDialogOpen || !activeTab) return null;

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    await updateActiveMetadata(form);
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/40 p-4">
      <form
        onSubmit={(e) => void handleSubmit(e)}
        className="w-full max-w-lg bg-white rounded-lg shadow-xl border border-slate-300 overflow-hidden"
      >
        <div className="flex items-center justify-between px-4 py-3 bg-slate-50 border-b border-slate-200">
          <h2 className="text-sm font-semibold text-slate-900">
            {TR.metadataDialog.title}
          </h2>
          <button
            type="button"
            onClick={() => setMetadataDialogOpen(false)}
            className="p-1 rounded hover:bg-slate-200 text-slate-500"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 space-y-3 text-xs">
          {(
            [
              ['title', TR.metadataDialog.docTitle],
              ['author', TR.metadataDialog.author],
              ['subject', TR.metadataDialog.subject],
              ['keywords', TR.metadataDialog.keywords],
              ['creator', TR.metadataDialog.creator],
              ['producer', TR.metadataDialog.producer],
            ] as const
          ).map(([field, label]) => (
            <div key={field} className="grid grid-cols-3 items-center gap-2">
              <label className="font-medium text-slate-700">{label}</label>
              <input
                type="text"
                value={form[field]}
                onChange={(e) => setForm({ ...form, [field]: e.target.value })}
                className="col-span-2 px-2.5 py-1.5 border border-slate-300 rounded focus:outline-none focus:border-blue-600"
              />
            </div>
          ))}
        </div>

        <div className="flex justify-end gap-2 px-4 py-3 bg-slate-50 border-t border-slate-200">
          <button
            type="button"
            onClick={() => setMetadataDialogOpen(false)}
            className="px-3 py-1.5 rounded border border-slate-300 text-xs font-medium text-slate-700 hover:bg-slate-100"
          >
            {TR.metadataDialog.cancel}
          </button>
          <button
            type="submit"
            className="px-3 py-1.5 rounded bg-blue-700 text-white text-xs font-medium hover:bg-blue-800"
          >
            {TR.metadataDialog.apply}
          </button>
        </div>
      </form>
    </div>
  );
};
