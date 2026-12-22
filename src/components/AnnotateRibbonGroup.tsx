import React from 'react';
import {
  Circle,
  Download,
  FileBarChart,
  GitCompare,
  Hexagon,
  Highlighter,
  MessageSquareQuote,
  Minus,
  MousePointer2,
  Paperclip,
  PenLine,
  Replace,
  Ruler,
  Scaling,
  Spline,
  Square,
  SquareDashed,
  Stamp,
  StickyNote,
  Strikethrough,
  TextCursorInput,
  Underline,
  Upload,
  Waypoints,
} from 'lucide-react';
import { TR } from '../i18n/tr';
import { useWorkspaceStore } from '../state/workspaceStore';
import type { AnnotToolMode } from '../types/pdf';

/** `[0..1]` RGB üçlüsünü `#rrggbb` biçimine dönüştürür. */
export function rgbToHex(rgb: [number, number, number]): string {
  return `#${rgb
    .map((c) =>
      Math.round(Math.max(0, Math.min(1, c)) * 255)
        .toString(16)
        .padStart(2, '0'),
    )
    .join('')}`;
}

/** `#rrggbb` dizesini `[0..1]` RGB üçlüsüne dönüştürür; geçersizse `null`. */
export function hexToRgb(hex: string): [number, number, number] | null {
  const m = /^#?([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(hex.trim());
  if (!m) return null;
  return [parseInt(m[1], 16) / 255, parseInt(m[2], 16) / 255, parseInt(m[3], 16) / 255];
}

interface AnnotBtnProps {
  icon: React.ReactNode;
  label: string;
  active?: boolean;
  disabled?: boolean;
  onClick: () => void;
}

const AnnotBtn: React.FC<AnnotBtnProps> = ({ icon, label, active = false, disabled = false, onClick }) => (
  <button
    type="button"
    title={label}
    aria-pressed={active}
    disabled={disabled}
    onClick={onClick}
    className={`inline-flex items-center gap-1.5 px-2 py-1.5 rounded text-xs font-medium transition-colors whitespace-nowrap ${
      disabled
        ? 'text-slate-400 cursor-not-allowed'
        : active
          ? 'bg-blue-50 text-blue-800 border border-blue-300'
          : 'text-slate-700 hover:bg-slate-100 border border-transparent'
    }`}
  >
    {icon}
    <span>{label}</span>
  </button>
);

const Sep: React.FC = () => <span className="mx-1 h-6 w-px bg-slate-200 shrink-0" />;

const ic = 'w-3.5 h-3.5';

