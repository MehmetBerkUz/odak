import React, { useEffect, useState } from 'react';
import {
  CheckCircle2,
  FileCode2,
  FileSpreadsheet,
  FileText,
  Image as ImageIcon,
  Loader2,
  Presentation,
  X,
} from 'lucide-react';
import { TR } from '../../i18n/tr';
import {
  defaultExportFilename,
  parseConvertPageRangePreview,
} from '../../lib/convertHelpers';
import { pickOutputFolder, pickSaveFilePath } from '../../lib/ipc';
import { useWorkspaceStore } from '../../state/workspaceStore';
import type {
  ConversionReport,
  ConvertExportTarget,
  HtmlExportMode,
  ImageExportFormat,
  ImageExportReport,
  PptxExportMode,
  XlsxSheetMode,
} from '../../types/pdf';

const TARGETS: { id: ConvertExportTarget; label: string; icon: React.ReactNode }[] = [
  { id: 'docx', label: TR.convertDialogs.targetWord, icon: <FileText className="w-3.5 h-3.5" /> },
  {
    id: 'xlsx',
    label: TR.convertDialogs.targetExcel,
    icon: <FileSpreadsheet className="w-3.5 h-3.5" />,
  },
  {
    id: 'pptx',
    label: TR.convertDialogs.targetPowerPoint,
    icon: <Presentation className="w-3.5 h-3.5" />,
  },
  { id: 'html', label: TR.convertDialogs.targetHtml, icon: <FileCode2 className="w-3.5 h-3.5" /> },
  { id: 'images', label: TR.convertDialogs.targetImages, icon: <ImageIcon className="w-3.5 h-3.5" /> },
];

