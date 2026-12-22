import React, { useState } from 'react';
import { Download, FilePlus2, MapPin, Paperclip, Trash2 } from 'lucide-react';
import { TR } from '../../i18n/tr';
import { useWorkspaceStore } from '../../state/workspaceStore';
import { formatNumberTr, formatPdfDateTr } from '../../lib/annotHelpers';

/** Bayt boyutunu Türkçe ondalık ayırıcıyla okunur biçime dönüştürür. */
export function formatByteSizeTr(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${formatNumberTr(bytes / 1024, 1)} KB`;
  return `${formatNumberTr(bytes / (1024 * 1024), 2)} MB`;
}

export const AttachmentsPanel: React.FC = () => {
  const {
    attachments,
    annotTool,
    setAnnotTool,
    setPrimaryPage,
    addDocumentAttachmentFromDialog,
    extractAttachmentFromDialog,
    deleteAttachmentItem,
  } = useWorkspaceStore();
  const [description, setDescription] = useState('');

  const pinActive = annotTool === 'fileAttachment';

  return (
    <div className="flex flex-col gap-2 text-xs">
      <input
        className="w-full rounded border border-slate-300 dark:border-slate-600 bg-white dark:bg-slate-900 px-2 py-1 text-xs"
        lang="tr"
        placeholder={TR.attachmentsPanel.descPlaceholder}
        value={description}
        onChange={(e) => setDescription(e.target.value)}
      />
      <div className="grid grid-cols-2 gap-1">
        <button
          type="button"
          className="flex items-center justify-center gap-1 rounded bg-blue-600 px-2 py-1 text-white hover:bg-blue-700"
          onClick={async () => {
            await addDocumentAttachmentFromDialog(description.trim());
            setDescription('');
          }}
        >
          <FilePlus2 className="w-3.5 h-3.5" />
          <span className="truncate">{TR.attachmentsPanel.addDocBtn}</span>
        </button>
        <button
          type="button"
          className={`flex items-center justify-center gap-1 rounded border px-2 py-1 ${
            pinActive
              ? 'border-blue-500 bg-blue-50 text-blue-700 dark:bg-blue-950/40 dark:text-blue-300'
              : 'border-slate-300 dark:border-slate-600 hover:bg-slate-100 dark:hover:bg-slate-800'
          }`}
          onClick={() => setAnnotTool(pinActive ? 'none' : 'fileAttachment')}
        >
          <MapPin className="w-3.5 h-3.5" />
          <span className="truncate">{TR.attachmentsPanel.addPagePinBtn}</span>
        </button>
      </div>
      {pinActive && (
        <p className="rounded bg-amber-50 dark:bg-amber-950/40 p-1.5 text-[11px] text-amber-800 dark:text-amber-300">
          {TR.attachmentsPanel.pinHint}
        </p>
      )}

      {attachments.length === 0 ? (
        <p className="text-slate-500">{TR.attachmentsPanel.empty}</p>
      ) : (
        <ul className="space-y-1.5">
          {attachments.map((att) => (
            <li
              key={`${att.filespec_id[0]}-${att.filespec_id[1]}`}
              className="rounded-md border border-slate-200 dark:border-slate-700 p-2"
            >
              <div className="flex items-start gap-1.5">
                <Paperclip className="w-3.5 h-3.5 mt-0.5 shrink-0 text-slate-500" />
                <div className="min-w-0 flex-1">
                  <div className="font-semibold break-all">{att.filename}</div>
                  <div className="mt-0.5 flex flex-wrap items-center gap-1 text-[10px] text-slate-500">
                    {att.scope === 'DocumentLevel' ? (
                      <span className="rounded bg-slate-100 dark:bg-slate-800 px-1">
                        {TR.attachmentsPanel.docLevelTag}
                      </span>
                    ) : (
                      <button
                        type="button"
                        className="rounded bg-indigo-100 dark:bg-indigo-950/50 px-1 text-indigo-700 dark:text-indigo-300 hover:underline"
                        title={TR.annot.jumpToPage}
                        onClick={() => att.page_number && setPrimaryPage(att.page_number)}
                      >
                        {TR.attachmentsPanel.pageLevelTag} · Sayfa {att.page_number ?? '-'}
                      </button>
                    )}
                    <span>{formatByteSizeTr(att.byte_size)}</span>
                    {att.created_date && <span>· {formatPdfDateTr(att.created_date)}</span>}
                  </div>
                  {att.description && (
                    <p className="mt-0.5 break-words text-[11px] text-slate-600 dark:text-slate-300">
                      {att.description}
                    </p>
                  )}
                </div>
              </div>
              <div className="mt-1.5 flex justify-end gap-1">
                <button
                  type="button"
                  className="flex items-center gap-1 rounded border border-slate-300 dark:border-slate-600 px-1.5 py-0.5 hover:bg-slate-100 dark:hover:bg-slate-800"
                  onClick={() => extractAttachmentFromDialog(att)}
                >
                  <Download className="w-3 h-3" />
                  {TR.attachmentsPanel.extractBtn}
                </button>
                <button
                  type="button"
                  className="flex items-center gap-1 rounded border border-red-300 text-red-600 px-1.5 py-0.5 hover:bg-red-50 dark:hover:bg-red-950/40"
                  onClick={() => deleteAttachmentItem(att)}
                >
                  <Trash2 className="w-3 h-3" />
                  {TR.attachmentsPanel.deleteBtn}
                </button>
              </div>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
};
