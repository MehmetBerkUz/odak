import React, { useEffect, useMemo, useState } from 'react';
import {
  ArrowDown,
  ArrowUp,
  CheckCircle2,
  Plus,
  Save,
  Tags,
  Trash2,
  Volume2,
} from 'lucide-react';
import { TR } from '../../i18n/tr';
import { ALL_STRUCT_ROLES, structRoleLabelTr } from '../../lib/accessibilityHelpers';
import { useWorkspaceStore } from '../../state/workspaceStore';
import type { StructRole, StructTagNode } from '../../types/pdf';

function flattenTags(
  nodes: StructTagNode[],
  depth = 0,
): { node: StructTagNode; depth: number }[] {
  const out: { node: StructTagNode; depth: number }[] = [];
  for (const n of nodes) {
    out.push({ node: n, depth });
    if (n.children.length > 0) {
      out.push(...flattenTags(n.children, depth + 1));
    }
  }
  return out;
}

export const AccessibilityPanel: React.FC = () => {
  const {
    activeDocId,
    tabs,
    structureTree,
    selectedStructTagId,
    accessibilityBusy,
    setSelectedStructTagId,
    refreshStructureTree,
    autoTagActiveDocument,
    updateStructureTag,
    addStructureTag,
    deleteStructureTag,
    reorderStructureTag,
    setAccessibilityDialogOpen,
    setTtsBarOpen,
    setPrimaryPage,
  } = useWorkspaceStore();

  const activeTab = activeDocId ? tabs[activeDocId] : undefined;
  const primaryPage = activeTab?.primaryPage ?? 1;

  const [editRole, setEditRole] = useState<StructRole>('P');
  const [editAlt, setEditAlt] = useState('');
  const [editActual, setEditActual] = useState('');
  const [editLang, setEditLang] = useState('tr-TR');

  const [newRole, setNewRole] = useState<StructRole>('P');
  const [newText, setNewText] = useState('');

  useEffect(() => {
    if (activeDocId) {
      void refreshStructureTree();
    }
  }, [activeDocId, refreshStructureTree]);

  const flat = useMemo(() => flattenTags(structureTree), [structureTree]);

  const selectedNode = useMemo(
    () =>
      selectedStructTagId
        ? flat.find(
            ({ node }) =>
              node.object_id?.[0] === selectedStructTagId[0] &&
              node.object_id?.[1] === selectedStructTagId[1],
          )?.node ?? null
        : null,
    [flat, selectedStructTagId],
  );

  useEffect(() => {
    if (!selectedNode) return;
    setEditRole(selectedNode.role);
    setEditAlt(selectedNode.alt_text ?? '');
    setEditActual(selectedNode.actual_text ?? '');
    setEditLang(selectedNode.lang ?? '');
  }, [selectedNode]);

  const handleAutoTag = () => {
    void autoTagActiveDocument({
      document_lang: 'tr-TR',
      document_title: activeTab?.summary.metadata.title || activeTab?.summary.display_name || null,
      mark_pdf_ua_xmp: true,
      set_display_doc_title: true,
      overwrite_existing: true,
    });
  };

  const handleSaveSelected = () => {
    if (!selectedNode?.object_id) return;
    void updateStructureTag({
      object_id: selectedNode.object_id,
      role: editRole,
      alt_text: editAlt.trim() || null,
      actual_text: editActual.trim() || null,
      lang: editLang.trim() || null,
    });
  };

  const handleAddTag = () => {
    if (!activeDocId) return;
    const parentId =
      selectedNode && selectedNode.role === 'Document'
        ? selectedNode.object_id
        : structureTree[0]?.object_id ?? null;
    void addStructureTag({
      parent_object_id: parentId,
      role: newRole,
      page_number: primaryPage,
      text_preview: newText.trim() || structRoleLabelTr(newRole),
      alt_text: newRole === 'Figure' ? newText.trim() || null : null,
      lang: 'tr-TR',
      bbox: null,
    });
    setNewText('');
  };

  return (
    <div className="space-y-3 text-xs">
      <div className="grid grid-cols-1 gap-1.5">
        <button
          type="button"
          disabled={!activeDocId || accessibilityBusy}
          onClick={handleAutoTag}
          className="w-full inline-flex items-center justify-center gap-1.5 px-2.5 py-1.5 rounded bg-blue-700 text-white font-semibold hover:bg-blue-800 disabled:opacity-50"
        >
          <Tags className="w-3.5 h-3.5" />
          <span>{TR.accessibilityUi.autoTagBtn}</span>
        </button>

        <div className="grid grid-cols-2 gap-1.5">
          <button
            type="button"
            disabled={!activeDocId}
            onClick={() => setAccessibilityDialogOpen(true)}
            className="inline-flex items-center justify-center gap-1 px-2 py-1.5 rounded border border-slate-300 bg-white text-slate-800 font-medium hover:bg-slate-50 disabled:opacity-50"
          >
            <CheckCircle2 className="w-3.5 h-3.5 text-emerald-700" />
            <span className="truncate">{TR.accessibilityUi.checkBtn}</span>
          </button>
          <button
            type="button"
            disabled={!activeDocId}
            onClick={() => setTtsBarOpen(true)}
            className="inline-flex items-center justify-center gap-1 px-2 py-1.5 rounded border border-slate-300 bg-white text-slate-800 font-medium hover:bg-slate-50 disabled:opacity-50"
          >
            <Volume2 className="w-3.5 h-3.5 text-indigo-700" />
            <span className="truncate">{TR.accessibilityUi.readOutLoudBtn}</span>
          </button>
        </div>
      </div>

      {/* Yapı Etiketi Ağacı */}
      <div className="border border-slate-200 rounded-md bg-slate-50 max-h-60 overflow-y-auto p-1 space-y-0.5">
        {flat.length === 0 ? (
          <p className="p-3 text-center text-slate-500 text-[11px]">
            {TR.accessibilityUi.emptyTree}
          </p>
        ) : (
          flat.map(({ node, depth }) => {
            const isSel =
              selectedStructTagId?.[0] === node.object_id?.[0] &&
              selectedStructTagId?.[1] === node.object_id?.[1];
            const missingAlt =
              node.role === 'Figure' && (!node.alt_text || !node.alt_text.trim());

            return (
              <div
                key={node.id}
                style={{ paddingLeft: `${Math.min(48, depth * 12 + 4)}px` }}
                className={`flex items-center gap-1 py-1 pr-1 rounded cursor-pointer border ${
                  isSel
                    ? 'bg-blue-50 border-blue-500 text-blue-950'
                    : 'bg-white border-transparent hover:bg-slate-100 text-slate-800'
                }`}
                onClick={() => {
                  setSelectedStructTagId(node.object_id);
                  if (node.page_number) {
                    setPrimaryPage(node.page_number);
                  }
                }}
              >
                <span
                  className={`px-1 py-0.5 rounded font-mono text-[9px] font-bold shrink-0 ${
                    missingAlt
                      ? 'bg-rose-100 text-rose-800'
                      : node.role === 'Document'
                        ? 'bg-slate-800 text-white'
                        : 'bg-cyan-100 text-cyan-900'
                  }`}
                >
                  {node.role}
                </span>
                <span className="truncate text-[11px] flex-1">
                  {node.text_preview || node.alt_text || '—'}
                </span>
                {node.object_id && node.role !== 'Document' && (
                  <div className="flex items-center gap-0.5 shrink-0">
                    <button
                      type="button"
                      title={TR.accessibilityUi.moveUpTip}
                      onClick={(e) => {
                        e.stopPropagation();
                        void reorderStructureTag(node.object_id!, -1);
                      }}
                      className="p-0.5 hover:bg-slate-200 rounded"
                    >
                      <ArrowUp className="w-3 h-3" />
                    </button>
                    <button
                      type="button"
                      title={TR.accessibilityUi.moveDownTip}
                      onClick={(e) => {
                        e.stopPropagation();
                        void reorderStructureTag(node.object_id!, 1);
                      }}
                      className="p-0.5 hover:bg-slate-200 rounded"
                    >
                      <ArrowDown className="w-3 h-3" />
                    </button>
                  </div>
                )}
              </div>
            );
          })
        )}
      </div>

      {/* Seçili Etiket Düzenleyicisi */}
      {selectedNode && selectedNode.object_id && (
        <div className="p-2.5 border border-blue-200 rounded-md bg-blue-50/50 space-y-2 text-[11px]">
          <label className="flex flex-col gap-0.5">
            <span className="font-semibold text-slate-700">
              {TR.accessibilityUi.roleLabel}
            </span>
            <select
              value={editRole}
              onChange={(e) => setEditRole(e.target.value as StructRole)}
              className="px-1.5 py-1 border border-slate-300 rounded bg-white"
            >
              {ALL_STRUCT_ROLES.map((r) => (
                <option key={r} value={r}>
                  {structRoleLabelTr(r)}
                </option>
              ))}
            </select>
          </label>

          <label className="flex flex-col gap-0.5">
            <span className="font-semibold text-slate-700">
              {TR.accessibilityUi.altTextLabel}
            </span>
            <textarea
              rows={2}
              value={editAlt}
              onChange={(e) => setEditAlt(e.target.value)}
              className="px-1.5 py-1 border border-slate-300 rounded bg-white"
            />
          </label>

          <label className="flex flex-col gap-0.5">
            <span className="font-semibold text-slate-700">
              {TR.accessibilityUi.actualTextLabel}
            </span>
            <input
              type="text"
              value={editActual}
              onChange={(e) => setEditActual(e.target.value)}
              className="px-1.5 py-1 border border-slate-300 rounded bg-white"
            />
          </label>

          <label className="flex flex-col gap-0.5">
            <span className="font-semibold text-slate-700">
              {TR.accessibilityUi.langLabel}
            </span>
            <input
              type="text"
              value={editLang}
              onChange={(e) => setEditLang(e.target.value)}
              placeholder="tr-TR"
              className="px-1.5 py-1 border border-slate-300 rounded bg-white"
            />
          </label>

          <div className="flex items-center gap-1.5 pt-1">
            <button
              type="button"
              onClick={handleSaveSelected}
              className="flex-1 inline-flex items-center justify-center gap-1 px-2 py-1 rounded bg-blue-700 text-white font-semibold hover:bg-blue-800"
            >
              <Save className="w-3 h-3" />
              {TR.accessibilityUi.saveTagBtn}
            </button>
            {selectedNode.role !== 'Document' && (
              <button
                type="button"
                title={TR.accessibilityUi.deleteTagBtn}
                onClick={() => void deleteStructureTag(selectedNode.object_id!)}
                className="px-2 py-1 rounded bg-rose-600 text-white hover:bg-rose-700"
              >
                <Trash2 className="w-3 h-3" />
              </button>
            )}
          </div>
        </div>
      )}

      {/* Yeni Etiket Ekle */}
      <div className="p-2 border border-slate-200 rounded-md bg-white space-y-1.5 text-[11px]">
        <div className="flex gap-1">
          <select
            value={newRole}
            onChange={(e) => setNewRole(e.target.value as StructRole)}
            className="px-1.5 py-1 border border-slate-300 rounded bg-white w-24"
          >
            {ALL_STRUCT_ROLES.filter((r) => r !== 'Document').map((r) => (
              <option key={r} value={r}>
                {r}
              </option>
            ))}
          </select>
          <input
            type="text"
            value={newText}
            onChange={(e) => setNewText(e.target.value)}
            placeholder={TR.accessibilityUi.newTagPlaceholder}
            className="flex-1 px-1.5 py-1 border border-slate-300 rounded"
          />
        </div>
        <button
          type="button"
          disabled={!activeDocId || accessibilityBusy}
          onClick={handleAddTag}
          className="w-full inline-flex items-center justify-center gap-1 px-2 py-1 rounded border border-slate-300 bg-slate-50 hover:bg-slate-100 font-medium text-slate-800 disabled:opacity-50"
        >
          <Plus className="w-3 h-3" />
          <span>{TR.accessibilityUi.addTagBtn}</span>
        </button>
      </div>
    </div>
  );
};