export const AnnotateRibbonGroup: React.FC = () => {
  const {
    tabs,
    activeDocId,
    annotTool,
    annotColor,
    annotOpacity,
    annotBorderWidth,
    annotAuthor,
    pageScale,
    setAnnotTool,
    setAnnotColor,
    setAnnotOpacity,
    setAnnotBorderWidth,
    setAnnotAuthor,
    openScaleCalibrationDialog,
    setStampDialogOpen,
    setCompareModalOpen,
    setCommentSummaryDialogOpen,
    importXfdfFromDialog,
    exportXfdfFromDialog,
    setSidebar,
  } = useWorkspaceStore();

  const hasDoc = Boolean(activeDocId && tabs[activeDocId]);

  const tool = (mode: AnnotToolMode, label: string, icon: React.ReactNode) => (
    <AnnotBtn
      key={mode}
      icon={icon}
      label={label}
      active={annotTool === mode}
      disabled={!hasDoc}
      onClick={() => setAnnotTool(mode)}
    />
  );

  return (
    <>
      <AnnotBtn
        icon={<MousePointer2 className={ic} />}
        label={TR.annot.selectTool}
        active={annotTool === 'none'}
        disabled={!hasDoc}
        onClick={() => setAnnotTool('none')}
      />
      <Sep />
      {tool('highlight', TR.ribbon.annotate.highlight, <Highlighter className={ic} />)}
      {tool('underline', TR.ribbon.annotate.underline, <Underline className={ic} />)}
      {tool('strikethrough', TR.ribbon.annotate.strikethrough, <Strikethrough className={ic} />)}
      {tool('insertText', TR.annot.insertText, <TextCursorInput className={ic} />)}
      {tool('replaceText', TR.annot.replaceText, <Replace className={ic} />)}
      <Sep />
      {tool('stickyNote', TR.ribbon.annotate.stickyNote, <StickyNote className={ic} />)}
      {tool('callout', TR.ribbon.annotate.callout, <MessageSquareQuote className={ic} />)}
      {tool('freehand', TR.annot.freehand, <PenLine className={ic} />)}
      {tool('annotLine', TR.annot.line, <Minus className={ic} />)}
      {tool('annotRect', TR.annot.square, <Square className={ic} />)}
      {tool('annotEllipse', TR.annot.circle, <Circle className={ic} />)}
      {tool('annotPolygon', TR.annot.polygon, <Hexagon className={ic} />)}
      {tool('annotPolyline', TR.annot.polyline, <Spline className={ic} />)}
      <Sep />
      {tool('calibrateScale', TR.ribbon.annotate.calibrateScale, <Scaling className={ic} />)}
      <button
        type="button"
        disabled={!hasDoc}
        onClick={() => openScaleCalibrationDialog(null)}
        title={TR.ribbon.annotate.calibrateScale}
        className="px-1.5 py-0.5 rounded border border-emerald-300 bg-emerald-50 text-[11px] font-mono text-emerald-800 whitespace-nowrap disabled:opacity-50"
      >
        {TR.annot.scaleBadge}: {pageScale.scale_label}
      </button>
      {tool('measureDistance', TR.ribbon.annotate.measureDistance, <Ruler className={ic} />)}
      {tool('measurePerimeter', TR.ribbon.annotate.measurePerimeter, <Waypoints className={ic} />)}
      {tool('measureArea', TR.ribbon.annotate.measureArea, <SquareDashed className={ic} />)}
      <Sep />
      <AnnotBtn
        icon={<Stamp className={ic} />}
        label={TR.ribbon.annotate.stamps}
        active={annotTool === 'stamp'}
        disabled={!hasDoc}
        onClick={() => setStampDialogOpen(true)}
      />
      <AnnotBtn
        icon={<Paperclip className={ic} />}
        label={TR.ribbon.annotate.attachment}
        active={annotTool === 'fileAttachment'}
        disabled={!hasDoc}
        onClick={() => {
          setSidebar('attachments');
          setAnnotTool('fileAttachment');
        }}
      />
      <AnnotBtn
        icon={<GitCompare className={ic} />}
        label={TR.ribbon.annotate.compareFiles}
        onClick={() => setCompareModalOpen(true)}
      />
      <Sep />
      <AnnotBtn
        icon={<Upload className={ic} />}
        label={TR.ribbon.annotate.importXfdf}
        disabled={!hasDoc}
        onClick={() => importXfdfFromDialog('Merge')}
      />
      <AnnotBtn
        icon={<Download className={ic} />}
        label={TR.ribbon.annotate.exportXfdf}
        disabled={!hasDoc}
        onClick={() => exportXfdfFromDialog(false)}
      />
      <AnnotBtn
        icon={<FileBarChart className={ic} />}
        label={TR.ribbon.annotate.commentSummary}
        disabled={!hasDoc}
        onClick={() => setCommentSummaryDialogOpen(true)}
      />
      <Sep />
      <label className="flex items-center gap-1 text-[11px] text-slate-600 whitespace-nowrap">
        {TR.annot.colorLabel}
        <input
          type="color"
          className="h-6 w-7 cursor-pointer rounded border border-slate-300 p-0"
          value={rgbToHex(annotColor)}
          onChange={(e) => {
            const rgb = hexToRgb(e.target.value);
            if (rgb) setAnnotColor(rgb);
          }}
        />
      </label>
      <label className="flex items-center gap-1 text-[11px] text-slate-600 whitespace-nowrap">
        {TR.annot.opacityLabel}
        <input
          type="range"
          min={5}
          max={100}
          step={5}
          className="w-20"
          value={Math.round(annotOpacity * 100)}
          onChange={(e) => setAnnotOpacity(Number(e.target.value) / 100)}
        />
        <span className="w-9 text-right font-mono">%{Math.round(annotOpacity * 100)}</span>
      </label>
      <label className="flex items-center gap-1 text-[11px] text-slate-600 whitespace-nowrap">
        {TR.annot.borderWidthLabel}
        <select
          className="rounded border border-slate-300 bg-white px-1 py-0.5 text-[11px]"
          value={String(annotBorderWidth)}
          onChange={(e) => setAnnotBorderWidth(Number(e.target.value))}
        >
          {[0.5, 1, 1.5, 2, 3, 4, 6, 8, 12].map((w) => (
            <option key={w} value={String(w)}>
              {String(w).replace('.', ',')} pt
            </option>
          ))}
        </select>
      </label>
      <label className="flex items-center gap-1 text-[11px] text-slate-600 whitespace-nowrap">
        {TR.annot.authorLabel}
        <input
          type="text"
          lang="tr"
          className="w-28 rounded border border-slate-300 px-1 py-0.5 text-[11px]"
          value={annotAuthor}
          placeholder={TR.annot.defaultAuthor}
          onChange={(e) => setAnnotAuthor(e.target.value)}
        />
      </label>
    </>
  );
};
