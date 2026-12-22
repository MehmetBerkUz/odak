import React, { useMemo, useState } from 'react';
import {
  CornerDownRight,
  Download,
  FileBarChart,
  MessageSquare,
  Pencil,
  RotateCcw,
  Send,
  Trash2,
  Upload,
} from 'lucide-react';
import { TR } from '../../i18n/tr';
import { useWorkspaceStore } from '../../state/workspaceStore';
import {
  filterAnnotationsClient,
  formatPdfDateTr,
  groupAnnotationsWithReplies,
  sortAnnotationsTr,
} from '../../lib/annotHelpers';
import type {
  AnnotationKind,
  AnnotationRecord,
  AnnotationSortBy,
  ReviewState,
} from '../../types/pdf';

const ALL_KINDS = Object.keys(TR.annot.kinds) as AnnotationKind[];
const ALL_STATES = Object.keys(TR.annot.states) as ReviewState[];

function rgbCss(rgb: [number, number, number]): string {
  return `rgb(${Math.round(rgb[0] * 255)}, ${Math.round(rgb[1] * 255)}, ${Math.round(
    rgb[2] * 255,
  )})`;
}

function sameId(a: [number, number] | null, b: [number, number]): boolean {
  return !!a && a[0] === b[0] && a[1] === b[1];
}

interface ItemProps {
  rec: AnnotationRecord;
  replies: AnnotationRecord[];
}

