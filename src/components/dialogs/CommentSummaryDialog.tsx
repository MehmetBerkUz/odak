import React, { useEffect, useState } from 'react';
import { FileText, X } from 'lucide-react';
import { TR } from '../../i18n/tr';
import { useWorkspaceStore } from '../../state/workspaceStore';
import type { AnnotationSortBy, CommentSummaryFormat } from '../../types/pdf';

export const CommentSummaryDialog: React.FC = () => {
  const {
    commentSummaryDialogOpen,
    annotSortBy,
    setCommentSummaryDialogOpen,
    exportCommentSummaryFromDialog,
  } = useWorkspaceStore();

  const [format, setFormat] = useState<CommentSummaryFormat>('Pdf');
  const [useFiltered, setUseFiltered] = useState<boolean>(false);
  const [sortBy, setSortBy] = useState<AnnotationSortBy>(annotSortBy);

  useEffect(() => {
    if (!commentSummaryDialogOpen) return;
    setSortBy(annotSortBy);
  }, [commentSummaryDialogOpen, annotSortBy]);

  if (!commentSummaryDialogOpen) return null;

  return (
    <div className="fixed inset-0 z-50 bg-slate-900/50 flex items-center justify-center p-4">
      <div className="bg-white rounded-lg shadow-xl border border-slate-300 w-full max-w-md overflow-hidden">
        <div className="flex items-center justify-between px-4 py-3 bg-slate-50 border-b border-slate-200">
          <div className="flex items-center gap-2 text-sm font-semibold text-slate-900">
            <FileText className="w-4 h-4 text-blue-700" />
            <span>{TR.commentSummaryDialog.title}</span>
          </div>
          <button
            type="button"
            onClick={() => setCommentSummaryDialogOpen(false)}
            className="p-1 rounded hover:bg-slate-200 text-slate-500"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 space-y-3 text-xs">
          <div className="space-y-1.5">
            <div className="font-medium text-slate-700">{TR.commentSummaryDialog.formatLabel}</div>
            {(
              [
                ['Pdf', TR.commentSummaryDialog.formatPdf],
                ['Html', TR.commentSummaryDialog.formatHtml],
                ['Csv', TR.commentSummaryDialog.formatCsv],
              ] as [CommentSummaryFormat, string][]
            ).map(([fmt, label]) => (
              <label
                key={fmt}
                className="flex items-center gap-2 p-2 rounded border border-slate-200 hover:bg-slate-50 cursor-pointer"
              >
                <input
                  type="radio"
                  name="summaryFmt"
                  checked={format === fmt}
                  onChange={() => setFormat(fmt)}
                />
                <span>{label}</span>
              </label>
            ))}
          </div>

          <div className="space-y-1.5">
            <div className="font-medium text-slate-700">{TR.commentSummaryDialog.scopeLabel}</div>
            <label className="flex items-center gap-2 text-slate-700">
              <input
                type="radio"
                name="summaryScope"
                checked={!useFiltered}
                onChange={() => setUseFiltered(false)}
              />
              <span>{TR.commentSummaryDialog.scopeAll}</span>
            </label>
            <label className="flex items-center gap-2 text-slate-700">
              <input
                type="radio"
                name="summaryScope"
                checked={useFiltered}
                onChange={() => setUseFiltered(true)}
              />
              <span>{TR.commentSummaryDialog.scopeFiltered}</span>
            </label>
          </div>

          <div>
            <label className="block font-medium text-slate-700 mb-1">
              {TR.commentSummaryDialog.sortLabel}
            </label>
            <select
              value={sortBy}
              onChange={(e) => setSortBy(e.target.value as AnnotationSortBy)}
              className="w-full px-2.5 py-1.5 border border-slate-300 rounded bg-white"
            >
              <option value="Page">{TR.annot.sortPage}</option>
              <option value="Author">{TR.annot.sortAuthor}</option>
              <option value="Kind">{TR.annot.sortKind}</option>
              <option value="ModifiedDate">{TR.annot.sortDate}</option>
            </select>
          </div>
        </div>

        <div className="flex justify-end gap-2 px-4 py-3 bg-slate-50 border-t border-slate-200">
          <button
            type="button"
            onClick={() => setCommentSummaryDialogOpen(false)}
            className="px-3 py-1.5 rounded border border-slate-300 bg-white text-xs text-slate-700 hover:bg-slate-100"
          >
            {TR.metadataDialog.cancel}
          </button>
          <button
            type="button"
            onClick={() => void exportCommentSummaryFromDialog(format, useFiltered, sortBy)}
            className="px-3 py-1.5 rounded bg-blue-700 text-white text-xs font-semibold hover:bg-blue-800"
          >
            {TR.commentSummaryDialog.exportBtn}
          </button>
        </div>
      </div>
    </div>
  );
};
