import { invoke } from '@tauri-apps/api/core';
import type {
  FlattenOptions,
  FlattenRunOutcome,
  IccEnvironmentStatus,
  OptimizeOptions,
  OptimizeRunOutcome,
  PdfAConvertOptions,
  PdfXConvertOptions,
  PreflightOptions,
  PreflightProfile,
  PreflightSummary,
  StandardConvertOutcome,
  CreateFormFieldRequest,
  DetectedFieldCandidate,
  FormAggregateOptions,
  FormAggregationReport,
  FormDataFormat,
  FormFieldRecord,
  FormImportOutcome,
  FormMutateOutcome,
  FormRecalcOutcome,
  JsPreviewResult,
  UpdateFormFieldRequest,
  AccessibilityFixOutcome,
  AccessibilityReport,
  AddTagRequest,
  AutoTagOptions,
  ReadingOrderSentence,
  StructTagNode,
  StructureMutateOutcome,
  TagUpdateRequest,
  TtsSpeakRequest,
  TtsVoice,
} from '../types/pdf';
import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog';
import type {
  AlignmentKind,
  AnnotDeleteOutcome,
  AnnotMutationOutcome,
  AnnotationFilter,
  AnnotationRecord,
  AnnotationSortBy,
  AppendMergeOutcome,
  AttachmentDeleteOutcome,
  AttachmentMutationOutcome,
  BackgroundRequest,
  BatesBatchReport,
  BatesConfig,
  BatesSingleOutcome,
  BookmarkNode,
  CalloutRequest,
  CommentSummaryFormat,
  CompareOptions,
  ComparePageRenderPairBase64,
  CompareReport,
  CompareReportFormat,
  CompareSource,
  ConversionReport,
  ConvertToPdfOutcome,
  CropSpec,
  DocumentMetadata,
  DocumentSearchHit,
  DocumentSummary,
  DocxExportOptions,
  DynamicStampRequest,
  EditFlowOutcome,
  EditPageOutcome,
  EmbeddedAttachmentInfo,
  ExtractedMultimediaData,
  FlowFrame,
  FolderIndexReport,
  FolderSearchHit,
  HeaderFooterConfig,
  HtmlExportOptions,
  HyperlinkOutcome,
  HyperlinkTarget,
  ImageExportOptions,
  ImageExportReport,
  IndexStats,
  InkRequest,
  LocalOfficeCapabilities,
  MeasureUnit,
  MergeSourceInput,
  MultimediaKind,
  MultimediaOutcome,
  MutationOutcome,
  OcgLayer,
  OcrEnvironmentStatus,
  OcrOptions,
  OcrRunOutcome,
  PageEditableModel,
  PageOpOutcome,
  PageOrientation,
  PageRangeFilter,
  PageScaleCalibration,
  PageScaleOutcome,
  PptxExportOptions,
  ReflowBlock,
  RenderedPageData,
  ReplacePagesOutcome,
  SaveReport,
  ScanOptions,
  ScannerDevice,
  SearchOptions,
  ShapeRequest,
  SplitMode,
  SplitReport,
  StandardPageSize,
  StickyNoteRequest,
  SummaryExportReport,
  TextMarkupRequest,
  TextSpan,
  TextStyleSpec,
  ToPdfOptions,
  UpdateAnnotationRequest,
  VectorShapeSpec,
  WatermarkRequest,
  XfdfImportMode,
  XfdfImportOutcome,
  XlsxExportOptions,
} from '../types/pdf';

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && typeof window.__TAURI_INTERNALS__ !== 'undefined';
}

export async function pickOpenPdfPath(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const result = await openDialog({
    title: 'PDF Belgesi Aç',
    multiple: false,
    filters: [{ name: 'PDF Belgeleri', extensions: ['pdf'] }],
  });
  return typeof result === 'string' ? result : null;
}

export async function pickSavePdfPath(defaultName?: string): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const result = await saveDialog({
    title: 'PDF Belgesini Farklı Kaydet',
    defaultPath: defaultName,
    filters: [{ name: 'PDF Belgesi', extensions: ['pdf'] }],
  });
  return typeof result === 'string' ? result : null;
}

export async function pickFolderPath(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const result = await openDialog({
    title: 'Dizinlenecek Yerel PDF Klasörünü Seçin',
    directory: true,
    multiple: false,
  });
  return typeof result === 'string' ? result : null;
}

export async function pickOutputFolder(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const result = await openDialog({
    title: 'Çıktı Dosyalarının Kaydedileceği Klasörü Seçin',
    directory: true,
    multiple: false,
  });
  return typeof result === 'string' ? result : null;
}

export async function pickMultiMergeFiles(): Promise<string[]> {
  if (!isTauriRuntime()) return [];
  const result = await openDialog({
    title: 'Birleştirilecek PDF, Office, HTML, Görsel veya Metin Dosyalarını Seçin',
    multiple: true,
    filters: [
      {
        name: 'Desteklenen Dosyalar',
        extensions: [
          'pdf',
          'docx',
          'xlsx',
          'pptx',
          'html',
          'htm',
          'png',
          'jpg',
          'jpeg',
          'webp',
          'bmp',
          'tif',
          'tiff',
          'txt',
          'md',
        ],
      },
    ],
  });
  if (Array.isArray(result)) return result;
  return typeof result === 'string' ? [result] : [];
}

