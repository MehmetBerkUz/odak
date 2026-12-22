import React, { useEffect, useRef, useState } from 'react';
import {
  Accessibility,
  ArrowDown,
  ArrowUp,
  Bookmark,
  ChevronLeft,
  ChevronRight,
  CornerDownRight,
  Eye,
  EyeOff,
  FolderSearch,
  Layers,
  LayoutGrid,
  Lock,
  MessageSquare,
  Paperclip,
  Plus,
  Search,
  Trash2,
  Unlock,
} from 'lucide-react';
import { TR } from '../i18n/tr';
import {
  addChildBookmark,
  deleteBookmarkNode,
  moveBookmarkSibling,
  updateBookmarkNode,
} from '../lib/bookmarksTree';
import { isTauriRuntime, pdfApi } from '../lib/ipc';
import { useWorkspaceStore } from '../state/workspaceStore';
import type { BookmarkNode, OcgLayer, PageGeometry, SidebarTabId } from '../types/pdf';
import { AttachmentsPanel } from './sidebar/AttachmentsPanel';
import { CommentsPanel } from './sidebar/CommentsPanel';
import { AccessibilityPanel } from './sidebar/AccessibilityPanel';

const SIDEBAR_ITEMS: { id: SidebarTabId; label: string; icon: React.ReactNode }[] = [
  { id: 'thumbnails', label: TR.sidebar.thumbnails, icon: <LayoutGrid className="w-4 h-4" /> },
  { id: 'bookmarks', label: TR.sidebar.bookmarks, icon: <Bookmark className="w-4 h-4" /> },
  { id: 'layers', label: TR.sidebar.layers, icon: <Layers className="w-4 h-4" /> },
  { id: 'search', label: TR.sidebar.search, icon: <Search className="w-4 h-4" /> },
  { id: 'comments', label: TR.sidebar.comments, icon: <MessageSquare className="w-4 h-4" /> },
  { id: 'attachments', label: TR.sidebar.attachments, icon: <Paperclip className="w-4 h-4" /> },
  {
    id: 'accessibility',
    label: TR.sidebar.accessibility,
    icon: <Accessibility className="w-4 h-4" />,
  },
];

interface ThumbnailTileProps {
  docId: string;
  revision: number;
  page: PageGeometry;
  isCurrent: boolean;
  onSelect: () => void;
}

const ThumbnailTile: React.FC<ThumbnailTileProps> = ({
  docId,
  revision,
  page,
  isCurrent,
  onSelect,
}) => {
  const ref = useRef<HTMLButtonElement | null>(null);
  const [visible, setVisible] = useState(false);
  const [src, setSrc] = useState<string | null>(null);

  useEffect(() => {
    const el = ref.current;
    if (!el || typeof IntersectionObserver === 'undefined') {
      setVisible(true);
      return;
    }
    const obs = new IntersectionObserver(
      (entries) => {
        if (entries.some((e) => e.isIntersecting)) {
          setVisible(true);
          obs.disconnect();
        }
      },
      { rootMargin: '120px' },
    );
    obs.observe(el);
    return () => obs.disconnect();
  }, []);

  useEffect(() => {
    if (!visible || !isTauriRuntime()) return;
    let cancelled = false;
    pdfApi
      .renderThumbnailBase64(docId, page.page_number, 130)
      .then((res) => {
        if (!cancelled) setSrc(`data:image/png;base64,${res.png_base64}`);
      })
      .catch(() => {
        if (!cancelled) setSrc(null);
      });
    return () => {
      cancelled = true;
    };
  }, [visible, docId, revision, page.page_number]);

  return (
    <button
      ref={ref}
      type="button"
      onClick={onSelect}
      className={`flex flex-col items-center p-2 rounded border text-xs transition-colors ${
        isCurrent
          ? 'border-blue-600 bg-blue-50 text-blue-900 font-semibold'
          : 'border-slate-200 hover:border-slate-300 bg-white text-slate-700'
      }`}
    >
      <div className="w-24 h-32 bg-slate-50 border border-slate-200 rounded-xs flex items-center justify-center text-[10px] text-slate-400 mb-1 overflow-hidden">
        {src ? (
          <img
            src={src}
            alt={`${TR.viewport.pageLabel} ${page.page_number}`}
            className="w-full h-full object-contain"
          />
        ) : (
          <span>
            {Math.round(page.width_pt)}×{Math.round(page.height_pt)}
          </span>
        )}
      </div>
      <span>
        {TR.viewport.pageLabel} {page.page_number}
      </span>
    </button>
  );
};