const CommentItem: React.FC<ItemProps> = ({ rec, replies }) => {
  const {
    selectedAnnotId,
    setSelectedAnnotId,
    setPrimaryPage,
    updateAnnotation,
    deleteAnnotation,
    replyToAnnotation,
  } = useWorkspaceStore();

  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(rec.contents);
  const [replyOpen, setReplyOpen] = useState(false);
  const [replyText, setReplyText] = useState('');

  const selected = sameId(selectedAnnotId, rec.annot_id);

  const focus = () => {
    setSelectedAnnotId(rec.annot_id);
    setPrimaryPage(rec.page_number);
  };

  const saveContents = async () => {
    await updateAnnotation({
      page_number: rec.page_number,
      annot_id: rec.annot_id,
      contents: draft,
      author: null,
      subject: null,
      color_rgb: null,
      interior_rgb: undefined,
      opacity: null,
      border_width: null,
      state: null,
      rect: null,
    });
    setEditing(false);
  };

  const changeState = (state: ReviewState) =>
    updateAnnotation({
      page_number: rec.page_number,
      annot_id: rec.annot_id,
      contents: null,
      author: null,
      subject: null,
      color_rgb: null,
      interior_rgb: undefined,
      opacity: null,
      border_width: null,
      state,
      rect: null,
    });

  const sendReply = async () => {
    if (!replyText.trim()) return;
    await replyToAnnotation(rec.page_number, rec.annot_id, replyText);
    setReplyText('');
    setReplyOpen(false);
  };

  return (
    <li
      className={`rounded-md border p-2 text-xs transition-colors ${
        selected
          ? 'border-blue-500 bg-blue-50 dark:bg-blue-950/40'
          : 'border-slate-200 dark:border-slate-700 hover:bg-slate-50 dark:hover:bg-slate-800/60'
      }`}
    >
      <button type="button" className="w-full text-left" onClick={focus} title={TR.annot.jumpToPage}>
        <div className="flex items-center gap-1.5">
          <span
            className="inline-block w-2.5 h-2.5 rounded-sm shrink-0 border border-black/10"
            style={{ backgroundColor: rgbCss(rec.color_rgb) }}
          />
          <span className="font-semibold truncate">{TR.annot.kinds[rec.kind]}</span>
          <span className="ml-auto text-[10px] text-slate-500 shrink-0">
            Sayfa {rec.page_number}
          </span>
        </div>
        <div className="mt-0.5 flex items-center gap-1 text-[10px] text-slate-500">
          <span className="truncate">{rec.author || TR.annot.defaultAuthor}</span>
          <span>·</span>
          <span className="shrink-0">{formatPdfDateTr(rec.modified_date || rec.created_date)}</span>
        </div>
        {rec.measure_display && (
          <div className="mt-1 font-mono text-[11px] text-emerald-700 dark:text-emerald-400">
            {rec.measure_display}
          </div>
        )}
        {rec.attachment_filename && (
          <div className="mt-1 truncate text-[11px] text-indigo-700 dark:text-indigo-300">
            📎 {rec.attachment_filename}
          </div>
        )}
        {!editing && rec.contents && (
          <p className="mt-1 whitespace-pre-wrap break-words text-slate-700 dark:text-slate-200">
            {rec.contents}
          </p>
        )}
      </button>

      {editing && (
        <div className="mt-1.5 space-y-1">
          <textarea
            className="w-full rounded border border-slate-300 dark:border-slate-600 bg-white dark:bg-slate-900 p-1 text-xs"
            rows={3}
            lang="tr"
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
          />
          <div className="flex justify-end gap-1">
            <button
              type="button"
              className="px-2 py-0.5 rounded border border-slate-300 dark:border-slate-600"
              onClick={() => {
                setDraft(rec.contents);
                setEditing(false);
              }}
            >
              İptal
            </button>
            <button
              type="button"
              className="px-2 py-0.5 rounded bg-blue-600 text-white"
              onClick={saveContents}
            >
              {TR.annot.editContentsBtn}
            </button>
          </div>
        </div>
      )}

      <div className="mt-1.5 flex items-center gap-1">
        <select
          className="flex-1 min-w-0 rounded border border-slate-300 dark:border-slate-600 bg-white dark:bg-slate-900 px-1 py-0.5 text-[11px]"
          value={rec.state}
          title={TR.annot.reviewStateLabel}
          onChange={(e) => changeState(e.target.value as ReviewState)}
        >
          {ALL_STATES.map((s) => (
            <option key={s} value={s}>
              {TR.annot.states[s]}
            </option>
          ))}
        </select>
        <button
          type="button"
          className="p-1 rounded hover:bg-slate-200 dark:hover:bg-slate-700"
          title={TR.annot.editContentsBtn}
          onClick={() => {
            setDraft(rec.contents);
            setEditing((v) => !v);
          }}
        >
          <Pencil className="w-3.5 h-3.5" />
        </button>
        <button
          type="button"
          className="p-1 rounded hover:bg-slate-200 dark:hover:bg-slate-700"
          title={TR.annot.replyBtn}
          onClick={() => setReplyOpen((v) => !v)}
        >
          <MessageSquare className="w-3.5 h-3.5" />
        </button>
        <button
          type="button"
          className="p-1 rounded text-red-600 hover:bg-red-100 dark:hover:bg-red-950/50"
          title={TR.annot.deleteAnnotBtn}
          onClick={() => deleteAnnotation(rec.page_number, rec.annot_id)}
        >
          <Trash2 className="w-3.5 h-3.5" />
        </button>
      </div>

      {replies.length > 0 && (
        <ul className="mt-2 space-y-1 border-l-2 border-slate-200 dark:border-slate-700 pl-2">
          {replies.map((r) => (
            <li key={`${r.annot_id[0]}-${r.annot_id[1]}`} className="text-[11px]">
              <div className="flex items-center gap-1 text-slate-500">
                <CornerDownRight className="w-3 h-3" />
                <span className="font-medium text-slate-700 dark:text-slate-200 truncate">
                  {r.author || TR.annot.defaultAuthor}
                </span>
                <span className="ml-auto shrink-0">
                  {formatPdfDateTr(r.modified_date || r.created_date)}
                </span>
                <button
                  type="button"
                  className="p-0.5 rounded text-red-600 hover:bg-red-100 dark:hover:bg-red-950/50"
                  title={TR.annot.deleteAnnotBtn}
                  onClick={() => deleteAnnotation(r.page_number, r.annot_id)}
                >
                  <Trash2 className="w-3 h-3" />
                </button>
              </div>
              <p className="whitespace-pre-wrap break-words pl-4">{r.contents}</p>
            </li>
          ))}
        </ul>
      )}

      {replyOpen && (
        <div className="mt-1.5 flex gap-1">
          <input
            className="flex-1 min-w-0 rounded border border-slate-300 dark:border-slate-600 bg-white dark:bg-slate-900 px-1 py-0.5 text-xs"
            lang="tr"
            placeholder={TR.annot.replyPlaceholder}
            value={replyText}
            onChange={(e) => setReplyText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') void sendReply();
            }}
          />
          <button
            type="button"
            className="p-1 rounded bg-blue-600 text-white disabled:opacity-50"
            title={TR.annot.sendReplyBtn}
            disabled={!replyText.trim()}
            onClick={sendReply}
          >
            <Send className="w-3.5 h-3.5" />
          </button>
        </div>
      )}
    </li>
  );
};