export async function pickConvertToPdfFiles(): Promise<string[]> {
  if (!isTauriRuntime()) return [];
  const result = await openDialog({
    title: "PDF'e Dönüştürülecek Yerel Dosyaları Seçin",
    multiple: true,
    filters: [
      {
        name: 'Dönüştürülebilir Dosyalar',
        extensions: [
          'docx',
          'xlsx',
          'pptx',
          'html',
          'htm',
          'png',
          'jpg',
          'jpeg',
          'tif',
          'tiff',
          'webp',
          'bmp',
          'txt',
          'md',
          'pdf',
        ],
      },
    ],
  });
  if (Array.isArray(result)) return result;
  return typeof result === 'string' ? [result] : [];
}

export async function pickMultiPdfFiles(): Promise<string[]> {
  if (!isTauriRuntime()) return [];
  const result = await openDialog({
    title: 'PDF Dosyalarını Seçin',
    multiple: true,
    filters: [{ name: 'PDF Belgeleri', extensions: ['pdf'] }],
  });
  if (Array.isArray(result)) return result;
  return typeof result === 'string' ? [result] : [];
}

export async function pickImagePath(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const result = await openDialog({
    title: 'Yerel Görsel Dosyası Seç',
    multiple: false,
    filters: [
      {
        name: 'Görsel Dosyaları',
        extensions: ['png', 'jpg', 'jpeg', 'webp', 'bmp', 'tif', 'tiff'],
      },
    ],
  });
  return typeof result === 'string' ? result : null;
}

export async function pickLocalFilePath(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const result = await openDialog({
    title: 'Köprü İçin Yerel Dosya Seç',
    multiple: false,
  });
  return typeof result === 'string' ? result : null;
}

export async function pickAnyLocalFilePath(title = 'Eklenecek Yerel Dosyayı Seçin'): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const result = await openDialog({
    title,
    multiple: false,
  });
  return typeof result === 'string' ? result : null;
}

export async function pickIccProfilePath(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const result = await openDialog({
    title: 'Özel CMYK ICC Renk Profili Seçin',
    multiple: false,
    filters: [{ name: 'ICC Renk Profili', extensions: ['icc', 'icm'] }],
  });
  return typeof result === 'string' ? result : null;
}

export async function pickSaveFilePath(
  defaultName: string,
  filterName: string,
  extensions: string[],
): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const result = await saveDialog({
    title: 'Dosyayı Kaydet',
    defaultPath: defaultName,
    filters: [{ name: filterName, extensions }],
  });
  return typeof result === 'string' ? result : null;
}

export async function pickFormDataImportFile(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const result = await openDialog({
    title: 'İçe Aktarılacak Form Veri Dosyasını Seçin',
    multiple: false,
    filters: [
      {
        name: 'Form Verisi (XFDF, FDF, XML, CSV)',
        extensions: ['xfdf', 'fdf', 'xml', 'csv'],
      },
    ],
  });
  return typeof result === 'string' ? result : null;
}

export async function pickOpenXfdfPath(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const result = await openDialog({
    title: 'İçe Aktarılacak XFDF Yorum Dosyasını Seçin',
    multiple: false,
    filters: [{ name: 'XFDF Yorum Dosyası', extensions: ['xfdf', 'xml'] }],
  });
  return typeof result === 'string' ? result : null;
}

export async function pickSaveXfdfPath(defaultName?: string): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const result = await saveDialog({
    title: 'Yorumları XFDF Olarak Kaydet',
    defaultPath: defaultName,
    filters: [{ name: 'XFDF Yorum Dosyası', extensions: ['xfdf'] }],
  });
  return typeof result === 'string' ? result : null;
}

export async function pickMultimediaPath(kind: MultimediaKind): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const filter =
    kind === 'Audio'
      ? { name: 'Ses Dosyaları', extensions: ['mp3', 'wav', 'ogg', 'm4a'] }
      : kind === 'Video'
        ? { name: 'Video Dosyaları', extensions: ['mp4', 'webm', 'm4v'] }
        : { name: '3B Modeller (OBJ / STL / U3D)', extensions: ['obj', 'stl', 'u3d'] };
  const title =
    kind === 'Audio'
      ? 'Sayfaya Gömülecek Ses Dosyasını Seç'
      : kind === 'Video'
        ? 'Sayfaya Gömülecek Video Dosyasını Seç'
        : 'Sayfaya Gömülecek 3B Modeli Seç';
  const result = await openDialog({
    title,
    multiple: false,
    filters: [filter],
  });
  return typeof result === 'string' ? result : null;
}