export const Sidebar: React.FC = () => {
  const {
    tabs,
    activeDocId,
    activeSidebar,
    setSidebar,
    setPrimaryPage,
    saveActiveBookmarks,
    createLayer,
    toggleLayerVisibility,
    toggleLayerLocked,
    mergeLayers,
    searchQuery,
    searchOptions,
    docSearchHits,
    activeHitIndex,
    indexedFolder,
    indexStats,
    indexing,
    searchHits,
    setSearchQuery,
    setSearchOptions,
    runDocSearch,
    selectSearchHit,
    nextSearchHit,
    prevSearchHit,
    pickAndIndexFolder,
    runFolderSearch,
    openDocumentAtPage,
  } = useWorkspaceStore();

  const activeTab = activeDocId ? tabs[activeDocId] : undefined;

  const [newBmTitle, setNewBmTitle] = useState('');
  const [newBmPage, setNewBmPage] = useState(1);
  const [editingBmId, setEditingBmId] = useState<string | null>(null);
  const [editingBmTitle, setEditingBmTitle] = useState('');
  const [newLayerName, setNewLayerName] = useState('');
  const [selectedMergeIds, setSelectedMergeIds] = useState<[number, number][]>([]);
  const [searchScopeTab, setSearchScopeTab] = useState<'doc' | 'folder'>('doc');

  const handleAddRootBookmark = async () => {
    if (!activeTab || !newBmTitle.trim()) return;
    const clampedPage = Math.max(1, Math.min(activeTab.summary.page_count, newBmPage));
    const node: BookmarkNode = {
      id: `bm-${Date.now()}`,
      title: newBmTitle.trim(),
      target_page: clampedPage,
      dest_type: 'Fit',
      dest_top: null,
      dest_zoom: null,
      color_rgb: null,
      bold: false,
      italic: false,
      expanded: true,
      children: [],
    };
    setNewBmTitle('');
    await saveActiveBookmarks([...activeTab.bookmarks, node]);
  };

  const handleAddChildBookmark = async (parentId: string) => {
    if (!activeTab) return;
    const child: BookmarkNode = {
      id: `bm-${Date.now()}`,
      title: 'Yeni Alt Başlık',
      target_page: activeTab.primaryPage,
      dest_type: 'Fit',
      dest_top: null,
      dest_zoom: null,
      color_rgb: null,
      bold: false,
      italic: false,
      expanded: true,
      children: [],
    };
    await saveActiveBookmarks(addChildBookmark(activeTab.bookmarks, parentId, child));
  };

  const handleCommitBookmarkTitle = async (id: string) => {
    if (!activeTab || !editingBmTitle.trim()) {
      setEditingBmId(null);
      return;
    }
    const updated = updateBookmarkNode(activeTab.bookmarks, id, {
      title: editingBmTitle.trim(),
    });
    setEditingBmId(null);
    await saveActiveBookmarks(updated);
  };

  const handleDeleteBookmark = async (targetId: string) => {
    if (!activeTab) return;
    await saveActiveBookmarks(deleteBookmarkNode(activeTab.bookmarks, targetId));
  };

  const handleMoveBookmark = async (targetId: string, dir: 'up' | 'down') => {
    if (!activeTab) return;
    await saveActiveBookmarks(moveBookmarkSibling(activeTab.bookmarks, targetId, dir));
  };

  const toggleMergeSelect = (oid: [number, number]) => {
    setSelectedMergeIds((prev) => {
      const exists = prev.some(([a, b]) => a === oid[0] && b === oid[1]);
      if (exists) return prev.filter(([a, b]) => !(a === oid[0] && b === oid[1]));
      return [...prev, oid];
    });
  };

  const handleMergeSelected = async () => {
    if (selectedMergeIds.length < 2) return;
    const [target, ...sources] = selectedMergeIds;
    await mergeLayers(sources, target);
    setSelectedMergeIds([]);
  };

  const renderBookmarkTree = (nodes: BookmarkNode[], depth = 0) =>
    nodes.map((node) => (
      <div key={node.id} style={{ paddingLeft: `${depth * 12}px` }} className="space-y-1">
        <div className="group flex items-center gap-1 px-1.5 py-1 rounded hover:bg-slate-100 text-xs">
          {editingBmId === node.id ? (
            <input
              type="text"
              autoFocus
              value={editingBmTitle}
              onChange={(e) => setEditingBmTitle(e.target.value)}
              onBlur={() => void handleCommitBookmarkTitle(node.id)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') void handleCommitBookmarkTitle(node.id);
                if (e.key === 'Escape') setEditingBmId(null);
              }}
              className="flex-1 px-1.5 py-0.5 text-xs border border-blue-500 rounded"
            />
          ) : (
            <button
              type="button"
              onDoubleClick={() => {
                setEditingBmId(node.id);
                setEditingBmTitle(node.title);
              }}
              onClick={() => {
                if (node.target_page) setPrimaryPage(node.target_page);
              }}
              title={TR.bookmarks.editTitleTip}
              className={`text-left truncate flex-1 ${node.bold ? 'font-bold' : ''} ${
                node.italic ? 'italic' : ''
              }`}
            >
              {node.title}
            </button>
          )}
          {node.target_page && (
            <span className="text-[10px] text-slate-400 shrink-0">s.{node.target_page}</span>
          )}
          <div className="hidden group-hover:flex items-center gap-0.5 shrink-0">
            <button
              type="button"
              title={TR.bookmarks.boldLabel}
              onClick={() =>
                void saveActiveBookmarks(
                  updateBookmarkNode(activeTab!.bookmarks, node.id, { bold: !node.bold }),
                )
              }
              className={`px-1 text-[10px] font-bold rounded ${
                node.bold ? 'bg-blue-100 text-blue-800' : 'text-slate-400 hover:text-slate-700'
              }`}
            >
              K
            </button>
            <button
              type="button"
              title={TR.bookmarks.italicLabel}
              onClick={() =>
                void saveActiveBookmarks(
                  updateBookmarkNode(activeTab!.bookmarks, node.id, { italic: !node.italic }),
                )
              }
              className={`px-1 text-[10px] italic rounded ${
                node.italic ? 'bg-blue-100 text-blue-800' : 'text-slate-400 hover:text-slate-700'
              }`}
            >
              İ
            </button>
            <button
              type="button"
              title={TR.bookmarks.addChildBtn}
              onClick={() => void handleAddChildBookmark(node.id)}
              className="p-0.5 text-slate-400 hover:text-blue-700"
            >
              <CornerDownRight className="w-3 h-3" />
            </button>
            <button
              type="button"
              title={TR.bookmarks.moveUpBtn}
              onClick={() => void handleMoveBookmark(node.id, 'up')}
              className="p-0.5 text-slate-400 hover:text-slate-700"
            >
              <ArrowUp className="w-3 h-3" />
            </button>
            <button
              type="button"
              title={TR.bookmarks.moveDownBtn}
              onClick={() => void handleMoveBookmark(node.id, 'down')}
              className="p-0.5 text-slate-400 hover:text-slate-700"
            >
              <ArrowDown className="w-3 h-3" />
            </button>
            <button
              type="button"
              title={TR.bookmarks.deleteBtn}
              onClick={() => void handleDeleteBookmark(node.id)}
              className="p-0.5 text-slate-400 hover:text-rose-600"
            >
              <Trash2 className="w-3 h-3" />
            </button>
          </div>
        </div>
        {node.children.length > 0 && renderBookmarkTree(node.children, depth + 1)}
      </div>
    ));

  const renderLayerTree = (layers: OcgLayer[], depth = 0) =>
    layers.map((layer) => {
      const key = `${layer.object_id[0]}-${layer.object_id[1]}`;
      const isSelected = selectedMergeIds.some(
        ([a, b]) => a === layer.object_id[0] && b === layer.object_id[1],
      );
      return (
        <div key={key} style={{ paddingLeft: `${depth * 12}px` }} className="space-y-1">
          <div className="flex items-center gap-1.5 px-2 py-1 rounded hover:bg-slate-100 text-xs">
            <input
              type="checkbox"
              title={TR.layers.selectForMerge}
              checked={isSelected}
              onChange={() => toggleMergeSelect(layer.object_id)}
              className="rounded border-slate-300"
            />
            <button
              type="button"
              title={layer.visible ? TR.layers.visible : TR.layers.hidden}
              onClick={() => void toggleLayerVisibility(layer.object_id, !layer.visible)}
              className="p-0.5 text-slate-600 hover:text-blue-700"
            >
              {layer.visible ? (
                <Eye className="w-3.5 h-3.5 text-blue-700" />
              ) : (
                <EyeOff className="w-3.5 h-3.5 text-slate-400" />
              )}
            </button>
            <span className="truncate flex-1 text-slate-800">{layer.name}</span>
            <button
              type="button"
              title={layer.locked ? TR.layers.locked : TR.layers.unlocked}
              onClick={() => void toggleLayerLocked(layer.object_id, !layer.locked)}
              className="p-0.5 text-slate-500 hover:text-amber-700"
            >
              {layer.locked ? (
                <Lock className="w-3.5 h-3.5 text-amber-600" />
              ) : (
                <Unlock className="w-3.5 h-3.5 text-slate-400" />
              )}
            </button>
          </div>
          {layer.children.length > 0 && renderLayerTree(layer.children, depth + 1)}
        </div>
      );
    });

  return (
    <div className="flex h-full bg-white border-r border-slate-300">
      {/* Dikey Simge Rayı */}
      <div className="flex flex-col items-center py-2 px-1 gap-1 bg-slate-100 border-r border-slate-200 w-10 shrink-0">
        {SIDEBAR_ITEMS.map((item) => {
          const isOpen = activeSidebar === item.id;
          return (
            <button
              key={item.id}
              type="button"
              title={item.label}
              onClick={() => setSidebar(item.id)}
              className={`p-2 rounded transition-colors ${
                isOpen
                  ? 'bg-blue-700 text-white'
                  : 'text-slate-600 hover:bg-slate-200 hover:text-slate-900'
              }`}
            >
              {item.icon}
            </button>
          );
        })}
      </div>

      {/* Açılır Kenar Paneli İçeriği */}
      {activeSidebar !== 'none' && (
        <div className="w-[290px] flex flex-col h-full overflow-hidden">
          <div className="px-3 py-2 border-b border-slate-200 text-xs font-semibold text-slate-800 bg-slate-50">
            {SIDEBAR_ITEMS.find((i) => i.id === activeSidebar)?.label}
          </div>

          <div className="flex-1 overflow-y-auto p-3 space-y-3">
            {activeSidebar === 'thumbnails' && activeTab && (
              <div className="grid grid-cols-2 gap-2">
                {activeTab.summary.pages.map((p) => (
                  <ThumbnailTile
                    key={`${activeTab.summary.id}-${p.page_number}`}
                    docId={activeTab.summary.id}
                    revision={activeTab.summary.revision}
                    page={p}
                    isCurrent={p.page_number === activeTab.primaryPage}
                    onSelect={() => setPrimaryPage(p.page_number)}
                  />
                ))}
              </div>
            )}

            {activeSidebar === 'bookmarks' && activeTab && (
              <>
                <div className="space-y-1.5 border-b border-slate-200 pb-3">
                  <input
                    type="text"
                    value={newBmTitle}
                    onChange={(e) => setNewBmTitle(e.target.value)}
                    placeholder={TR.bookmarks.addTitlePlaceholder}
                    className="w-full px-2 py-1 text-xs border border-slate-300 rounded focus:outline-none focus:border-blue-600"
                  />
                  <div className="flex items-center gap-2">
                    <label className="text-[11px] text-slate-600">
                      {TR.bookmarks.targetPageLabel}:
                    </label>
                    <input
                      type="number"
                      min={1}
                      max={activeTab.summary.page_count}
                      value={newBmPage}
                      onChange={(e) => setNewBmPage(Number(e.target.value) || 1)}
                      className="w-16 px-2 py-1 text-xs border border-slate-300 rounded"
                    />
                    <button
                      type="button"
                      onClick={() => void handleAddRootBookmark()}
                      className="ml-auto inline-flex items-center gap-1 px-2 py-1 rounded bg-blue-700 text-white text-xs hover:bg-blue-800"
                    >
                      <Plus className="w-3 h-3" />
                      {TR.bookmarks.addRootBtn}
                    </button>
                  </div>
                </div>
                {activeTab.bookmarks.length === 0 ? (
                  <p className="text-xs text-slate-500">{TR.bookmarks.empty}</p>
                ) : (
                  <div className="space-y-1">{renderBookmarkTree(activeTab.bookmarks)}</div>
                )}
              </>
            )}

            {activeSidebar === 'layers' && activeTab && (
              <>
                <div className="flex gap-1.5 border-b border-slate-200 pb-3">
                  <input
                    type="text"
                    value={newLayerName}
                    onChange={(e) => setNewLayerName(e.target.value)}
                    placeholder={TR.layers.newLayerPlaceholder}
                    className="flex-1 px-2 py-1 text-xs border border-slate-300 rounded focus:outline-none focus:border-blue-600"
                  />
                  <button
                    type="button"
                    onClick={() => {
                      if (!newLayerName.trim()) return;
                      void createLayer(newLayerName.trim(), true);
                      setNewLayerName('');
                    }}
                    className="px-2 py-1 rounded bg-blue-700 text-white text-xs hover:bg-blue-800"
                  >
                    <Plus className="w-3.5 h-3.5" />
                  </button>
                </div>

                {activeTab.layers.length === 0 ? (
                  <p className="text-xs text-slate-500">{TR.layers.empty}</p>
                ) : (
                  <div className="space-y-1">{renderLayerTree(activeTab.layers)}</div>
                )}

                {selectedMergeIds.length >= 2 && (
                  <button
                    type="button"
                    onClick={() => void handleMergeSelected()}
                    className="w-full py-1.5 px-2 rounded bg-amber-600 text-white text-xs font-medium hover:bg-amber-700"
                  >
                    {TR.layers.mergeSelected} ({selectedMergeIds.length})
                  </button>
                )}
              </>
            )}

            {activeSidebar === 'search' && (
              <div className="space-y-2.5">
                <div className="grid grid-cols-2 gap-1 p-0.5 rounded bg-slate-100 border border-slate-200 text-xs">
                  <button
                    type="button"
                    onClick={() => setSearchScopeTab('doc')}
                    className={`py-1 rounded font-medium ${
                      searchScopeTab === 'doc'
                        ? 'bg-white text-blue-800 shadow-xs'
                        : 'text-slate-600'
                    }`}
                  >
                    {TR.search.tabThisDoc}
                  </button>
                  <button
                    type="button"
                    onClick={() => setSearchScopeTab('folder')}
                    className={`py-1 rounded font-medium ${
                      searchScopeTab === 'folder'
                        ? 'bg-white text-blue-800 shadow-xs'
                        : 'text-slate-600'
                    }`}
                  >
                    {TR.search.tabFolder}
                  </button>
                </div>

                <input
                  type="text"
                  value={searchQuery}
                  onChange={(e) => setSearchQuery(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                      if (searchScopeTab === 'doc') void runDocSearch();
                      else void runFolderSearch();
                    }
                  }}
                  placeholder={TR.search.placeholder}
                  className="w-full px-2.5 py-1.5 text-xs border border-slate-300 rounded focus:outline-none focus:border-blue-600"
                />

                <div className="space-y-1.5">
                  <label className="flex items-center gap-2 text-xs text-slate-700">
                    <input
                      type="checkbox"
                      checked={searchOptions.case_sensitive}
                      onChange={(e) => setSearchOptions({ case_sensitive: e.target.checked })}
                    />
                    <span>{TR.search.caseSensitive}</span>
                  </label>
                  <label className="flex items-center gap-2 text-xs text-slate-700">
                    <input
                      type="checkbox"
                      checked={searchOptions.whole_word}
                      onChange={(e) => setSearchOptions({ whole_word: e.target.checked })}
                    />
                    <span>{TR.search.wholeWord}</span>
                  </label>
                  <label className="flex items-center gap-2 text-xs text-slate-700">
                    <input
                      type="checkbox"
                      checked={searchOptions.use_regex}
                      onChange={(e) => setSearchOptions({ use_regex: e.target.checked })}
                    />
                    <span>{TR.search.useRegex}</span>
                  </label>
                  <label className="flex items-center gap-2 text-xs text-slate-700">
                    <input
                      type="checkbox"
                      checked={searchOptions.turkish_locale}
                      onChange={(e) => setSearchOptions({ turkish_locale: e.target.checked })}
                    />
                    <span>{TR.search.turkishRules}</span>
                  </label>
                </div>

                {searchScopeTab === 'doc' ? (
                  <>
                    <div className="flex items-center gap-1.5">
                      <button
                        type="button"
                        disabled={!activeTab}
                        onClick={() => void runDocSearch()}
                        className="flex-1 py-1.5 px-3 rounded bg-blue-700 text-white text-xs font-medium hover:bg-blue-800 disabled:opacity-50"
                      >
                        {TR.search.searchDocBtn}
                      </button>
                      <button
                        type="button"
                        title={TR.search.prevHit}
                        disabled={docSearchHits.length === 0}
                        onClick={prevSearchHit}
                        className="p-1.5 rounded border border-slate-300 hover:bg-slate-100 disabled:opacity-40"
                      >
                        <ChevronLeft className="w-3.5 h-3.5" />
                      </button>
                      <button
                        type="button"
                        title={TR.search.nextHit}
                        disabled={docSearchHits.length === 0}
                        onClick={nextSearchHit}
                        className="p-1.5 rounded border border-slate-300 hover:bg-slate-100 disabled:opacity-40"
                      >
                        <ChevronRight className="w-3.5 h-3.5" />
                      </button>
                    </div>

                    {docSearchHits.length > 0 && (
                      <div className="text-[11px] font-medium text-blue-800">
                        {activeHitIndex + 1} / {docSearchHits.length} {TR.search.hitsCount}
                      </div>
                    )}

                    <div className="space-y-1.5 pt-2 border-t border-slate-200">
                      {docSearchHits.length === 0 ? (
                        <p className="text-xs text-slate-500">{TR.search.noResults}</p>
                      ) : (
                        docSearchHits.map((hit, idx) => (
                          <button
                            key={`${hit.page_number}-${hit.match_index}-${idx}`}
                            type="button"
                            onClick={() => selectSearchHit(idx)}
                            className={`w-full text-left p-2 rounded border text-xs space-y-0.5 ${
                              idx === activeHitIndex
                                ? 'border-blue-600 bg-blue-50'
                                : 'border-slate-200 bg-slate-50 hover:bg-slate-100'
                            }`}
                          >
                            <div className="text-[11px] font-semibold text-blue-700">
                              {TR.search.pagePrefix} {hit.page_number} · &ldquo;{hit.matched_text}&rdquo;
                            </div>
                            <div className="text-[11px] text-slate-600 line-clamp-2">
                              {hit.snippet}
                            </div>
                          </button>
                        ))
                      )}
                    </div>
                  </>
                ) : (
                  <>
                    <button
                      type="button"
                      disabled={indexing}
                      onClick={() => void pickAndIndexFolder()}
                      className="w-full inline-flex items-center justify-center gap-1.5 py-1.5 px-3 rounded border border-slate-300 bg-slate-50 text-slate-800 text-xs font-medium hover:bg-slate-100 disabled:opacity-50"
                    >
                      <FolderSearch className="w-3.5 h-3.5 text-amber-700" />
                      <span>
                        {indexing ? TR.search.indexingNow : TR.search.pickFolderBtn}
                      </span>
                    </button>

                    <div className="text-[11px] text-slate-500">
                      {TR.search.indexedStatsLabel} {indexStats.file_count} {TR.search.filesUnit},{' '}
                      {indexStats.page_count} {TR.search.pagesUnit}
                      {indexedFolder && (
                        <div className="truncate text-[10px] text-slate-400">{indexedFolder}</div>
                      )}
                    </div>

                    <button
                      type="button"
                      onClick={() => void runFolderSearch()}
                      className="w-full py-1.5 px-3 rounded bg-blue-700 text-white text-xs font-medium hover:bg-blue-800"
                    >
                      {TR.search.searchFolderBtn}
                    </button>

                    <div className="space-y-1.5 pt-2 border-t border-slate-200">
                      {searchHits.length === 0 ? (
                        <p className="text-xs text-slate-500">{TR.search.noResults}</p>
                      ) : (
                        searchHits.map((hit, idx) => (
                          <button
                            key={`${hit.path}-${hit.page_number}-${idx}`}
                            type="button"
                            onClick={() => void openDocumentAtPage(hit.path, hit.page_number)}
                            className="w-full text-left p-2 rounded border border-slate-200 bg-slate-50 hover:bg-blue-50 text-xs space-y-0.5"
                          >
                            <div className="font-semibold text-slate-800 truncate">{hit.title}</div>
                            <div className="text-[11px] text-blue-700">
                              {TR.search.pagePrefix} {hit.page_number} · {hit.match_count}{' '}
                              {TR.search.hitsCount}
                            </div>
                            <div className="text-[11px] text-slate-600 line-clamp-2">
                              {hit.snippet}
                            </div>
                          </button>
                        ))
                      )}
                    </div>
                  </>
                )}
              </div>
            )}

            {activeSidebar === 'comments' &&
              (activeTab ? (
                <CommentsPanel />
              ) : (
                <p className="text-xs text-slate-500">{TR.app.emptyTitle}</p>
              ))}

            {activeSidebar === 'attachments' &&
              (activeTab ? (
                <AttachmentsPanel />
              ) : (
                <p className="text-xs text-slate-500">{TR.app.emptyTitle}</p>
              ))}

            {activeSidebar === 'accessibility' &&
              (activeTab ? (
                <AccessibilityPanel />
              ) : (
                <p className="text-xs text-slate-500">{TR.app.emptyTitle}</p>
              ))}

            {!activeTab && activeSidebar !== 'search' && (
              <p className="text-xs text-slate-500">{TR.app.emptyTitle}</p>
            )}
          </div>
        </div>
      )}
    </div>
  );
};