export const ExportConvertDialog: React.FC = () => {
  const {
    exportConvertDialogOpen,
    exportConvertTarget,
    closeExportConvertDialog,
    openExportConvertDialog,
    activeDocId,
    tabs,
    convertBusy,
    exportActiveToDocx,
    exportActiveToXlsx,
    exportActiveToPptx,
    exportActiveToHtml,
    exportActiveToImages,
  } = useWorkspaceStore();

  const tab = activeDocId ? tabs[activeDocId] : undefined;
  const totalPages = tab?.summary.page_count ?? 1;
  const currentPage = tab?.primaryPage ?? 1;
  const displayName = tab?.summary.display_name ?? 'belge.pdf';

  const [scope, setScope] = useState<'all' | 'current' | 'custom'>('all');
  const [rangeText, setRangeText] = useState('');

  // Word
  const [detectTables, setDetectTables] = useState(true);
  const [includeImages, setIncludeImages] = useState(true);
  const [preservePageBreaks, setPreservePageBreaks] = useState(true);

  // Excel
  const [sheetMode, setSheetMode] = useState<XlsxSheetMode>('OneSheetPerPage');
  const [parseTrNumbers, setParseTrNumbers] = useState(true);

  // PowerPoint
  const [pptxMode, setPptxMode] = useState<PptxExportMode>('EditableSlides');
  const [pptxDpi, setPptxDpi] = useState(150);

  // HTML
  const [htmlMode, setHtmlMode] = useState<HtmlExportMode>('SemanticFlow');
  const [embedBase64, setEmbedBase64] = useState(true);
  const [htmlDpi, setHtmlDpi] = useState(144);

  // Görsel
  const [imgFormat, setImgFormat] = useState<ImageExportFormat>('Png');
  const [imgDpi, setImgDpi] = useState(150);
  const [jpegQuality, setJpegQuality] = useState(90);
  const [imgPrefix, setImgPrefix] = useState('sayfa');

  const [lastReport, setLastReport] = useState<ConversionReport | null>(null);
  const [lastImgReport, setLastImgReport] = useState<ImageExportReport | null>(null);

  useEffect(() => {
    if (exportConvertDialogOpen) {
      setLastReport(null);
      setLastImgReport(null);
      const stem = displayName.replace(/\.pdf$/i, '') || 'sayfa';
      setImgPrefix(stem);
    }
  }, [exportConvertDialogOpen, displayName]);

  if (!exportConvertDialogOpen || !tab) return null;

  const effectiveRange: string | null =
    scope === 'all'
      ? null
      : scope === 'current'
        ? String(currentPage)
        : rangeText.trim() || null;

  const rangePreview =
    scope === 'custom'
      ? parseConvertPageRangePreview(rangeText, totalPages)
      : { valid: true, pages: [] };

  const handleRun = async () => {
    if (!rangePreview.valid) return;
    setLastReport(null);
    setLastImgReport(null);

    if (exportConvertTarget === 'images') {
      if (imgFormat === 'TiffMultiPage') {
        const filePath = await pickSaveFilePath(
          defaultExportFilename(displayName, 'images', imgFormat),
          'Çok Sayfalı TIFF',
          ['tif', 'tiff'],
        );
        if (!filePath) return;
        const idx = Math.max(filePath.lastIndexOf('/'), filePath.lastIndexOf('\\'));
        const dir = idx >= 0 ? filePath.slice(0, idx) : '.';
        const base = (idx >= 0 ? filePath.slice(idx + 1) : filePath).replace(/\.(tif|tiff)$/i, '');
        const rep = await exportActiveToImages(dir, base || imgPrefix, {
          format: imgFormat,
          dpi: imgDpi,
          jpeg_quality: jpegQuality,
          page_range: effectiveRange,
        });
        if (rep) setLastImgReport(rep);
        return;
      }

      const dir = await pickOutputFolder();
      if (!dir) return;
      const rep = await exportActiveToImages(dir, imgPrefix.trim() || 'sayfa', {
        format: imgFormat,
        dpi: imgDpi,
        jpeg_quality: jpegQuality,
        page_range: effectiveRange,
      });
      if (rep) setLastImgReport(rep);
      return;
    }

    const filterDef: Record<Exclude<ConvertExportTarget, 'images'>, { name: string; exts: string[] }> = {
      docx: { name: 'Word Belgesi', exts: ['docx'] },
      xlsx: { name: 'Excel Çalışma Kitabı', exts: ['xlsx'] },
      pptx: { name: 'PowerPoint Sunumu', exts: ['pptx'] },
      html: { name: 'HTML5 Belgesi', exts: ['html', 'htm'] },
    };
    const meta = filterDef[exportConvertTarget];
    const outPath = await pickSaveFilePath(
      defaultExportFilename(displayName, exportConvertTarget),
      meta.name,
      meta.exts,
    );
    if (!outPath) return;

    let rep: ConversionReport | null = null;
    if (exportConvertTarget === 'docx') {
      rep = await exportActiveToDocx(outPath, {
        page_range: effectiveRange,
        detect_tables: detectTables,
        include_images: includeImages,
        preserve_page_breaks: preservePageBreaks,
      });
    } else if (exportConvertTarget === 'xlsx') {
      rep = await exportActiveToXlsx(outPath, {
        page_range: effectiveRange,
        sheet_mode: sheetMode,
        parse_turkish_numbers: parseTrNumbers,
      });
    } else if (exportConvertTarget === 'pptx') {
      rep = await exportActiveToPptx(outPath, {
        page_range: effectiveRange,
        mode: pptxMode,
        dpi: pptxDpi,
      });
    } else if (exportConvertTarget === 'html') {
      rep = await exportActiveToHtml(outPath, {
        page_range: effectiveRange,
        mode: htmlMode,
        embed_images_base64: embedBase64,
        dpi: htmlDpi,
      });
    }
    if (rep) setLastReport(rep);
  };

  return (
    <div className="fixed inset-0 z-50 bg-slate-900/45 flex items-center justify-center p-4">
      <div className="w-full max-w-2xl bg-white rounded-lg border border-slate-300 shadow-xl overflow-hidden text-xs">
        <div className="flex items-center justify-between px-4 py-3 bg-slate-50 border-b border-slate-200">
          <div className="flex items-center gap-2 font-bold text-slate-900 text-sm">
            <FileText className="w-4 h-4 text-purple-700" />
            <span>{TR.convertDialogs.exportTitle}</span>
          </div>
          <button
            type="button"
            onClick={closeExportConvertDialog}
            className="p-1 rounded hover:bg-slate-200 text-slate-600"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 space-y-4 max-h-[75vh] overflow-y-auto">
          <div className="flex flex-wrap gap-1.5 border-b border-slate-200 pb-3">
            {TARGETS.map((t) => {
              const active = exportConvertTarget === t.id;
              return (
                <button
                  key={t.id}
                  type="button"
                  onClick={() => openExportConvertDialog(t.id)}
                  className={`inline-flex items-center gap-1.5 px-3 py-1.5 rounded font-medium transition-colors ${
                    active
                      ? 'bg-purple-700 text-white'
                      : 'bg-slate-100 text-slate-700 hover:bg-slate-200'
                  }`}
                >
                  {t.icon}
                  <span>{t.label}</span>
                </button>
              );
            })}
          </div>

          <div className="space-y-1.5">
            <div className="font-semibold text-slate-800">{TR.convertDialogs.pageScopeLabel}</div>
            <div className="flex flex-wrap items-center gap-4">
              <label className="inline-flex items-center gap-1.5 cursor-pointer">
                <input
                  type="radio"
                  checked={scope === 'all'}
                  onChange={() => setScope('all')}
                />
                <span>
                  {TR.convertDialogs.scopeAll} ({totalPages})
                </span>
              </label>
              <label className="inline-flex items-center gap-1.5 cursor-pointer">
                <input
                  type="radio"
                  checked={scope === 'current'}
                  onChange={() => setScope('current')}
                />
                <span>
                  {TR.convertDialogs.scopeCurrent} ({currentPage})
                </span>
              </label>
              <label className="inline-flex items-center gap-1.5 cursor-pointer">
                <input
                  type="radio"
                  checked={scope === 'custom'}
                  onChange={() => setScope('custom')}
                />
                <span>{TR.convertDialogs.scopeRange}</span>
              </label>
            </div>
            {scope === 'custom' && (
              <div className="space-y-1 pt-1">
                <input
                  type="text"
                  value={rangeText}
                  onChange={(e) => setRangeText(e.target.value)}
                  placeholder="1-3, 5"
                  className="w-56 px-2.5 py-1 border border-slate-300 rounded text-xs"
                />
                {!rangePreview.valid && (
                  <p className="text-rose-700 font-medium">{rangePreview.error}</p>
                )}
              </div>
            )}
          </div>

          {exportConvertTarget === 'docx' && (
            <div className="space-y-2 p-3 rounded border border-slate-200 bg-slate-50">
              <label className="flex items-center gap-2 cursor-pointer">
                <input
                  type="checkbox"
                  checked={detectTables}
                  onChange={(e) => setDetectTables(e.target.checked)}
                />
                <span>{TR.convertDialogs.wordDetectTables}</span>
              </label>
              <label className="flex items-center gap-2 cursor-pointer">
                <input
                  type="checkbox"
                  checked={includeImages}
                  onChange={(e) => setIncludeImages(e.target.checked)}
                />
                <span>{TR.convertDialogs.wordIncludeImages}</span>
              </label>
              <label className="flex items-center gap-2 cursor-pointer">
                <input
                  type="checkbox"
                  checked={preservePageBreaks}
                  onChange={(e) => setPreservePageBreaks(e.target.checked)}
                />
                <span>{TR.convertDialogs.wordPageBreaks}</span>
              </label>
            </div>
          )}

          {exportConvertTarget === 'xlsx' && (
            <div className="space-y-2 p-3 rounded border border-slate-200 bg-slate-50">
              <div className="font-semibold text-slate-800">{TR.convertDialogs.excelSheetMode}</div>
              <div className="space-y-1">
                <label className="flex items-center gap-2 cursor-pointer">
                  <input
                    type="radio"
                    checked={sheetMode === 'OneSheetPerPage'}
                    onChange={() => setSheetMode('OneSheetPerPage')}
                  />
                  <span>{TR.convertDialogs.excelPerPage}</span>
                </label>
                <label className="flex items-center gap-2 cursor-pointer">
                  <input
                    type="radio"
                    checked={sheetMode === 'SingleCombinedSheet'}
                    onChange={() => setSheetMode('SingleCombinedSheet')}
                  />
                  <span>{TR.convertDialogs.excelCombined}</span>
                </label>
              </div>
              <label className="flex items-center gap-2 pt-1 cursor-pointer">
                <input
                  type="checkbox"
                  checked={parseTrNumbers}
                  onChange={(e) => setParseTrNumbers(e.target.checked)}
                />
                <span>{TR.convertDialogs.excelParseTrNumbers}</span>
              </label>
            </div>
          )}

          {exportConvertTarget === 'pptx' && (
            <div className="space-y-2 p-3 rounded border border-slate-200 bg-slate-50">
              <div className="font-semibold text-slate-800">{TR.convertDialogs.pptModeLabel}</div>
              <label className="flex items-center gap-2 cursor-pointer">
                <input
                  type="radio"
                  checked={pptxMode === 'EditableSlides'}
                  onChange={() => setPptxMode('EditableSlides')}
                />
                <span>{TR.convertDialogs.pptEditable}</span>
              </label>
              <label className="flex items-center gap-2 cursor-pointer">
                <input
                  type="radio"
                  checked={pptxMode === 'VisualSlideImages'}
                  onChange={() => setPptxMode('VisualSlideImages')}
                />
                <span>{TR.convertDialogs.pptVisual}</span>
              </label>
              {pptxMode === 'VisualSlideImages' && (
                <label className="flex items-center gap-2 pt-1">
                  <span>{TR.convertDialogs.imgDpiLabel}:</span>
                  <select
                    value={pptxDpi}
                    onChange={(e) => setPptxDpi(Number(e.target.value))}
                    className="border border-slate-300 rounded px-2 py-0.5 bg-white"
                  >
                    <option value={96}>96 DPI</option>
                    <option value={150}>150 DPI</option>
                    <option value={200}>200 DPI</option>
                    <option value={300}>300 DPI</option>
                  </select>
                </label>
              )}
            </div>
          )}

          {exportConvertTarget === 'html' && (
            <div className="space-y-2 p-3 rounded border border-slate-200 bg-slate-50">
              <div className="font-semibold text-slate-800">{TR.convertDialogs.htmlModeLabel}</div>
              <label className="flex items-center gap-2 cursor-pointer">
                <input
                  type="radio"
                  checked={htmlMode === 'SemanticFlow'}
                  onChange={() => setHtmlMode('SemanticFlow')}
                />
                <span>{TR.convertDialogs.htmlSemantic}</span>
              </label>
              <label className="flex items-center gap-2 cursor-pointer">
                <input
                  type="radio"
                  checked={htmlMode === 'FixedVisual'}
                  onChange={() => setHtmlMode('FixedVisual')}
                />
                <span>{TR.convertDialogs.htmlFixed}</span>
              </label>
              {htmlMode === 'SemanticFlow' ? (
                <label className="flex items-center gap-2 pt-1 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={embedBase64}
                    onChange={(e) => setEmbedBase64(e.target.checked)}
                  />
                  <span>{TR.convertDialogs.htmlEmbedBase64}</span>
                </label>
              ) : (
                <label className="flex items-center gap-2 pt-1">
                  <span>{TR.convertDialogs.imgDpiLabel}:</span>
                  <select
                    value={htmlDpi}
                    onChange={(e) => setHtmlDpi(Number(e.target.value))}
                    className="border border-slate-300 rounded px-2 py-0.5 bg-white"
                  >
                    <option value={96}>96 DPI</option>
                    <option value={144}>144 DPI</option>
                    <option value={200}>200 DPI</option>
                  </select>
                </label>
              )}
            </div>
          )}

          {exportConvertTarget === 'images' && (
            <div className="grid grid-cols-2 gap-3 p-3 rounded border border-slate-200 bg-slate-50">
              <label className="space-y-1">
                <span className="font-semibold text-slate-800 block">
                  {TR.convertDialogs.imgFormatLabel}
                </span>
                <select
                  value={imgFormat}
                  onChange={(e) => setImgFormat(e.target.value as ImageExportFormat)}
                  className="w-full border border-slate-300 rounded px-2 py-1 bg-white"
                >
                  <option value="Png">PNG (Kayıpsız)</option>
                  <option value="Jpeg">JPEG (Sıkıştırılmış)</option>
                  <option value="TiffMultiPage">TIFF (Tek Çok Sayfalı Dosya)</option>
                  <option value="TiffSinglePage">TIFF (Her Sayfa Ayrı)</option>
                  <option value="WebP">WebP</option>
                  <option value="Bmp">BMP</option>
                </select>
              </label>
              <label className="space-y-1">
                <span className="font-semibold text-slate-800 block">
                  {TR.convertDialogs.imgDpiLabel}
                </span>
                <select
                  value={imgDpi}
                  onChange={(e) => setImgDpi(Number(e.target.value))}
                  className="w-full border border-slate-300 rounded px-2 py-1 bg-white"
                >
                  <option value={96}>96 DPI (Ekran)</option>
                  <option value={150}>150 DPI (Standart)</option>
                  <option value={200}>200 DPI</option>
                  <option value={300}>300 DPI (Baskı)</option>
                  <option value={600}>600 DPI (Yüksek)</option>
                </select>
              </label>
              {imgFormat !== 'TiffMultiPage' && (
                <label className="space-y-1">
                  <span className="font-semibold text-slate-800 block">
                    {TR.convertDialogs.imgPrefixLabel}
                  </span>
                  <input
                    type="text"
                    value={imgPrefix}
                    onChange={(e) => setImgPrefix(e.target.value)}
                    className="w-full border border-slate-300 rounded px-2 py-1 bg-white"
                  />
                </label>
              )}
              {imgFormat === 'Jpeg' && (
                <label className="space-y-1">
                  <span className="font-semibold text-slate-800 block">
                    {TR.convertDialogs.imgJpegQuality}: %{jpegQuality}
                  </span>
                  <input
                    type="range"
                    min={50}
                    max={100}
                    value={jpegQuality}
                    onChange={(e) => setJpegQuality(Number(e.target.value))}
                    className="w-full"
                  />
                </label>
              )}
            </div>
          )}

          {lastReport && (
            <div className="flex items-start gap-2 p-2.5 rounded border border-emerald-300 bg-emerald-50 text-emerald-900">
              <CheckCircle2 className="w-4 h-4 mt-0.5 shrink-0" />
              <div>
                <div className="font-semibold">
                  {lastReport.format_label} dışa aktarıldı ({lastReport.pages_processed} sayfa ·{' '}
                  {lastReport.engine_used})
                </div>
                {lastReport.output_path && (
                  <div className="text-[11px] break-all">{lastReport.output_path}</div>
                )}
              </div>
            </div>
          )}

          {lastImgReport && (
            <div className="flex items-start gap-2 p-2.5 rounded border border-emerald-300 bg-emerald-50 text-emerald-900">
              <CheckCircle2 className="w-4 h-4 mt-0.5 shrink-0" />
              <div>
                <div className="font-semibold">
                  {lastImgReport.files.length} dosya ({lastImgReport.format_label}) kaydedildi.
                </div>
                <div className="text-[11px] break-all">{lastImgReport.output_dir}</div>
              </div>
            </div>
          )}
        </div>

        <div className="flex items-center justify-end gap-2 px-4 py-3 bg-slate-50 border-t border-slate-200">
          <button
            type="button"
            onClick={closeExportConvertDialog}
            className="px-3 py-1.5 rounded border border-slate-300 text-slate-700 hover:bg-slate-100"
          >
            {TR.pagesDialogs.common.close}
          </button>
          <button
            type="button"
            disabled={convertBusy || !rangePreview.valid}
            onClick={() => void handleRun()}
            className="inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded bg-purple-700 text-white font-semibold hover:bg-purple-800 disabled:opacity-50"
          >
            {convertBusy && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
            <span>
              {convertBusy ? TR.convertDialogs.busyConverting : TR.convertDialogs.exportRunBtn}
            </span>
          </button>
        </div>
      </div>
    </div>
  );
};