export const pdfApi = {
  createBlankDocument: (widthPt = 595.28, heightPt = 841.89) =>
    invoke<DocumentSummary>('create_blank_document', { widthPt, heightPt }),

  openDocument: (path: string) => invoke<DocumentSummary>('open_document', { path }),

  closeDocument: (docId: string) => invoke<void>('close_document', { docId }),

  saveDocument: (docId: string) => invoke<SaveReport>('save_document', { docId }),

  saveDocumentAs: (docId: string, path: string) =>
    invoke<SaveReport>('save_document_as', { docId, path }),

  getDocumentSummary: (docId: string) =>
    invoke<DocumentSummary>('get_document_summary', { docId }),

  undoDocument: (docId: string) => invoke<MutationOutcome>('undo_document', { docId }),

  redoDocument: (docId: string) => invoke<MutationOutcome>('redo_document', { docId }),

  getMetadata: (docId: string) => invoke<DocumentMetadata>('get_metadata', { docId }),

  setMetadata: (docId: string, metadata: DocumentMetadata) =>
    invoke<DocumentSummary>('set_metadata', { docId, metadata }),

  getBookmarks: (docId: string) => invoke<BookmarkNode[]>('get_bookmarks', { docId }),

  saveBookmarks: (docId: string, bookmarks: BookmarkNode[]) =>
    invoke<DocumentSummary>('save_bookmarks', { docId, bookmarks }),

  getOcgLayers: (docId: string) => invoke<OcgLayer[]>('get_ocg_layers', { docId }),

  createOcgLayer: (docId: string, name: string, visible: boolean) =>
    invoke<{ object_id: [number, number]; layers: OcgLayer[]; summary: DocumentSummary }>(
      'create_ocg_layer_cmd',
      { docId, name, visible },
    ),

  setOcgVisibility: (docId: string, objectId: [number, number], visible: boolean) =>
    invoke<{ layers: OcgLayer[]; summary: DocumentSummary }>('set_ocg_visibility', {
      docId,
      objectId,
      visible,
    }),

  setOcgLocked: (docId: string, objectId: [number, number], locked: boolean) =>
    invoke<{ layers: OcgLayer[]; summary: DocumentSummary }>('set_ocg_locked', {
      docId,
      objectId,
      locked,
    }),

  mergeOcgLayers: (
    docId: string,
    sourceIds: [number, number][],
    targetId: [number, number],
  ) =>
    invoke<{ layers: OcgLayer[]; summary: DocumentSummary }>('merge_ocg_layers', {
      docId,
      sourceIds,
      targetId,
    }),

  renderPagePngBase64: (
    docId: string,
    pageNumber: number,
    dpi: number,
    clipPx?: [number, number, number, number],
  ) =>
    invoke<RenderedPageData>('render_page_png_base64', {
      docId,
      pageNumber,
      dpi,
      clipPx: clipPx ?? null,
    }),

  renderThumbnailBase64: (docId: string, pageNumber: number, maxWidthPx = 160) =>
    invoke<RenderedPageData>('render_thumbnail_base64', {
      docId,
      pageNumber,
      maxWidthPx,
    }),

  searchCurrentDocument: (docId: string, query: string, options: SearchOptions) =>
    invoke<DocumentSearchHit[]>('search_current_document', {
      docId,
      query,
      options,
    }),

  getReflowContent: (docId: string, pageNumber?: number) =>
    invoke<ReflowBlock[]>('get_reflow_content', {
      docId,
      pageNumber: pageNumber ?? null,
    }),

  indexFolder: (folderPath: string) =>
    invoke<FolderIndexReport>('index_folder', { folderPath }),

  getFolderIndexStats: () => invoke<IndexStats>('get_folder_index_stats'),

  getRenderBackend: () => invoke<string>('get_render_backend'),

  searchFolderIndex: (query: string, options: SearchOptions, limit = 100) =>
    invoke<FolderSearchHit[]>('search_folder_index', { query, options, limit }),

  listAvailableFonts: () => invoke<string[]>('list_available_fonts'),

  inspectPageEditable: (docId: string, pageNumber: number) =>
    invoke<PageEditableModel>('inspect_page_editable', { docId, pageNumber }),

  editParagraph: (
    docId: string,
    pageNumber: number,
    blockId: string,
    newText: string,
    style: TextStyleSpec,
  ) =>
    invoke<EditPageOutcome>('edit_paragraph_cmd', {
      docId,
      pageNumber,
      blockId,
      newText,
      style,
    }),

  addTextBlock: (
    docId: string,
    pageNumber: number,
    rect: [number, number, number, number],
    text: string,
    style: TextStyleSpec,
  ) =>
    invoke<EditPageOutcome>('add_text_block_cmd', {
      docId,
      pageNumber,
      rect,
      text,
      style,
    }),

  joinTextBlocks: (docId: string, pageNumber: number, blockIds: string[]) =>
    invoke<EditPageOutcome>('join_text_blocks_cmd', {
      docId,
      pageNumber,
      blockIds,
    }),

  linkTextBlocks: (
    docId: string,
    frames: FlowFrame[],
    initialText: string,
    style: TextStyleSpec,
  ) =>
    invoke<EditFlowOutcome>('link_text_blocks_cmd', {
      docId,
      frames,
      initialText,
      style,
    }),

  editFlowChain: (
    docId: string,
    chainId: string,
    newText: string,
    style: TextStyleSpec,
  ) =>
    invoke<EditFlowOutcome>('edit_flow_chain_cmd', {
      docId,
      chainId,
      newText,
      style,
    }),

  unlinkTextBlocks: (docId: string, chainId: string) =>
    invoke<DocumentSummary>('unlink_text_blocks_cmd', { docId, chainId }),

  insertImageFromFile: (
    docId: string,
    pageNumber: number,
    imagePath: string,
    rect: [number, number, number, number],
  ) =>
    invoke<EditPageOutcome>('insert_image_from_file_cmd', {
      docId,
      pageNumber,
      imagePath,
      rect,
    }),

  transformImage: (
    docId: string,
    pageNumber: number,
    nodeId: string,
    newRect: [number, number, number, number],
    rotationDeg: number,
  ) =>
    invoke<EditPageOutcome>('transform_image_cmd', {
      docId,
      pageNumber,
      nodeId,
      newRect,
      rotationDeg,
    }),

  cropImage: (
    docId: string,
    pageNumber: number,
    nodeId: string,
    cropUv: [number, number, number, number],
  ) =>
    invoke<EditPageOutcome>('crop_image_cmd', {
      docId,
      pageNumber,
      nodeId,
      cropUv,
    }),

  replaceImageFromFile: (
    docId: string,
    pageNumber: number,
    nodeId: string,
    imagePath: string,
  ) =>
    invoke<EditPageOutcome>('replace_image_from_file_cmd', {
      docId,
      pageNumber,
      nodeId,
      imagePath,
    }),

  insertVectorShape: (docId: string, pageNumber: number, spec: VectorShapeSpec) =>
    invoke<EditPageOutcome>('insert_vector_shape_cmd', {
      docId,
      pageNumber,
      spec,
    }),

  transformPath: (
    docId: string,
    pageNumber: number,
    nodeId: string,
    dx: number,
    dy: number,
    scaleX: number,
    scaleY: number,
    rotationDeg: number,
  ) =>
    invoke<EditPageOutcome>('transform_path_cmd', {
      docId,
      pageNumber,
      nodeId,
      dx,
      dy,
      scaleX,
      scaleY,
      rotationDeg,
    }),

  deletePageObject: (docId: string, pageNumber: number, nodeId: string) =>
    invoke<EditPageOutcome>('delete_page_object_cmd', {
      docId,
      pageNumber,
      nodeId,
    }),

  alignPageObjects: (
    docId: string,
    pageNumber: number,
    nodeIds: string[],
    alignment: AlignmentKind,
  ) =>
    invoke<EditPageOutcome>('align_page_objects_cmd', {
      docId,
      pageNumber,
      nodeIds,
      alignment,
    }),

  applyHeadersFooters: (docId: string, config: HeaderFooterConfig) =>
    invoke<DocumentSummary>('apply_headers_footers_cmd', { docId, config }),

  removeHeadersFooters: (docId: string) =>
    invoke<DocumentSummary>('remove_headers_footers_cmd', { docId }),

  applyWatermark: (docId: string, request: WatermarkRequest) =>
    invoke<DocumentSummary>('apply_watermark_cmd', { docId, request }),

  removeWatermarks: (docId: string) =>
    invoke<DocumentSummary>('remove_watermarks_cmd', { docId }),

  applyBackground: (docId: string, request: BackgroundRequest) =>
    invoke<DocumentSummary>('apply_background_cmd', { docId, request }),

  removeBackgrounds: (docId: string) =>
    invoke<DocumentSummary>('remove_backgrounds_cmd', { docId }),

  addHyperlink: (
    docId: string,
    pageNumber: number,
    rect: [number, number, number, number],
    target: HyperlinkTarget,
    borderRgb: [number, number, number] | null,
  ) =>
    invoke<HyperlinkOutcome>('add_hyperlink_cmd', {
      docId,
      pageNumber,
      rect,
      target,
      borderRgb,
    }),

  deleteHyperlink: (
    docId: string,
    pageNumber: number,
    annotId: [number, number],
  ) =>
    invoke<DocumentSummary>('delete_hyperlink_cmd', {
      docId,
      pageNumber,
      annotId,
    }),

  embedMultimediaFromFile: (
    docId: string,
    pageNumber: number,
    rect: [number, number, number, number],
    kind: MultimediaKind,
    filePath: string,
  ) =>
    invoke<MultimediaOutcome>('embed_multimedia_from_file_cmd', {
      docId,
      pageNumber,
      rect,
      kind,
      filePath,
    }),

  getMultimediaBase64: (docId: string, annotId: [number, number]) =>
    invoke<ExtractedMultimediaData>('get_multimedia_base64_cmd', {
      docId,
      annotId,
    }),

  deleteMultimedia: (
    docId: string,
    pageNumber: number,
    annotId: [number, number],
  ) =>
    invoke<DocumentSummary>('delete_multimedia_cmd', {
      docId,
      pageNumber,
      annotId,
    }),

  mergeFilesToNewDoc: (
    sources: MergeSourceInput[],
    addBookmarks: boolean,
    outputPath?: string | null,
  ) =>
    invoke<DocumentSummary>('merge_files_to_new_doc_cmd', {
      sources,
      addBookmarks,
      outputPath: outputPath ?? null,
    }),

  appendFilesToDoc: (
    docId: string,
    sources: MergeSourceInput[],
    insertAfterPage: number | null,
    addBookmarks: boolean,
  ) =>
    invoke<AppendMergeOutcome>('append_files_to_doc_cmd', {
      docId,
      sources,
      insertAfterPage,
      addBookmarks,
    }),

  splitDocument: (
    docId: string,
    outputDir: string,
    filenamePrefix: string,
    mode: SplitMode,
  ) =>
    invoke<SplitReport>('split_document_cmd', {
      docId,
      outputDir,
      filenamePrefix,
      mode,
    }),

  reorderPages: (docId: string, newOrder: number[]) =>
    invoke<DocumentSummary>('reorder_pages_cmd', { docId, newOrder }),

  rotatePages: (docId: string, pageNumbers: number[], deltaDeg: number) =>
    invoke<DocumentSummary>('rotate_pages_cmd', { docId, pageNumbers, deltaDeg }),

  deletePages: (docId: string, pageNumbers: number[]) =>
    invoke<DocumentSummary>('delete_pages_cmd', { docId, pageNumbers }),

  duplicatePages: (docId: string, pageNumbers: number[]) =>
    invoke<DocumentSummary>('duplicate_pages_cmd', { docId, pageNumbers }),

  extractPagesToNewDoc: (docId: string, pageNumbers: number[]) =>
    invoke<DocumentSummary>('extract_pages_to_new_doc_cmd', { docId, pageNumbers }),

  extractPagesToFile: (docId: string, pageNumbers: number[], outputPath: string) =>
    invoke<SaveReport>('extract_pages_to_file_cmd', {
      docId,
      pageNumbers,
      outputPath,
    }),

  replacePages: (
    docId: string,
    targetStartPage: number,
    targetEndPage: number,
    sourcePdfPath: string,
    sourceStartPage: number,
  ) =>
    invoke<ReplacePagesOutcome>('replace_pages_cmd', {
      docId,
      targetStartPage,
      targetEndPage,
      sourcePdfPath,
      sourceStartPage,
    }),

  insertBlankPages: (
    docId: string,
    insertAfterPage: number,
    count: number,
    size: StandardPageSize,
    orientation: PageOrientation,
  ) =>
    invoke<DocumentSummary>('insert_blank_pages_cmd', {
      docId,
      insertAfterPage,
      count,
      size,
      orientation,
    }),

  listLocalScanners: () => invoke<ScannerDevice[]>('list_local_scanners_cmd'),

  scanAndInsertPage: (
    docId: string,
    insertAfterPage: number,
    options: ScanOptions,
  ) =>
    invoke<DocumentSummary>('scan_and_insert_page_cmd', {
      docId,
      insertAfterPage,
      options,
    }),

  insertScannedImageFile: (
    docId: string,
    insertAfterPage: number,
    imagePath: string,
    dpi: number,
  ) =>
    invoke<DocumentSummary>('insert_scanned_image_file_cmd', {
      docId,
      insertAfterPage,
      imagePath,
      dpi,
    }),

  cropPages: (
    docId: string,
    spec: CropSpec,
    range: PageRangeFilter,
    updateMediaBox: boolean,
  ) =>
    invoke<PageOpOutcome>('crop_pages_cmd', {
      docId,
      spec,
      range,
      updateMediaBox,
    }),

  resizePages: (
    docId: string,
    targetSize: StandardPageSize,
    orientation: PageOrientation,
    scaleContent: boolean,
    range: PageRangeFilter,
  ) =>
    invoke<PageOpOutcome>('resize_pages_cmd', {
      docId,
      targetSize,
      orientation,
      scaleContent,
      range,
    }),

  applyBates: (docId: string, config: BatesConfig) =>
    invoke<BatesSingleOutcome>('apply_bates_cmd', { docId, config }),

  removeBates: (docId: string) => invoke<PageOpOutcome>('remove_bates_cmd', { docId }),

  applyBatesToFiles: (
    inputPaths: string[],
    outputDir: string,
    config: BatesConfig,
  ) =>
    invoke<BatesBatchReport>('apply_bates_to_files_cmd', {
      inputPaths,
      outputDir,
      config,
    }),

  // =========================================================================
  // Faz 5 — Açıklamalar, Ölçümler, Damgalar, Ekler, Karşılaştırma & XFDF
  // =========================================================================

  listAnnotations: (
    docId: string,
    pageNumber?: number | null,
    filter?: AnnotationFilter | null,
    sortBy?: AnnotationSortBy | null,
  ) =>
    invoke<AnnotationRecord[]>('list_annotations_cmd', {
      docId,
      pageNumber: pageNumber ?? null,
      filter: filter ?? null,
      sortBy: sortBy ?? null,
    }),

  getPageTextSpans: (docId: string, pageNumber: number) =>
    invoke<TextSpan[]>('get_page_text_spans_cmd', { docId, pageNumber }),

  addTextMarkup: (docId: string, req: TextMarkupRequest) =>
    invoke<AnnotMutationOutcome>('add_text_markup_cmd', { docId, req }),

  addStickyNote: (docId: string, req: StickyNoteRequest) =>
    invoke<AnnotMutationOutcome>('add_sticky_note_cmd', { docId, req }),

  replyToAnnotation: (
    docId: string,
    pageNumber: number,
    parentAnnotId: [number, number],
    author: string,
    contents: string,
  ) =>
    invoke<AnnotMutationOutcome>('reply_to_annotation_cmd', {
      docId,
      pageNumber,
      parentAnnotId,
      author,
      contents,
    }),

  addCallout: (docId: string, req: CalloutRequest) =>
    invoke<AnnotMutationOutcome>('add_callout_cmd', { docId, req }),

  addInkDrawing: (docId: string, req: InkRequest) =>
    invoke<AnnotMutationOutcome>('add_ink_drawing_cmd', { docId, req }),

  addShapeAnnotation: (docId: string, req: ShapeRequest) =>
    invoke<AnnotMutationOutcome>('add_shape_annotation_cmd', { docId, req }),

  updateAnnotation: (docId: string, req: UpdateAnnotationRequest) =>
    invoke<AnnotMutationOutcome>('update_annotation_cmd', { docId, req }),

  deleteAnnotation: (
    docId: string,
    pageNumber: number,
    annotId: [number, number],
  ) =>
    invoke<AnnotDeleteOutcome>('delete_annotation_cmd', {
      docId,
      pageNumber,
      annotId,
    }),

  getPageScale: (docId: string, pageNumber: number) =>
    invoke<PageScaleCalibration>('get_page_scale_cmd', { docId, pageNumber }),

  setPageScale: (
    docId: string,
    pageNumber: number,
    calibration: PageScaleCalibration,
    applyToAllPages: boolean,
  ) =>
    invoke<PageScaleOutcome>('set_page_scale_cmd', {
      docId,
      pageNumber,
      calibration,
      applyToAllPages,
    }),

  calibrateScaleFromSegment: (
    p1: [number, number],
    p2: [number, number],
    knownLength: number,
    unit: MeasureUnit,
    precision: number,
  ) =>
    invoke<PageScaleCalibration>('calibrate_scale_from_segment_cmd', {
      p1,
      p2,
      knownLength,
      unit,
      precision,
    }),

  addDistanceMeasurement: (
    docId: string,
    pageNumber: number,
    p1: [number, number],
    p2: [number, number],
    colorRgb: [number, number, number],
    borderWidth: number,
    opacity: number,
    author: string,
    contents?: string | null,
  ) =>
    invoke<AnnotMutationOutcome>('add_distance_measurement_cmd', {
      docId,
      pageNumber,
      p1,
      p2,
      colorRgb,
      borderWidth,
      opacity,
      author,
      contents: contents ?? null,
    }),

  addPerimeterMeasurement: (
    docId: string,
    pageNumber: number,
    vertices: [number, number][],
    colorRgb: [number, number, number],
    borderWidth: number,
    opacity: number,
    author: string,
    contents?: string | null,
  ) =>
    invoke<AnnotMutationOutcome>('add_perimeter_measurement_cmd', {
      docId,
      pageNumber,
      vertices,
      colorRgb,
      borderWidth,
      opacity,
      author,
      contents: contents ?? null,
    }),

  addAreaMeasurement: (
    docId: string,
    pageNumber: number,
    vertices: [number, number][],
    colorRgb: [number, number, number],
    interiorRgb: [number, number, number] | null,
    borderWidth: number,
    opacity: number,
    author: string,
    contents?: string | null,
  ) =>
    invoke<AnnotMutationOutcome>('add_area_measurement_cmd', {
      docId,
      pageNumber,
      vertices,
      colorRgb,
      interiorRgb,
      borderWidth,
      opacity,
      author,
      contents: contents ?? null,
    }),

  addDynamicStamp: (docId: string, req: DynamicStampRequest) =>
    invoke<AnnotMutationOutcome>('add_dynamic_stamp_cmd', { docId, req }),

  addImageStampFromFile: (
    docId: string,
    pageNumber: number,
    imagePath: string,
    rect: [number, number, number, number],
    opacity: number,
    angleDeg: number,
    author: string,
    contents?: string | null,
  ) =>
    invoke<AnnotMutationOutcome>('add_image_stamp_from_file_cmd', {
      docId,
      pageNumber,
      imagePath,
      rect,
      opacity,
      angleDeg,
      author,
      contents: contents ?? null,
    }),

  listAttachments: (docId: string) =>
    invoke<EmbeddedAttachmentInfo[]>('list_attachments_cmd', { docId }),

  addDocumentAttachmentFromFile: (
    docId: string,
    filePath: string,
    description: string,
  ) =>
    invoke<AttachmentMutationOutcome>('add_document_attachment_from_file_cmd', {
      docId,
      filePath,
      description,
    }),

  addPageAttachmentFromFile: (
    docId: string,
    pageNumber: number,
    point: [number, number],
    filePath: string,
    description: string,
    colorRgb: [number, number, number],
    author: string,
  ) =>
    invoke<AnnotMutationOutcome>('add_page_attachment_from_file_cmd', {
      docId,
      pageNumber,
      point,
      filePath,
      description,
      colorRgb,
      author,
    }),

  extractAttachmentToFile: (
    docId: string,
    filespecOrAnnotId: [number, number],
    outputPath: string,
  ) =>
    invoke<string>('extract_attachment_to_file_cmd', {
      docId,
      filespecOrAnnotId,
      outputPath,
    }),

  deleteAttachment: (
    docId: string,
    filespecId: [number, number],
    pageNumber: number | null,
    annotId: [number, number] | null,
  ) =>
    invoke<AttachmentDeleteOutcome>('delete_attachment_cmd', {
      docId,
      filespecId,
      pageNumber,
      annotId,
    }),

  compareDocuments: (
    oldSource: CompareSource,
    newSource: CompareSource,
    options: CompareOptions,
  ) =>
    invoke<CompareReport>('compare_documents_cmd', {
      oldSource,
      newSource,
      options,
    }),

  renderComparePagePair: (
    oldSource: CompareSource,
    newSource: CompareSource,
    pageNumber: number,
    dpi?: number,
    threshold?: number,
  ) =>
    invoke<ComparePageRenderPairBase64>('render_compare_page_pair_cmd', {
      oldSource,
      newSource,
      pageNumber,
      dpi: dpi ?? null,
      threshold: threshold ?? null,
    }),

  exportCompareReport: (
    report: CompareReport,
    format: CompareReportFormat,
    outputPath: string,
  ) =>
    invoke<string>('export_compare_report_cmd', {
      report,
      format,
      outputPath,
    }),

  exportXfdfToFile: (
    docId: string,
    outputPath: string,
    filter?: AnnotationFilter | null,
  ) =>
    invoke<number>('export_xfdf_to_file_cmd', {
      docId,
      outputPath,
      filter: filter ?? null,
    }),

  importXfdfFromFile: (
    docId: string,
    xfdfPath: string,
    mode: XfdfImportMode,
  ) =>
    invoke<XfdfImportOutcome>('import_xfdf_from_file_cmd', {
      docId,
      xfdfPath,
      mode,
    }),

  exportCommentSummary: (
    docId: string,
    filter: AnnotationFilter | null,
    sortBy: AnnotationSortBy,
    format: CommentSummaryFormat,
    outputPath: string,
  ) =>
    invoke<SummaryExportReport>('export_comment_summary_cmd', {
      docId,
      filter,
      sortBy,
      format,
      outputPath,
    }),

  convertPdfToDocx: (docId: string, outputPath: string, options: DocxExportOptions) =>
    invoke<ConversionReport>('convert_pdf_to_docx_cmd', {
      docId,
      outputPath,
      options,
    }),

  convertPdfToXlsx: (docId: string, outputPath: string, options: XlsxExportOptions) =>
    invoke<ConversionReport>('convert_pdf_to_xlsx_cmd', {
      docId,
      outputPath,
      options,
    }),

  convertPdfToPptx: (docId: string, outputPath: string, options: PptxExportOptions) =>
    invoke<ConversionReport>('convert_pdf_to_pptx_cmd', {
      docId,
      outputPath,
      options,
    }),

  convertPdfToHtml: (docId: string, outputPath: string, options: HtmlExportOptions) =>
    invoke<ConversionReport>('convert_pdf_to_html_cmd', {
      docId,
      outputPath,
      options,
    }),

  convertPdfToImages: (
    docId: string,
    outputDir: string,
    filenamePrefix: string,
    options: ImageExportOptions,
  ) =>
    invoke<ImageExportReport>('convert_pdf_to_images_cmd', {
      docId,
      outputDir,
      filenamePrefix,
      options,
    }),

  convertFilesToPdf: (
    inputPaths: string[],
    options: ToPdfOptions,
    outputPath: string | null,
    openInTab: boolean,
  ) =>
    invoke<ConvertToPdfOutcome>('convert_files_to_pdf_cmd', {
      inputPaths,
      options,
      outputPath,
      openInTab,
    }),

  detectLocalOfficeEngines: () =>
    invoke<LocalOfficeCapabilities>('detect_local_office_engines_cmd'),

  getOcrStatus: () => invoke<OcrEnvironmentStatus>('get_ocr_status_cmd'),

  runOcrOnDocument: (docId: string, options: OcrOptions) =>
    invoke<OcrRunOutcome>('run_ocr_on_document_cmd', {
      docId,
      options,
    }),

  getIccEnvironmentStatus: () =>
    invoke<IccEnvironmentStatus>('get_icc_environment_status_cmd'),

  optimizePdf: (
    docId: string,
    options: OptimizeOptions,
    saveOutputPath: string | null,
  ) =>
    invoke<OptimizeRunOutcome>('optimize_pdf_cmd', {
      docId,
      options,
      saveOutputPath,
    }),

  flattenPdf: (docId: string, options: FlattenOptions) =>
    invoke<FlattenRunOutcome>('flatten_pdf_cmd', {
      docId,
      options,
    }),

  runPreflight: (docId: string, options: PreflightOptions) =>
    invoke<PreflightSummary>('run_preflight_cmd', {
      docId,
      options,
    }),

  applyPreflightAutofix: (docId: string, profile: PreflightProfile) =>
    invoke<StandardConvertOutcome>('apply_preflight_autofix_cmd', {
      docId,
      profile,
    }),

  convertToPdfA: (
    docId: string,
    options: PdfAConvertOptions,
    outputPath: string | null,
  ) =>
    invoke<StandardConvertOutcome>('convert_to_pdf_a_cmd', {
      docId,
      options,
      outputPath,
    }),

  convertToPdfX: (
    docId: string,
    options: PdfXConvertOptions,
    outputPath: string | null,
  ) =>
    invoke<StandardConvertOutcome>('convert_to_pdf_x_cmd', {
      docId,
      options,
      outputPath,
    }),

  exportPreflightReportHtml: (
    docId: string,
    summary: PreflightSummary,
    outputPath: string,
  ) =>
    invoke<string>('export_preflight_report_html_cmd', {
      docId,
      summary,
      outputPath,
    }),

  listFormFields: (docId: string) =>
    invoke<FormFieldRecord[]>('list_form_fields_cmd', { docId }),

  detectFormFields: (docId: string, pageNumber: number) =>
    invoke<DetectedFieldCandidate[]>('detect_form_fields_cmd', {
      docId,
      pageNumber,
    }),

  applyDetectedFormFields: (
    docId: string,
    candidates: DetectedFieldCandidate[],
  ) =>
    invoke<FormMutateOutcome>('apply_detected_form_fields_cmd', {
      docId,
      candidates,
    }),

  createFormField: (docId: string, req: CreateFormFieldRequest) =>
    invoke<FormMutateOutcome>('create_form_field_cmd', { docId, req }),

  updateFormField: (docId: string, req: UpdateFormFieldRequest) =>
    invoke<FormRecalcOutcome>('update_form_field_cmd', { docId, req }),

  setFormFieldValue: (docId: string, fieldName: string, value: string) =>
    invoke<FormRecalcOutcome>('set_form_field_value_cmd', {
      docId,
      fieldName,
      value,
    }),

  deleteFormField: (docId: string, widgetId: [number, number]) =>
    invoke<FormMutateOutcome>('delete_form_field_cmd', { docId, widgetId }),

  clearFormValues: (docId: string) =>
    invoke<FormRecalcOutcome>('clear_form_values_cmd', { docId }),

  recalculateForm: (docId: string) =>
    invoke<FormRecalcOutcome>('recalculate_form_cmd', { docId }),

  previewFormJs: (
    docId: string,
    script: string,
    targetFieldName: string,
    initialValue: string,
  ) =>
    invoke<JsPreviewResult>('preview_form_js_cmd', {
      docId,
      script,
      targetFieldName,
      initialValue,
    }),

  exportFormData: (
    docId: string,
    format: FormDataFormat,
    outputPath: string,
  ) =>
    invoke<number>('export_form_data_cmd', {
      docId,
      format,
      outputPath,
    }),

  importFormData: (
    docId: string,
    inputPath: string,
    format: FormDataFormat | null,
  ) =>
    invoke<FormImportOutcome>('import_form_data_cmd', {
      docId,
      inputPath,
      format,
    }),

  aggregateFormsSpreadsheet: (
    inputPaths: string[],
    outputPath: string,
    options: FormAggregateOptions,
  ) =>
    invoke<FormAggregationReport>('aggregate_forms_spreadsheet_cmd', {
      inputPaths,
      outputPath,
      options,
    }),

  listTtsVoices: () => invoke<TtsVoice[]>('list_tts_voices_cmd'),

  speakTtsText: (req: TtsSpeakRequest) =>
    invoke<void>('speak_tts_text_cmd', { req }),

  stopTts: () => invoke<void>('stop_tts_cmd'),

  getReadingOrderSentences: (docId: string, pageNumber: number | null) =>
    invoke<ReadingOrderSentence[]>('get_reading_order_sentences_cmd', {
      docId,
      pageNumber,
    }),

  getStructureTree: (docId: string) =>
    invoke<StructTagNode[]>('get_structure_tree_cmd', { docId }),

  autoTagDocument: (docId: string, options: AutoTagOptions) =>
    invoke<StructureMutateOutcome>('auto_tag_document_cmd', { docId, options }),

  updateStructureTag: (docId: string, req: TagUpdateRequest) =>
    invoke<StructureMutateOutcome>('update_structure_tag_cmd', { docId, req }),

  addStructureTag: (docId: string, req: AddTagRequest) =>
    invoke<StructureMutateOutcome>('add_structure_tag_cmd', { docId, req }),

  deleteStructureTag: (docId: string, objectId: [number, number]) =>
    invoke<StructureMutateOutcome>('delete_structure_tag_cmd', {
      docId,
      objectId,
    }),

  reorderStructureTag: (
    docId: string,
    objectId: [number, number],
    delta: number,
  ) =>
    invoke<StructureMutateOutcome>('reorder_structure_tag_cmd', {
      docId,
      objectId,
      delta,
    }),

  checkAccessibility: (docId: string) =>
    invoke<AccessibilityReport>('check_accessibility_cmd', { docId }),

  autofixAccessibility: (docId: string, defaultLang: string) =>
    invoke<AccessibilityFixOutcome>('autofix_accessibility_cmd', {
      docId,
      defaultLang,
    }),

  setAccessibilityMeta: (
    docId: string,
    lang: string,
    title: string | null,
    displayDocTitle: boolean,
    markPdfUaXmp: boolean,
  ) =>
    invoke<AccessibilityFixOutcome>('set_accessibility_meta_cmd', {
      docId,
      lang,
      title,
      displayDocTitle,
      markPdfUaXmp,
    }),

  exportAccessibilityReportHtml: (
    docId: string,
    report: AccessibilityReport,
    outputPath: string,
  ) =>
    invoke<string>('export_accessibility_report_html_cmd', {
      docId,
      report,
      outputPath,
    }),
};