export const CommentsPanel: React.FC = () => {
  const {
    allAnnotations,
    annotFilter,
    annotSortBy,
    setAnnotFilter,
    resetAnnotFilter,
    setAnnotSortBy,
    exportXfdfFromDialog,
    importXfdfFromDialog,
    setCommentSummaryDialogOpen,
  } = useWorkspaceStore();

  const authors = useMemo(() => {
    const collator = new Intl.Collator('tr-TR', { sensitivity: 'base' });
    return Array.from(new Set(allAnnotations.map((a) => a.author).filter(Boolean))).sort(
      collator.compare,
    );
  }, [allAnnotations]);

  const { roots, repliesByParentNm, visibleCount } = useMemo(() => {
    const filtered = filterAnnotationsClient(allAnnotations, annotFilter);
    const grouped = groupAnnotationsWithReplies(filtered);
    const kindLabel = (k: AnnotationKind) => TR.annot.kinds[k];
    const sortedRoots = sortAnnotationsTr(grouped.roots, annotSortBy, kindLabel);
    const sortedReplies: Record<string, AnnotationRecord[]> = {};
    for (const [nm, list] of Object.entries(grouped.repliesByParentNm)) {
      sortedReplies[nm] = sortAnnotationsTr(list, 'ModifiedDate', kindLabel).reverse();
    }
    return { roots: sortedRoots, repliesByParentNm: sortedReplies, visibleCount: filtered.length };
  }, [allAnnotations, annotFilter, annotSortBy]);

  const selectCls =
    'w-full rounded border border-slate-300 dark:border-slate-600 bg-white dark:bg-slate-900 px-1 py-0.5 text-[11px]';

  return (
    <div className="flex flex-col gap-2 text-xs">
      <div className="grid grid-cols-3 gap-1">
        <button
          type="button"
          className="flex flex-col items-center gap-0.5 rounded border border-slate-200 dark:border-slate-700 p-1 hover:bg-slate-100 dark:hover:bg-slate-800"
          title={TR.annot.xfdfImportTitle}
          onClick={() => importXfdfFromDialog('Merge')}
        >
          <Upload className="w-3.5 h-3.5" />
          <span className="text-[10px] leading-tight text-center">XFDF İçe</span>
        </button>
        <button
          type="button"
          className="flex flex-col items-center gap-0.5 rounded border border-slate-200 dark:border-slate-700 p-1 hover:bg-slate-100 dark:hover:bg-slate-800"
          title={TR.annot.xfdfExportTitle}
          onClick={() => exportXfdfFromDialog(false)}
        >
          <Download className="w-3.5 h-3.5" />
          <span className="text-[10px] leading-tight text-center">XFDF Dışa</span>
        </button>
        <button
          type="button"
          className="flex flex-col items-center gap-0.5 rounded border border-slate-200 dark:border-slate-700 p-1 hover:bg-slate-100 dark:hover:bg-slate-800"
          title={TR.ribbon.annotate.commentSummary}
          onClick={() => setCommentSummaryDialogOpen(true)}
        >
          <FileBarChart className="w-3.5 h-3.5" />
          <span className="text-[10px] leading-tight text-center">Özet</span>
        </button>
      </div>

      <input
        className="w-full rounded border border-slate-300 dark:border-slate-600 bg-white dark:bg-slate-900 px-2 py-1 text-xs"
        lang="tr"
        placeholder={TR.annot.searchPlaceholder}
        value={annotFilter.query ?? ''}
        onChange={(e) => setAnnotFilter({ query: e.target.value || null })}
      />

      <div className="grid grid-cols-2 gap-1">
        <select
          className={selectCls}
          value={annotFilter.kinds?.[0] ?? ''}
          onChange={(e) =>
            setAnnotFilter({ kinds: e.target.value ? [e.target.value as AnnotationKind] : null })
          }
        >
          <option value="">{TR.annot.allKinds}</option>
          {ALL_KINDS.map((k) => (
            <option key={k} value={k}>
              {TR.annot.kinds[k]}
            </option>
          ))}
        </select>
        <select
          className={selectCls}
          value={annotFilter.states?.[0] ?? ''}
          onChange={(e) =>
            setAnnotFilter({ states: e.target.value ? [e.target.value as ReviewState] : null })
          }
        >
          <option value="">{TR.annot.allStates}</option>
          {ALL_STATES.map((s) => (
            <option key={s} value={s}>
              {TR.annot.states[s]}
            </option>
          ))}
        </select>
        <select
          className={selectCls}
          value={annotFilter.authors?.[0] ?? ''}
          onChange={(e) => setAnnotFilter({ authors: e.target.value ? [e.target.value] : null })}
        >
          <option value="">{TR.annot.allAuthors}</option>
          {authors.map((a) => (
            <option key={a} value={a}>
              {a}
            </option>
          ))}
        </select>
        <select
          className={selectCls}
          value={annotSortBy}
          title={TR.annot.sortByLabel}
          onChange={(e) => setAnnotSortBy(e.target.value as AnnotationSortBy)}
        >
          <option value="Page">{TR.annot.sortPage}</option>
          <option value="Author">{TR.annot.sortAuthor}</option>
          <option value="Kind">{TR.annot.sortKind}</option>
          <option value="ModifiedDate">{TR.annot.sortDate}</option>
        </select>
      </div>

      <div className="flex items-center justify-between text-[10px] text-slate-500">
        <span>
          {visibleCount} / {allAnnotations.length} açıklama
        </span>
        <button
          type="button"
          className="flex items-center gap-1 hover:text-slate-800 dark:hover:text-slate-200"
          onClick={resetAnnotFilter}
        >
          <RotateCcw className="w-3 h-3" />
          Filtreyi Sıfırla
        </button>
      </div>

      {roots.length === 0 ? (
        <p className="text-slate-500">{TR.annot.noComments}</p>
      ) : (
        <ul className="space-y-1.5">
          {roots.map((rec) => (
            <CommentItem
              key={`${rec.annot_id[0]}-${rec.annot_id[1]}`}
              rec={rec}
              replies={repliesByParentNm[rec.nm] ?? []}
            />
          ))}
        </ul>
      )}
    </div>
  );
};
