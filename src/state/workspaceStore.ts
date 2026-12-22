import { create } from 'zustand';
import type {
  FlattenOptions,
  FlattenReport,
  IccEnvironmentStatus,
  OptimizeOptions,
  OptimizeRunOutcome,
  PdfAConvertOptions,
  PdfXConvertOptions,
  PreflightOptions,
  PreflightProfile,
  PreflightSummary,
  StandardConversionReport,
  CreateFormFieldRequest,
  DetectedFieldCandidate,
  FieldValidationResult,
  FormAggregateOptions,
  FormAggregationReport,
  FormDataFormat,
  FormFieldRecord,
  FormImportReport,
  FormRecalcReport,
  FormToolMode,
  JsPreviewResult,
  UpdateFormFieldRequest,
  AccessibilityReport,
  AddTagRequest,
  AutoTagOptions,
  ReadingOrderSentence,
  StructTagNode,
  TagUpdateRequest,
  TtsVoice,
} from '../types/pdf';
import type {
  AlignmentKind,
  AnnotToolMode,
  AnnotationFilter,
  AnnotationRecord,
  AnnotationSortBy,
  BackgroundRequest,
  BatesBatchReport,
  BatesConfig,
  BookmarkNode,
  CalloutRequest,
  CommentSummaryFormat,
  ConversionReport,
  ConvertExportTarget,
  ConvertToPdfOutcome,
  CropSpec,
  DocumentMetadata,
  DocumentSearchHit,
  DocumentSummary,
  DocxExportOptions,
  EditToolMode,
  EmbeddedAttachmentInfo,
  FlowFrame,
  FolderSearchHit,
  HeaderFooterConfig,
  HtmlExportOptions,
  HyperlinkTarget,
  ImageExportOptions,
  ImageExportReport,
  IndexStats,
  InkRequest,
  LocalOfficeCapabilities,
  MergeSourceInput,
  MultimediaInfo,
  MultimediaKind,
  OcgLayer,
  OcrEnvironmentStatus,
  OcrOptions,
  OcrReport,
  PageEditableModel,
  PageOrientation,
  PageRangeFilter,
  PageScaleCalibration,
  PendingStampConfig,
  PptxExportOptions,
  ReflowTheme,
  RibbonTabId,
  ScanOptions,
  SearchOptions,
  ShapeRequest,
  SidebarTabId,
  SplitMode,
  SplitReport,
  SplitViewMode,
  StandardPageSize,
  StickyNoteRequest,
  TextMarkupRequest,
  TextStyleSpec,
  ToPdfOptions,
  UpdateAnnotationRequest,
  VectorShapeKind,
  VectorShapeSpec,
  WatermarkRequest,
  XfdfImportMode,
  XlsxExportOptions,
} from '../types/pdf';
import {
  isTauriRuntime,
  pdfApi,
  pickAnyLocalFilePath,
  pickFolderPath,
  pickImagePath,
  pickMultimediaPath,
  pickOpenPdfPath,
  pickOpenXfdfPath,
  pickSaveFilePath,
  pickSavePdfPath,
  pickSaveXfdfPath,
} from '../lib/ipc';
import { TR } from '../i18n/tr';

export interface ToastMessage {
  id: string;
  kind: 'info' | 'success' | 'error';
  text: string;
}

export interface TabSessionState {
  summary: DocumentSummary;
  bookmarks: BookmarkNode[];
  layers: OcgLayer[];
  primaryPage: number;
  secondaryPage: number;
}

interface WorkspaceState {
  tabs: Record<string, TabSessionState>;
  tabOrder: string[];
  activeDocId: string | null;
  activeRibbonTab: RibbonTabId;
  activeSidebar: SidebarTabId;
  splitView: SplitViewMode;
  readingMode: boolean;
  reflowMode: boolean;
  reflowTheme: ReflowTheme;
  reflowFontSize: number;
  zoomPercent: number;
  renderBackend: string;
  metadataDialogOpen: boolean;
  searchQuery: string;
  searchOptions: SearchOptions;
  docSearchHits: DocumentSearchHit[];
  activeHitIndex: number;
  indexedFolder: string | null;
  indexStats: IndexStats;
  indexing: boolean;
  searchHits: FolderSearchHit[];
  toast: ToastMessage | null;

  // Faz 3: İçerik düzenleme durumu
  availableFonts: string[];
  editTool: EditToolMode;
  activeShapeKind: VectorShapeKind;
  editableModel: PageEditableModel | null;
  selectedNodeIds: string[];
  activeEditParagraphId: string | null;
  pendingFlowFrames: FlowFrame[];
  pendingHyperlinkRect: [number, number, number, number] | null;
  headerFooterDialogOpen: boolean;
  watermarkDialogOpen: boolean;
  watermarkDialogTab: 'watermark' | 'background';
  hyperlinkDialogOpen: boolean;
  multimediaViewerTarget: MultimediaInfo | null;

  // Faz 4: Sayfa yönetimi iletişim kutuları
  mergeDialogOpen: boolean;
  splitDialogOpen: boolean;
  organizerModalOpen: boolean;
  replacePagesDialogOpen: boolean;
  replaceDefaultPage: number | null;
  insertBlankDialogOpen: boolean;
  scanDialogOpen: boolean;
  cropResizeDialogOpen: boolean;
  cropResizeTab: 'crop' | 'resize';
  batesDialogOpen: boolean;

  // Faz 5 — Açıklama ve İnceleme
  annotTool: AnnotToolMode;
  annotColor: [number, number, number];
  annotInteriorColor: [number, number, number] | null;
  annotOpacity: number;
  annotBorderWidth: number;
  annotAuthor: string;
  allAnnotations: AnnotationRecord[];
  attachments: EmbeddedAttachmentInfo[];
  pageScale: PageScaleCalibration;
  selectedAnnotId: [number, number] | null;
  annotFilter: AnnotationFilter;
  annotSortBy: AnnotationSortBy;
  pendingStampConfig: PendingStampConfig;
  scaleCalibrationDialogOpen: boolean;
  calibrationSegment: [[number, number], [number, number]] | null;
  stampDialogOpen: boolean;
  compareModalOpen: boolean;
  commentSummaryDialogOpen: boolean;

  // Faz 6 — Dönüştürme (Office / HTML / Görsel) ve Çevrimdışı OCR
  exportConvertDialogOpen: boolean;
  exportConvertTarget: ConvertExportTarget;
  fromFilesDialogOpen: boolean;
  ocrDialogOpen: boolean;
  convertBusy: boolean;
  ocrStatus: OcrEnvironmentStatus | null;
  localOfficeCaps: LocalOfficeCapabilities | null;

  // Faz 8 — Etkileşimli Formlar, JS Hesaplama ve Veri Yönetimi
  formDesignerMode: boolean;
  activeFormTool: FormToolMode;
  formFields: FormFieldRecord[];
  formValidations: FieldValidationResult[];
  selectedFormWidgetId: [number, number] | null;
  detectedFormCandidates: DetectedFieldCandidate[];
  formBusy: boolean;
  formAutoDetectDialogOpen: boolean;
  formCalcDialogOpen: boolean;
  formDataIoDialogOpen: boolean;
  formDataIoMode: 'import' | 'export';
  formAggregateDialogOpen: boolean;

  // Faz 9 — Çevrimdışı Sesli Okuma (TTS) ve PDF/UA Erişilebilirlik
  ttsBarOpen: boolean;
  ttsVoices: TtsVoice[];
  ttsSelectedVoiceId: string | null;
  ttsAutoLang: boolean;
  ttsRate: number;
  ttsVolume: number;
  ttsScope: 'page' | 'document';
  ttsSentences: ReadingOrderSentence[];
  ttsActiveIndex: number;
  ttsPlaying: boolean;
  ttsPaused: boolean;
  accessibilityDialogOpen: boolean;
  accessibilityBusy: boolean;
  structureTree: StructTagNode[];
  selectedStructTagId: [number, number] | null;
  lastAccessibilityReport: AccessibilityReport | null;

  setRibbonTab: (tab: RibbonTabId) => void;
  setSidebar: (tab: SidebarTabId) => void;
  setSplitView: (mode: SplitViewMode) => void;
  toggleReadingMode: () => void;
  setReadingMode: (enabled: boolean) => void;
  toggleReflowMode: () => void;
  setReflowTheme: (theme: ReflowTheme) => void;
  setReflowFontSize: (size: number) => void;
  setZoomPercent: (zoom: number) => void;
  setPrimaryPage: (page: number) => void;
  setSecondaryPage: (page: number) => void;
  setActiveDoc: (docId: string) => void;
  setMetadataDialogOpen: (open: boolean) => void;
  setSearchQuery: (q: string) => void;
  setSearchOptions: (opts: Partial<SearchOptions>) => void;
  setDocSearchHits: (hits: DocumentSearchHit[], activeIndex?: number) => void;
  selectSearchHit: (index: number) => void;
  nextSearchHit: () => void;
  prevSearchHit: () => void;
  showToast: (kind: ToastMessage['kind'], text: string) => void;
  clearToast: () => void;

  // Faz 3 Eylemleri
  setEditTool: (tool: EditToolMode) => void;
  setActiveShapeKind: (kind: VectorShapeKind) => void;
  setSelectedNodeIds: (ids: string[]) => void;
  toggleSelectedNodeId: (id: string, additive: boolean) => void;
  setActiveEditParagraphId: (blockId: string | null) => void;
  addPendingFlowFrame: (frame: FlowFrame) => void;
  clearPendingFlowFrames: () => void;
  setHeaderFooterDialogOpen: (open: boolean) => void;
  openWatermarkDialog: (tab: 'watermark' | 'background') => void;
  closeWatermarkDialog: () => void;
  openHyperlinkDialog: (rect?: [number, number, number, number] | null) => void;
  closeHyperlinkDialog: () => void;
  setMultimediaViewerTarget: (media: MultimediaInfo | null) => void;

  // Faz 4 İletişim Kutusu Eylemleri
  setMergeDialogOpen: (open: boolean) => void;
  setSplitDialogOpen: (open: boolean) => void;
  setOrganizerModalOpen: (open: boolean) => void;
  openReplacePagesDialog: (defaultPage?: number | null) => void;
  closeReplacePagesDialog: () => void;
  setInsertBlankDialogOpen: (open: boolean) => void;
  setScanDialogOpen: (open: boolean) => void;
  openCropResizeDialog: (tab?: 'crop' | 'resize') => void;
  closeCropResizeDialog: () => void;
  setBatesDialogOpen: (open: boolean) => void;

  upsertTabFromSummary: (
    summary: DocumentSummary,
    bookmarks?: BookmarkNode[],
    layers?: OcgLayer[],
  ) => void;
  closeTabLocal: (docId: string) => void;

  initBackendInfo: () => Promise<void>;
  createBlankDocument: () => Promise<void>;
  openDocumentFromDialog: () => Promise<void>;
  openDocumentAtPage: (path: string, pageNumber: number) => Promise<void>;
  saveActiveDocument: () => Promise<void>;
  saveActiveDocumentAs: () => Promise<void>;
  closeDocument: (docId: string) => Promise<void>;
  undoActive: () => Promise<void>;
  redoActive: () => Promise<void>;
  updateActiveMetadata: (meta: DocumentMetadata) => Promise<void>;
  saveActiveBookmarks: (bookmarks: BookmarkNode[]) => Promise<void>;
  createLayer: (name: string, visible: boolean) => Promise<void>;
  toggleLayerVisibility: (objectId: [number, number], visible: boolean) => Promise<void>;
  toggleLayerLocked: (objectId: [number, number], locked: boolean) => Promise<void>;
  mergeLayers: (sourceIds: [number, number][], targetId: [number, number]) => Promise<void>;
  runDocSearch: () => Promise<void>;
  pickAndIndexFolder: () => Promise<void>;
  runFolderSearch: () => Promise<void>;

  // Faz 3 Asenkron İstemci Eylemleri
  refreshEditableModel: (pageNumber?: number) => Promise<void>;
  commitParagraphEdit: (
    pageNumber: number,
    blockId: string,
    newText: string,
    style: TextStyleSpec,
  ) => Promise<void>;
  addTextBlock: (
    pageNumber: number,
    rect: [number, number, number, number],
    text: string,
    style: TextStyleSpec,
  ) => Promise<void>;
  joinSelectedBlocks: () => Promise<void>;
  createFlowChain: (
    frames: FlowFrame[],
    initialText: string,
    style: TextStyleSpec,
  ) => Promise<void>;
  editFlowChain: (
    chainId: string,
    newText: string,
    style: TextStyleSpec,
  ) => Promise<void>;
  unlinkFlowChain: (chainId: string) => Promise<void>;
  insertImageFromDialog: (
    pageNumber?: number,
    rect?: [number, number, number, number],
  ) => Promise<void>;
  transformImage: (
    pageNumber: number,
    nodeId: string,
    newRect: [number, number, number, number],
    rotationDeg: number,
  ) => Promise<void>;
  cropImage: (
    pageNumber: number,
    nodeId: string,
    cropUv: [number, number, number, number],
  ) => Promise<void>;
  replaceImageFromDialog: (pageNumber: number, nodeId: string) => Promise<void>;
  insertVectorShape: (pageNumber: number, spec: VectorShapeSpec) => Promise<void>;
  transformPath: (
    pageNumber: number,
    nodeId: string,
    dx: number,
    dy: number,
    scaleX: number,
    scaleY: number,
    rotationDeg: number,
  ) => Promise<void>;
  deleteSelectedObjects: () => Promise<void>;
  alignSelectedObjects: (alignment: AlignmentKind) => Promise<void>;
  applyHeadersFooters: (config: HeaderFooterConfig) => Promise<void>;
  removeHeadersFooters: () => Promise<void>;
  applyWatermark: (request: WatermarkRequest) => Promise<void>;
  removeWatermarks: () => Promise<void>;
  applyBackground: (request: BackgroundRequest) => Promise<void>;
  removeBackgrounds: () => Promise<void>;
  addHyperlink: (
    pageNumber: number,
    rect: [number, number, number, number],
    target: HyperlinkTarget,
    borderRgb: [number, number, number] | null,
  ) => Promise<void>;
  deleteHyperlink: (pageNumber: number, annotId: [number, number]) => Promise<void>;
  embedMultimediaFromDialog: (
    kind: MultimediaKind,
    pageNumber?: number,
    rect?: [number, number, number, number],
  ) => Promise<void>;
  deleteMultimedia: (pageNumber: number, annotId: [number, number]) => Promise<void>;

  // Faz 4 Asenkron Sayfa Yönetimi Eylemleri
  syncAfterPageMutation: (docId: string, summary: DocumentSummary) => Promise<void>;
  mergeFilesToNewDoc: (
    sources: MergeSourceInput[],
    addBookmarks: boolean,
    outputPath?: string | null,
  ) => Promise<void>;
  appendFilesToActiveDoc: (
    sources: MergeSourceInput[],
    insertAfterPage: number | null,
    addBookmarks: boolean,
  ) => Promise<void>;
  splitActiveDocument: (
    outputDir: string,
    filenamePrefix: string,
    mode: SplitMode,
  ) => Promise<SplitReport | null>;
  reorderActivePages: (newOrder: number[]) => Promise<void>;
  rotateActivePages: (pageNumbers: number[], deltaDeg: number) => Promise<void>;
  deleteActivePages: (pageNumbers: number[]) => Promise<void>;
  duplicateActivePages: (pageNumbers: number[]) => Promise<void>;
  extractPagesToNewTab: (pageNumbers: number[]) => Promise<void>;
  extractPagesToFile: (pageNumbers: number[], outputPath: string) => Promise<void>;
  replaceActivePages: (
    targetStartPage: number,
    targetEndPage: number,
    sourcePdfPath: string,
    sourceStartPage: number,
  ) => Promise<void>;
  insertBlankPages: (
    insertAfterPage: number,
    count: number,
    size: StandardPageSize,
    orientation: PageOrientation,
  ) => Promise<void>;
  scanAndInsertPage: (insertAfterPage: number, options: ScanOptions) => Promise<void>;
  insertScannedImageFromDialog: (insertAfterPage: number, dpi: number) => Promise<void>;
  cropActivePages: (
    spec: CropSpec,
    range: PageRangeFilter,
    updateMediaBox: boolean,
  ) => Promise<void>;
  resizeActivePages: (
    targetSize: StandardPageSize,
    orientation: PageOrientation,
    scaleContent: boolean,
    range: PageRangeFilter,
  ) => Promise<void>;
  applyBatesActive: (config: BatesConfig) => Promise<void>;
  removeBatesActive: () => Promise<void>;
  applyBatesToFiles: (
    inputPaths: string[],
    outputDir: string,
    config: BatesConfig,
  ) => Promise<BatesBatchReport | null>;

  // Faz 5 — ayarlayıcılar
  setAnnotTool: (tool: AnnotToolMode) => void;
  setAnnotColor: (rgb: [number, number, number]) => void;
  setAnnotInteriorColor: (rgb: [number, number, number] | null) => void;
  setAnnotOpacity: (opacity: number) => void;
  setAnnotBorderWidth: (width: number) => void;
  setAnnotAuthor: (author: string) => void;
  setSelectedAnnotId: (id: [number, number] | null) => void;
  setAnnotFilter: (patch: Partial<AnnotationFilter>) => void;
  resetAnnotFilter: () => void;
  setAnnotSortBy: (sortBy: AnnotationSortBy) => void;
  setPendingStampConfig: (patch: Partial<PendingStampConfig>) => void;
  openScaleCalibrationDialog: (segment?: [[number, number], [number, number]] | null) => void;
  closeScaleCalibrationDialog: () => void;
  setStampDialogOpen: (open: boolean) => void;
  setCompareModalOpen: (open: boolean) => void;
  setCommentSummaryDialogOpen: (open: boolean) => void;

  // Faz 5 — eşzamansız eylemler
  refreshAnnotationsAndAttachments: () => Promise<void>;
  refreshPageScale: () => Promise<void>;
  syncAfterAnnotMutation: (
    docId: string,
    summary: DocumentSummary,
    selectedAnnotId?: [number, number] | null,
  ) => Promise<void>;
  addTextMarkup: (req: TextMarkupRequest) => Promise<void>;
  addStickyNote: (req: StickyNoteRequest) => Promise<void>;
  replyToAnnotation: (
    pageNumber: number,
    parentAnnotId: [number, number],
    contents: string,
  ) => Promise<void>;
  addCallout: (req: CalloutRequest) => Promise<void>;
  addInkDrawing: (req: InkRequest) => Promise<void>;
  addShapeAnnotation: (req: ShapeRequest) => Promise<void>;
  updateAnnotation: (req: UpdateAnnotationRequest) => Promise<void>;
  deleteAnnotation: (pageNumber: number, annotId: [number, number]) => Promise<void>;
  setPageScaleActive: (
    calibration: PageScaleCalibration,
    applyToAllPages: boolean,
  ) => Promise<void>;
  addDistanceMeasurement: (
    pageNumber: number,
    p1: [number, number],
    p2: [number, number],
  ) => Promise<void>;
  addPerimeterMeasurement: (pageNumber: number, vertices: [number, number][]) => Promise<void>;
  addAreaMeasurement: (pageNumber: number, vertices: [number, number][]) => Promise<void>;
  placeConfiguredStamp: (
    pageNumber: number,
    rect: [number, number, number, number],
  ) => Promise<void>;
  addDocumentAttachmentFromDialog: (description?: string) => Promise<void>;
  addPageAttachmentAtPoint: (
    pageNumber: number,
    point: [number, number],
    description?: string,
  ) => Promise<void>;
  extractAttachmentFromDialog: (att: EmbeddedAttachmentInfo) => Promise<void>;
  deleteAttachmentItem: (att: EmbeddedAttachmentInfo) => Promise<void>;
  exportXfdfFromDialog: (useActiveFilter?: boolean) => Promise<void>;
  importXfdfFromDialog: (mode?: XfdfImportMode) => Promise<void>;
  exportCommentSummaryFromDialog: (
    format: CommentSummaryFormat,
    useActiveFilter: boolean,
    sortBy: AnnotationSortBy,
  ) => Promise<boolean>;

  // Faz 6 — dönüştürme ve OCR ayarlayıcıları & eylemleri
  openExportConvertDialog: (target: ConvertExportTarget) => void;
  closeExportConvertDialog: () => void;
  setFromFilesDialogOpen: (open: boolean) => void;
  setOcrDialogOpen: (open: boolean) => void;
  refreshConvertCapabilities: () => Promise<void>;
  exportActiveToDocx: (
    outputPath: string,
    options: DocxExportOptions,
  ) => Promise<ConversionReport | null>;
  exportActiveToXlsx: (
    outputPath: string,
    options: XlsxExportOptions,
  ) => Promise<ConversionReport | null>;
  exportActiveToPptx: (
    outputPath: string,
    options: PptxExportOptions,
  ) => Promise<ConversionReport | null>;
  exportActiveToHtml: (
    outputPath: string,
    options: HtmlExportOptions,
  ) => Promise<ConversionReport | null>;
  exportActiveToImages: (
    outputDir: string,
    filenamePrefix: string,
    options: ImageExportOptions,
  ) => Promise<ImageExportReport | null>;
  convertLocalFilesToPdf: (
    inputPaths: string[],
    options: ToPdfOptions,
    outputPath: string | null,
    openInTab: boolean,
  ) => Promise<ConvertToPdfOutcome | null>;
  runOcrOnActiveDocument: (options: OcrOptions) => Promise<OcrReport | null>;

  // Faz 7 — Optimizasyon, Düzleştirme, PDF/A, PDF/X ve Ön Kontrol
  optimizeDialogOpen: boolean;
  flattenDialogOpen: boolean;
  standardsDialogOpen: boolean;
  standardsDialogMode: 'pdfa' | 'pdfx';
  preflightDialogOpen: boolean;
  optimizeBusy: boolean;
  iccStatus: IccEnvironmentStatus | null;
  lastPreflightSummary: PreflightSummary | null;

  setOptimizeDialogOpen: (open: boolean) => void;
  setFlattenDialogOpen: (open: boolean) => void;
  openStandardsDialog: (mode: 'pdfa' | 'pdfx') => void;
  setStandardsDialogOpen: (open: boolean) => void;
  setPreflightDialogOpen: (open: boolean) => void;
  refreshIccStatus: () => Promise<void>;
  runOptimizeOnActiveDocument: (
    options: OptimizeOptions,
    saveOutputPath: string | null,
  ) => Promise<OptimizeRunOutcome | null>;
  runFlattenOnActiveDocument: (options: FlattenOptions) => Promise<FlattenReport | null>;
  runPreflightOnActiveDocument: (options: PreflightOptions) => Promise<PreflightSummary | null>;
  runPreflightAutofixOnActiveDocument: (
    profile: PreflightProfile,
  ) => Promise<StandardConversionReport | null>;
  runConvertPdfAOnActiveDocument: (
    options: PdfAConvertOptions,
    outputPath: string | null,
  ) => Promise<StandardConversionReport | null>;
  runConvertPdfXOnActiveDocument: (
    options: PdfXConvertOptions,
    outputPath: string | null,
  ) => Promise<StandardConversionReport | null>;
  exportPreflightReportHtml: (
    summary: PreflightSummary,
    outputPath: string,
  ) => Promise<boolean>;

  // Faz 8 Eylemleri
  setFormDesignerMode: (enabled: boolean) => void;
  setFormTool: (tool: FormToolMode) => void;
  setSelectedFormWidgetId: (id: [number, number] | null) => void;
  setFormAutoDetectDialogOpen: (open: boolean) => void;
  setFormCalcDialogOpen: (open: boolean) => void;
  openFormDataIoDialog: (mode: 'import' | 'export') => void;
  closeFormDataIoDialog: () => void;
  setFormAggregateDialogOpen: (open: boolean) => void;
  refreshFormFields: () => Promise<void>;
  detectFormFieldsOnPage: (pageNumber: number) => Promise<DetectedFieldCandidate[]>;
  applyDetectedFormFields: (candidates: DetectedFieldCandidate[]) => Promise<boolean>;
  createFormField: (req: CreateFormFieldRequest) => Promise<boolean>;
  updateFormField: (req: UpdateFormFieldRequest) => Promise<FormRecalcReport | null>;
  setFormFieldValue: (fieldName: string, value: string) => Promise<FormRecalcReport | null>;
  deleteFormField: (widgetId: [number, number]) => Promise<boolean>;
  clearFormValues: () => Promise<boolean>;
  recalculateForm: () => Promise<FormRecalcReport | null>;
  previewFormJs: (
    script: string,
    targetFieldName: string,
    initialValue: string,
  ) => Promise<JsPreviewResult | null>;
  exportFormData: (format: FormDataFormat, outputPath: string) => Promise<number | null>;
  importFormData: (
    inputPath: string,
    format: FormDataFormat | null,
  ) => Promise<FormImportReport | null>;
  aggregateFormsSpreadsheet: (
    inputPaths: string[],
    outputPath: string,
    options: FormAggregateOptions,
  ) => Promise<FormAggregationReport | null>;

  // Faz 9 Eylemleri
  setTtsBarOpen: (open: boolean) => void;
  loadTtsVoices: () => Promise<void>;
  setTtsSelectedVoiceId: (voiceId: string | null) => void;
  setTtsAutoLang: (enabled: boolean) => void;
  setTtsRate: (rate: number) => void;
  setTtsVolume: (volume: number) => void;
  setTtsScope: (scope: 'page' | 'document') => void;
  loadTtsSentences: (pageOverride?: number | null) => Promise<ReadingOrderSentence[]>;
  setTtsPlaybackState: (patch: {
    playing?: boolean;
    paused?: boolean;
    activeIndex?: number;
  }) => void;
  stopTtsPlayback: () => Promise<void>;
  setAccessibilityDialogOpen: (open: boolean) => void;
  setSelectedStructTagId: (id: [number, number] | null) => void;
  refreshStructureTree: () => Promise<void>;
  autoTagActiveDocument: (options: AutoTagOptions) => Promise<boolean>;
  updateStructureTag: (req: TagUpdateRequest) => Promise<boolean>;
  addStructureTag: (req: AddTagRequest) => Promise<boolean>;
  deleteStructureTag: (objectId: [number, number]) => Promise<boolean>;
  reorderStructureTag: (objectId: [number, number], delta: number) => Promise<boolean>;
  runAccessibilityCheck: () => Promise<AccessibilityReport | null>;
  runAccessibilityAutofix: (defaultLang?: string) => Promise<AccessibilityReport | null>;
  updateAccessibilityMeta: (
    lang: string,
    title: string | null,
    displayDocTitle: boolean,
    markPdfUaXmp: boolean,
  ) => Promise<AccessibilityReport | null>;
  exportAccessibilityReportHtml: (
    report: AccessibilityReport,
    outputPath: string,
  ) => Promise<boolean>;
}

export const useWorkspaceStore = create<WorkspaceState>((set, get) => ({
  tabs: {},
  tabOrder: [],
  activeDocId: null,
  activeRibbonTab: 'view',
  activeSidebar: 'bookmarks',
  splitView: 'none',
  readingMode: false,
  reflowMode: false,
  reflowTheme: 'light',
  reflowFontSize: 16,
  zoomPercent: 100,
  renderBackend: 'Hayro',
  metadataDialogOpen: false,
  searchQuery: '',
  searchOptions: {
    case_sensitive: false,
    whole_word: false,
    use_regex: false,
    turkish_locale: true,
  },
  docSearchHits: [],
  activeHitIndex: -1,
  indexedFolder: null,
  indexStats: { file_count: 0, page_count: 0 },
  indexing: false,
  searchHits: [],
  toast: null,

  availableFonts: ['Liberation Sans', 'Liberation Serif', 'Liberation Mono'],
  editTool: 'none',
  activeShapeKind: 'Rectangle',
  editableModel: null,
  selectedNodeIds: [],
  activeEditParagraphId: null,
  pendingFlowFrames: [],
  pendingHyperlinkRect: null,
  headerFooterDialogOpen: false,
  watermarkDialogOpen: false,
  watermarkDialogTab: 'watermark',
  hyperlinkDialogOpen: false,
  multimediaViewerTarget: null,

  mergeDialogOpen: false,
  splitDialogOpen: false,
  organizerModalOpen: false,
  replacePagesDialogOpen: false,
  replaceDefaultPage: null,
  insertBlankDialogOpen: false,
  scanDialogOpen: false,
  cropResizeDialogOpen: false,
  cropResizeTab: 'crop',
  batesDialogOpen: false,

  annotTool: 'none',
  annotColor: [0.99, 0.85, 0.2],
  annotInteriorColor: null,
  annotOpacity: 0.85,
  annotBorderWidth: 2,
  annotAuthor: TR.annot.defaultAuthor,
  allAnnotations: [],
  attachments: [],
  pageScale: {
    scale_label: '1:1 (Gerçek Boyut)',
    unit: 'Mm',
    units_per_pt: 25.4 / 72,
    precision: 2,
  },
  selectedAnnotId: null,
  annotFilter: {
    kinds: null,
    authors: null,
    states: null,
    query: '',
    page_number: null,
  },
  annotSortBy: 'Page',
  pendingStampConfig: {
    mode: 'dynamic',
    preset: 'Approved',
    titleOverride: '',
    reviewerName: '',
    includeDatetime: true,
    colorRgb: [0.07, 0.49, 0.24],
    opacity: 0.9,
    angleDeg: -12,
    widthPt: 170,
    heightPt: 54,
    imagePath: null,
  },
  scaleCalibrationDialogOpen: false,
  calibrationSegment: null,
  stampDialogOpen: false,
  compareModalOpen: false,
  commentSummaryDialogOpen: false,

  exportConvertDialogOpen: false,
  exportConvertTarget: 'docx',
  fromFilesDialogOpen: false,
  ocrDialogOpen: false,
  convertBusy: false,
  ocrStatus: null,
  localOfficeCaps: null,
  optimizeDialogOpen: false,
  flattenDialogOpen: false,
  standardsDialogOpen: false,
  standardsDialogMode: 'pdfa',
  preflightDialogOpen: false,
  optimizeBusy: false,
  iccStatus: null,
  lastPreflightSummary: null,

  formDesignerMode: false,
  activeFormTool: 'none',
  formFields: [],
  formValidations: [],
  selectedFormWidgetId: null,
  detectedFormCandidates: [],
  formBusy: false,
  formAutoDetectDialogOpen: false,
  formCalcDialogOpen: false,
  formDataIoDialogOpen: false,
  formDataIoMode: 'import',
  formAggregateDialogOpen: false,

  ttsBarOpen: false,
  ttsVoices: [],
  ttsSelectedVoiceId: null,
  ttsAutoLang: true,
  ttsRate: 1.0,
  ttsVolume: 100,
  ttsScope: 'page',
  ttsSentences: [],
  ttsActiveIndex: -1,
  ttsPlaying: false,
  ttsPaused: false,
  accessibilityDialogOpen: false,
  accessibilityBusy: false,
  structureTree: [],
  selectedStructTagId: null,
  lastAccessibilityReport: null,

  setRibbonTab: (tab) => set({ activeRibbonTab: tab }),
  setSidebar: (tab) =>
    set((s) => ({
      activeSidebar: s.activeSidebar === tab && tab !== 'none' ? 'none' : tab,
    })),
  setSplitView: (mode) => set({ splitView: mode }),
  toggleReadingMode: () => set((s) => ({ readingMode: !s.readingMode })),
  setReadingMode: (enabled) => set({ readingMode: enabled }),
  toggleReflowMode: () => set((s) => ({ reflowMode: !s.reflowMode })),
  setReflowTheme: (theme) => set({ reflowTheme: theme }),
  setReflowFontSize: (size) =>
    set({ reflowFontSize: Math.max(12, Math.min(32, Math.round(size))) }),
  setZoomPercent: (zoom) =>
    set({ zoomPercent: Math.max(25, Math.min(400, Math.round(zoom))) }),

  setPrimaryPage: (page) => {
    set((s) => {
      const id = s.activeDocId;
      if (!id || !s.tabs[id]) return s;
      const maxP = Math.max(1, s.tabs[id].summary.page_count);
      const clamped = Math.max(1, Math.min(maxP, page));
      return {
        selectedNodeIds: [],
        activeEditParagraphId: null,
        selectedAnnotId: null,
        tabs: {
          ...s.tabs,
          [id]: { ...s.tabs[id], primaryPage: clamped },
        },
      };
    });
    void get().refreshEditableModel();
    void get().refreshPageScale();
  },

  setSecondaryPage: (page) =>
    set((s) => {
      const id = s.activeDocId;
      if (!id || !s.tabs[id]) return s;
      const maxP = Math.max(1, s.tabs[id].summary.page_count);
      const clamped = Math.max(1, Math.min(maxP, page));
      return {
        tabs: {
          ...s.tabs,
          [id]: { ...s.tabs[id], secondaryPage: clamped },
        },
      };
    }),

  setActiveDoc: (docId) => {
    set((s) =>
      s.tabs[docId]
        ? {
            activeDocId: docId,
            docSearchHits: [],
            activeHitIndex: -1,
            selectedNodeIds: [],
            activeEditParagraphId: null,
            editableModel: null,
            selectedAnnotId: null,
            selectedFormWidgetId: null,
            detectedFormCandidates: [],
            formValidations: [],
            selectedStructTagId: null,
            lastAccessibilityReport: null,
            ttsSentences: [],
            ttsActiveIndex: -1,
            ttsPlaying: false,
            ttsPaused: false,
          }
        : s,
    );
    void get().stopTtsPlayback();
    void get().refreshEditableModel();
    void get().refreshAnnotationsAndAttachments();
    void get().refreshPageScale();
    void get().refreshFormFields();
    void get().refreshStructureTree();
  },

  setMetadataDialogOpen: (open) => set({ metadataDialogOpen: open }),
  setSearchQuery: (q) => set({ searchQuery: q }),
  setSearchOptions: (opts) =>
    set((s) => ({ searchOptions: { ...s.searchOptions, ...opts } })),

  setDocSearchHits: (hits, activeIndex) => {
    const idx =
      hits.length === 0
        ? -1
        : Math.max(0, Math.min(hits.length - 1, activeIndex ?? 0));
    set({ docSearchHits: hits, activeHitIndex: idx });
    if (idx >= 0) {
      get().setPrimaryPage(hits[idx].page_number);
    }
  },

  selectSearchHit: (index) => {
    const hits = get().docSearchHits;
    if (hits.length === 0) return;
    const clamped = ((index % hits.length) + hits.length) % hits.length;
    set({ activeHitIndex: clamped });
    get().setPrimaryPage(hits[clamped].page_number);
  },

  nextSearchHit: () => {
    const { docSearchHits, activeHitIndex } = get();
    if (docSearchHits.length === 0) return;
    get().selectSearchHit(activeHitIndex + 1);
  },

  prevSearchHit: () => {
    const { docSearchHits, activeHitIndex } = get();
    if (docSearchHits.length === 0) return;
    get().selectSearchHit(activeHitIndex <= 0 ? docSearchHits.length - 1 : activeHitIndex - 1);
  },

  showToast: (kind, text) =>
    set({
      toast: { id: `${Date.now()}`, kind, text },
    }),
  clearToast: () => set({ toast: null }),

  setEditTool: (tool) =>
    set((s) => {
      const next = s.editTool === tool ? 'none' : tool;
      return {
        editTool: next,
        annotTool: next !== 'none' ? 'none' : s.annotTool,
        formDesignerMode: next !== 'none' ? false : s.formDesignerMode,
        activeFormTool: next !== 'none' ? 'none' : s.activeFormTool,
        selectedNodeIds: [],
        activeEditParagraphId: null,
        selectedAnnotId: null,
        selectedFormWidgetId: next !== 'none' ? null : s.selectedFormWidgetId,
      };
    }),
  setActiveShapeKind: (kind) => set({ activeShapeKind: kind }),
  setSelectedNodeIds: (ids) => set({ selectedNodeIds: ids }),
  toggleSelectedNodeId: (id, additive) =>
    set((s) => {
      if (!additive) {
        return { selectedNodeIds: [id] };
      }
      return s.selectedNodeIds.includes(id)
        ? { selectedNodeIds: s.selectedNodeIds.filter((item) => item !== id) }
        : { selectedNodeIds: [...s.selectedNodeIds, id] };
    }),
  setActiveEditParagraphId: (blockId) => set({ activeEditParagraphId: blockId }),
  addPendingFlowFrame: (frame) =>
    set((s) => ({ pendingFlowFrames: [...s.pendingFlowFrames, frame] })),
  clearPendingFlowFrames: () => set({ pendingFlowFrames: [] }),
  setHeaderFooterDialogOpen: (open) => set({ headerFooterDialogOpen: open }),
  openWatermarkDialog: (tab) =>
    set({ watermarkDialogOpen: true, watermarkDialogTab: tab }),
  closeWatermarkDialog: () => set({ watermarkDialogOpen: false }),
  openHyperlinkDialog: (rect = null) =>
    set({ hyperlinkDialogOpen: true, pendingHyperlinkRect: rect }),
  closeHyperlinkDialog: () =>
    set({ hyperlinkDialogOpen: false, pendingHyperlinkRect: null }),
  setMultimediaViewerTarget: (media) => set({ multimediaViewerTarget: media }),

  setMergeDialogOpen: (open) => set({ mergeDialogOpen: open }),
  setSplitDialogOpen: (open) => set({ splitDialogOpen: open }),
  setOrganizerModalOpen: (open) => set({ organizerModalOpen: open }),
  openReplacePagesDialog: (defaultPage = null) =>
    set({ replacePagesDialogOpen: true, replaceDefaultPage: defaultPage }),
  closeReplacePagesDialog: () =>
    set({ replacePagesDialogOpen: false, replaceDefaultPage: null }),
  setInsertBlankDialogOpen: (open) => set({ insertBlankDialogOpen: open }),
  setScanDialogOpen: (open) => set({ scanDialogOpen: open }),
  openCropResizeDialog: (tab = 'crop') =>
    set({ cropResizeDialogOpen: true, cropResizeTab: tab }),
  closeCropResizeDialog: () => set({ cropResizeDialogOpen: false }),
  setBatesDialogOpen: (open) => set({ batesDialogOpen: open }),

  setAnnotTool: (tool) =>
    set((s) => {
      const next = s.annotTool === tool ? 'none' : tool;
      return {
        annotTool: next,
        editTool: next !== 'none' ? 'none' : s.editTool,
        formDesignerMode: next !== 'none' ? false : s.formDesignerMode,
        activeFormTool: next !== 'none' ? 'none' : s.activeFormTool,
        selectedAnnotId: null,
        selectedNodeIds: [],
        activeEditParagraphId: null,
        selectedFormWidgetId: next !== 'none' ? null : s.selectedFormWidgetId,
      };
    }),
  setAnnotColor: (rgb) => set({ annotColor: rgb }),
  setAnnotInteriorColor: (rgb) => set({ annotInteriorColor: rgb }),
  setAnnotOpacity: (opacity) =>
    set({ annotOpacity: Math.max(0.05, Math.min(1, opacity)) }),
  setAnnotBorderWidth: (width) =>
    set({ annotBorderWidth: Math.max(0.5, Math.min(20, width)) }),
  setAnnotAuthor: (author) => set({ annotAuthor: author }),
  setSelectedAnnotId: (id) => set({ selectedAnnotId: id }),
  setAnnotFilter: (patch) =>
    set((s) => ({ annotFilter: { ...s.annotFilter, ...patch } })),
  resetAnnotFilter: () =>
    set({
      annotFilter: {
        kinds: null,
        authors: null,
        states: null,
        query: '',
        page_number: null,
      },
    }),
  setAnnotSortBy: (sortBy) => set({ annotSortBy: sortBy }),
  setPendingStampConfig: (patch) =>
    set((s) => ({ pendingStampConfig: { ...s.pendingStampConfig, ...patch } })),
  openScaleCalibrationDialog: (segment = null) =>
    set({ scaleCalibrationDialogOpen: true, calibrationSegment: segment }),
  closeScaleCalibrationDialog: () =>
    set({ scaleCalibrationDialogOpen: false, calibrationSegment: null }),
  setStampDialogOpen: (open) => set({ stampDialogOpen: open }),
  setCompareModalOpen: (open) => set({ compareModalOpen: open }),
  setCommentSummaryDialogOpen: (open) => set({ commentSummaryDialogOpen: open }),

  openExportConvertDialog: (target) =>
    set({ exportConvertDialogOpen: true, exportConvertTarget: target }),
  closeExportConvertDialog: () => set({ exportConvertDialogOpen: false }),
  setFromFilesDialogOpen: (open) => set({ fromFilesDialogOpen: open }),
  setOcrDialogOpen: (open) => set({ ocrDialogOpen: open }),

  upsertTabFromSummary: (summary, bookmarks, layers) =>
    set((s) => {
      const existing = s.tabs[summary.id];
      const nextOrder = s.tabOrder.includes(summary.id)
        ? s.tabOrder
        : [...s.tabOrder, summary.id];
      const pageCount = Math.max(1, summary.page_count);
      return {
        tabOrder: nextOrder,
        activeDocId: summary.id,
        tabs: {
          ...s.tabs,
          [summary.id]: {
            summary,
            bookmarks: bookmarks ?? existing?.bookmarks ?? [],
            layers: layers ?? existing?.layers ?? [],
            primaryPage: Math.min(existing?.primaryPage ?? 1, pageCount),
            secondaryPage: Math.min(
              existing?.secondaryPage ?? Math.min(2, pageCount),
              pageCount,
            ),
          },
        },
      };
    }),

  closeTabLocal: (docId) =>
    set((s) => {
      const nextTabs = { ...s.tabs };
      delete nextTabs[docId];
      const nextOrder = s.tabOrder.filter((id) => id !== docId);
      const nextActive =
        s.activeDocId === docId
          ? nextOrder[nextOrder.length - 1] ?? null
          : s.activeDocId;
      const isClosingActive = s.activeDocId === docId;
      return {
        tabs: nextTabs,
        tabOrder: nextOrder,
        activeDocId: nextActive,
        docSearchHits: isClosingActive ? [] : s.docSearchHits,
        activeHitIndex: isClosingActive ? -1 : s.activeHitIndex,
        editableModel: isClosingActive ? null : s.editableModel,
        selectedNodeIds: isClosingActive ? [] : s.selectedNodeIds,
        activeEditParagraphId: isClosingActive ? null : s.activeEditParagraphId,
        pendingFlowFrames: isClosingActive ? [] : s.pendingFlowFrames,
        allAnnotations: isClosingActive ? [] : s.allAnnotations,
        attachments: isClosingActive ? [] : s.attachments,
        selectedAnnotId: isClosingActive ? null : s.selectedAnnotId,
        formFields: isClosingActive ? [] : s.formFields,
        formValidations: isClosingActive ? [] : s.formValidations,
        selectedFormWidgetId: isClosingActive ? null : s.selectedFormWidgetId,
        detectedFormCandidates: isClosingActive ? [] : s.detectedFormCandidates,
        structureTree: isClosingActive ? [] : s.structureTree,
        selectedStructTagId: isClosingActive ? null : s.selectedStructTagId,
        lastAccessibilityReport: isClosingActive ? null : s.lastAccessibilityReport,
        ttsSentences: isClosingActive ? [] : s.ttsSentences,
        ttsActiveIndex: isClosingActive ? -1 : s.ttsActiveIndex,
        ttsPlaying: isClosingActive ? false : s.ttsPlaying,
        ttsPaused: isClosingActive ? false : s.ttsPaused,
      };
    }),

  initBackendInfo: async () => {
    if (!isTauriRuntime()) return;
    try {
      const [backend, stats, fonts] = await Promise.all([
        pdfApi.getRenderBackend(),
        pdfApi.getFolderIndexStats(),
        pdfApi.listAvailableFonts(),
      ]);
      set({
        renderBackend: backend,
        indexStats: stats,
        availableFonts:
          fonts.length > 0
            ? fonts
            : ['Liberation Sans', 'Liberation Serif', 'Liberation Mono'],
      });
    } catch {
      // Başlangıçta yoksay
    }
  },

  createBlankDocument: async () => {
    if (!isTauriRuntime()) {
      const id = `local-${Date.now()}`;
      const summary: DocumentSummary = {
        id,
        path: null,
        display_name: TR.tabs.unnamedDoc,
        page_count: 1,
        dirty: false,
        revision: 0,
        can_undo: false,
        can_redo: false,
        undo_label: null,
        redo_label: null,
        pages: [
          {
            page_number: 1,
            media_box: [0, 0, 595.28, 841.89],
            crop_box: [0, 0, 595.28, 841.89],
            trim_box: null,
            bleed_box: null,
            rotation: 0,
            width_pt: 595.28,
            height_pt: 841.89,
          },
        ],
        metadata: {
          title: 'Adsız Belge',
          author: '',
          subject: '',
          keywords: '',
          creator: 'OdakPDF',
          producer: 'OdakPDF Yerel PDF Motoru',
          creation_date: '',
          mod_date: '',
        },
      };
      get().upsertTabFromSummary(summary, [], []);
      return;
    }

    try {
      const summary = await pdfApi.createBlankDocument();
      const [bookmarks, layers] = await Promise.all([
        pdfApi.getBookmarks(summary.id),
        pdfApi.getOcgLayers(summary.id),
      ]);
      get().upsertTabFromSummary(summary, bookmarks, layers);
      void get().refreshAnnotationsAndAttachments();
      void get().refreshPageScale();
      void get().refreshFormFields();
    } catch (err) {
      get().showToast('error', `${TR.errors.unexpected} ${String(err)}`);
    }
  },

  openDocumentFromDialog: async () => {
    if (!isTauriRuntime()) {
      get().showToast('info', TR.app.desktopOnlyNotice);
      return;
    }
    try {
      const path = await pickOpenPdfPath();
      if (!path) return;
      await get().openDocumentAtPage(path, 1);
    } catch (err) {
      get().showToast('error', `${TR.errors.openFailed} ${String(err)}`);
    }
  },

  openDocumentAtPage: async (path, pageNumber) => {
    if (!isTauriRuntime()) return;
    try {
      const existing = Object.values(get().tabs).find((t) => t.summary.path === path);
      if (existing) {
        get().setActiveDoc(existing.summary.id);
        get().setPrimaryPage(pageNumber);
        return;
      }
      const summary = await pdfApi.openDocument(path);
      const [bookmarks, layers] = await Promise.all([
        pdfApi.getBookmarks(summary.id),
        pdfApi.getOcgLayers(summary.id),
      ]);
      get().upsertTabFromSummary(summary, bookmarks, layers);
      get().setPrimaryPage(pageNumber);
      void get().refreshAnnotationsAndAttachments();
      void get().refreshFormFields();
    } catch (err) {
      get().showToast('error', `${TR.errors.openFailed} ${String(err)}`);
    }
  },

  saveActiveDocument: async () => {
    const id = get().activeDocId;
    if (!id) return;
    const tab = get().tabs[id];
    if (!tab) return;
    if (!tab.summary.path) {
      await get().saveActiveDocumentAs();
      return;
    }
    if (!isTauriRuntime()) return;
    try {
      await pdfApi.saveDocument(id);
      const refreshed = await pdfApi.getDocumentSummary(id);
      get().upsertTabFromSummary(refreshed);
      get().showToast('success', TR.app.savedSuccess);
    } catch (err) {
      get().showToast('error', `${TR.errors.saveFailed} ${String(err)}`);
    }
  },

  saveActiveDocumentAs: async () => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    const tab = get().tabs[id];
    try {
      const target = await pickSavePdfPath(tab?.summary.display_name);
      if (!target) return;
      await pdfApi.saveDocumentAs(id, target);
      const refreshed = await pdfApi.getDocumentSummary(id);
      get().upsertTabFromSummary(refreshed);
      get().showToast('success', TR.app.savedSuccess);
    } catch (err) {
      get().showToast('error', `${TR.errors.saveFailed} ${String(err)}`);
    }
  },

  closeDocument: async (docId) => {
    const closingActive = get().activeDocId === docId;
    if (closingActive) {
      await get().stopTtsPlayback();
    }
    if (isTauriRuntime()) {
      try {
        await pdfApi.closeDocument(docId);
      } catch {
        // Kapatmada oturum zaten yoksa yerel sekmeyi temizle
      }
    }
    get().closeTabLocal(docId);
  },

  undoActive: async () => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const outcome = await pdfApi.undoDocument(id);
      const [bookmarks, layers] = await Promise.all([
        pdfApi.getBookmarks(id),
        pdfApi.getOcgLayers(id),
      ]);
      set({ selectedNodeIds: [], activeEditParagraphId: null, selectedAnnotId: null });
      get().upsertTabFromSummary(outcome.summary, bookmarks, layers);
      await Promise.all([
        get().refreshEditableModel(),
        get().refreshAnnotationsAndAttachments(),
        get().refreshPageScale(),
        get().refreshFormFields(),
        get().refreshStructureTree(),
      ]);
      get().showToast('info', `Geri alındı: ${outcome.action_label}`);
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  redoActive: async () => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const outcome = await pdfApi.redoDocument(id);
      const [bookmarks, layers] = await Promise.all([
        pdfApi.getBookmarks(id),
        pdfApi.getOcgLayers(id),
      ]);
      set({ selectedNodeIds: [], activeEditParagraphId: null, selectedAnnotId: null });
      get().upsertTabFromSummary(outcome.summary, bookmarks, layers);
      await Promise.all([
        get().refreshEditableModel(),
        get().refreshAnnotationsAndAttachments(),
        get().refreshPageScale(),
        get().refreshFormFields(),
        get().refreshStructureTree(),
      ]);
      get().showToast('info', `Yinelendi: ${outcome.action_label}`);
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  updateActiveMetadata: async (meta) => {
    const id = get().activeDocId;
    if (!id) return;
    if (!isTauriRuntime()) {
      const tab = get().tabs[id];
      if (!tab) return;
      get().upsertTabFromSummary({
        ...tab.summary,
        dirty: true,
        metadata: meta,
      });
      set({ metadataDialogOpen: false });
      return;
    }
    try {
      const summary = await pdfApi.setMetadata(id, meta);
      get().upsertTabFromSummary(summary);
      set({ metadataDialogOpen: false });
      get().showToast('success', 'Belge özellikleri güncellendi.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  saveActiveBookmarks: async (bookmarks) => {
    const id = get().activeDocId;
    if (!id) return;
    if (!isTauriRuntime()) {
      const tab = get().tabs[id];
      if (!tab) return;
      get().upsertTabFromSummary({ ...tab.summary, dirty: true }, bookmarks);
      return;
    }
    try {
      const summary = await pdfApi.saveBookmarks(id, bookmarks);
      const reloaded = await pdfApi.getBookmarks(id);
      get().upsertTabFromSummary(summary, reloaded);
      get().showToast('success', 'Yer imleri güncellendi.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  createLayer: async (name, visible) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const res = await pdfApi.createOcgLayer(id, name, visible);
      get().upsertTabFromSummary(res.summary, undefined, res.layers);
      get().showToast('success', `'${name}' katmanı oluşturuldu.`);
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  toggleLayerVisibility: async (objectId, visible) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const res = await pdfApi.setOcgVisibility(id, objectId, visible);
      get().upsertTabFromSummary(res.summary, undefined, res.layers);
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  toggleLayerLocked: async (objectId, locked) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const res = await pdfApi.setOcgLocked(id, objectId, locked);
      get().upsertTabFromSummary(res.summary, undefined, res.layers);
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  mergeLayers: async (sourceIds, targetId) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const res = await pdfApi.mergeOcgLayers(id, sourceIds, targetId);
      get().upsertTabFromSummary(res.summary, undefined, res.layers);
      get().showToast('success', 'Seçili katmanlar birleştirildi.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  runDocSearch: async () => {
    const { activeDocId, searchQuery, searchOptions } = get();
    if (!activeDocId || !searchQuery.trim() || !isTauriRuntime()) {
      set({ docSearchHits: [], activeHitIndex: -1 });
      return;
    }
    try {
      const hits = await pdfApi.searchCurrentDocument(
        activeDocId,
        searchQuery,
        searchOptions,
      );
      get().setDocSearchHits(hits, 0);
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  pickAndIndexFolder: async () => {
    if (!isTauriRuntime()) return;
    try {
      const folder = await pickFolderPath();
      if (!folder) return;
      set({ indexing: true, indexedFolder: folder });
      const report = await pdfApi.indexFolder(folder);
      const stats = await pdfApi.getFolderIndexStats();
      set({ indexing: false, indexStats: stats });
      get().showToast(
        'success',
        `Dizinlendi: ${report.indexed_files} yeni/güncel, ${report.skipped_unchanged} değişmeyen PDF (${report.total_pages} sayfa).`,
      );
    } catch (err) {
      set({ indexing: false });
      get().showToast('error', String(err));
    }
  },

  runFolderSearch: async () => {
    const { searchQuery, searchOptions } = get();
    if (!searchQuery.trim() || !isTauriRuntime()) return;
    try {
      const hits = await pdfApi.searchFolderIndex(searchQuery, searchOptions, 100);
      set({ searchHits: hits });
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  refreshEditableModel: async (pageNumber) => {
    const { activeDocId, tabs } = get();
    if (!activeDocId || !isTauriRuntime()) return;
    const tab = tabs[activeDocId];
    if (!tab) return;
    const targetPage = pageNumber ?? tab.primaryPage;
    try {
      const model = await pdfApi.inspectPageEditable(activeDocId, targetPage);
      const current = get();
      if (
        current.activeDocId === activeDocId &&
        current.tabs[activeDocId]?.primaryPage === targetPage
      ) {
        set({ editableModel: model });
      }
    } catch {
      // İlk yüklemede sayfa çözümlenemezse sessiz geç
    }
  },

  commitParagraphEdit: async (pageNumber, blockId, newText, style) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const res = await pdfApi.editParagraph(id, pageNumber, blockId, newText, style);
      set({ activeEditParagraphId: null, editableModel: res.model });
      get().upsertTabFromSummary(res.summary);
      get().showToast('success', 'Paragraf içeriği gerçek PDF akışında güncellendi.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  addTextBlock: async (pageNumber, rect, text, style) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const res = await pdfApi.addTextBlock(id, pageNumber, rect, text, style);
      const newest = res.model.paragraphs[res.model.paragraphs.length - 1];
      set({
        editableModel: res.model,
        editTool: 'editText',
        activeEditParagraphId: newest?.block_id ?? null,
      });
      get().upsertTabFromSummary(res.summary);
      get().showToast('success', 'Yeni Türkçe metin bloğu sayfaya eklendi.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  joinSelectedBlocks: async () => {
    const { activeDocId, tabs, selectedNodeIds, editableModel } = get();
    if (!activeDocId || !isTauriRuntime()) return;
    const tab = tabs[activeDocId];
    if (!tab) return;
    const paragraphIds = new Set((editableModel?.paragraphs ?? []).map((p) => p.block_id));
    const chosen = selectedNodeIds.filter((nid) => paragraphIds.has(nid));
    if (chosen.length < 2) {
      get().showToast('info', 'Birleştirmek için Shift+Tıklama ile en az iki paragraf seçin.');
      return;
    }
    try {
      const res = await pdfApi.joinTextBlocks(activeDocId, tab.primaryPage, chosen);
      set({ selectedNodeIds: [], editableModel: res.model });
      get().upsertTabFromSummary(res.summary);
      get().showToast('success', 'Seçili metin blokları okuma sırasına göre birleştirildi.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  createFlowChain: async (frames, initialText, style) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const res = await pdfApi.linkTextBlocks(id, frames, initialText, style);
      set({ pendingFlowFrames: [] });
      get().upsertTabFromSummary(res.summary);
      await get().refreshEditableModel();
      get().showToast('success', 'Bağlı metin akış zinciri oluşturuldu.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  editFlowChain: async (chainId, newText, style) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const res = await pdfApi.editFlowChain(id, chainId, newText, style);
      get().upsertTabFromSummary(res.summary);
      await get().refreshEditableModel();
      get().showToast('success', 'Bağlı metin akışı tüm çerçevelere yeniden dağıtıldı.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  unlinkFlowChain: async (chainId) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const summary = await pdfApi.unlinkTextBlocks(id, chainId);
      get().upsertTabFromSummary(summary);
      await get().refreshEditableModel();
      get().showToast('info', 'Metin akış zinciri bağlantısı kaldırıldı.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  insertImageFromDialog: async (pageNumber, rect) => {
    const { activeDocId, tabs } = get();
    if (!activeDocId || !isTauriRuntime()) return;
    const tab = tabs[activeDocId];
    if (!tab) return;
    const targetPage = pageNumber ?? tab.primaryPage;
    try {
      const imagePath = await pickImagePath();
      if (!imagePath) return;
      const geom = tab.summary.pages[targetPage - 1];
      const targetRect: [number, number, number, number] = rect ?? [
        (geom?.crop_box[0] ?? 0) + 90,
        (geom?.crop_box[1] ?? 0) + 340,
        Math.min((geom?.crop_box[2] ?? 595) - 60, (geom?.crop_box[0] ?? 0) + 350),
        Math.min((geom?.crop_box[3] ?? 842) - 60, (geom?.crop_box[1] ?? 0) + 560),
      ];
      const res = await pdfApi.insertImageFromFile(
        activeDocId,
        targetPage,
        imagePath,
        targetRect,
      );
      const newestImg = res.model.images[res.model.images.length - 1];
      set({
        editableModel: res.model,
        editTool: 'editObjects',
        selectedNodeIds: newestImg ? [newestImg.node_id] : [],
      });
      get().upsertTabFromSummary(res.summary);
      get().showToast('success', 'Görsel sayfaya yerleştirildi.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  transformImage: async (pageNumber, nodeId, newRect, rotationDeg) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const res = await pdfApi.transformImage(id, pageNumber, nodeId, newRect, rotationDeg);
      set({ editableModel: res.model });
      get().upsertTabFromSummary(res.summary);
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  cropImage: async (pageNumber, nodeId, cropUv) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const res = await pdfApi.cropImage(id, pageNumber, nodeId, cropUv);
      set({ editableModel: res.model });
      get().upsertTabFromSummary(res.summary);
      get().showToast('success', 'Görsel kırpıldı.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  replaceImageFromDialog: async (pageNumber, nodeId) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const imagePath = await pickImagePath();
      if (!imagePath) return;
      const res = await pdfApi.replaceImageFromFile(id, pageNumber, nodeId, imagePath);
      set({ editableModel: res.model });
      get().upsertTabFromSummary(res.summary);
      get().showToast('success', 'Görsel yeni görselle değiştirildi.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  insertVectorShape: async (pageNumber, spec) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const res = await pdfApi.insertVectorShape(id, pageNumber, spec);
      const newestPath = res.model.paths[res.model.paths.length - 1];
      set({
        editableModel: res.model,
        selectedNodeIds: newestPath ? [newestPath.node_id] : [],
      });
      get().upsertTabFromSummary(res.summary);
      get().showToast('success', 'Vektör şekil sayfaya çizildi.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  transformPath: async (pageNumber, nodeId, dx, dy, scaleX, scaleY, rotationDeg) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const res = await pdfApi.transformPath(
        id,
        pageNumber,
        nodeId,
        dx,
        dy,
        scaleX,
        scaleY,
        rotationDeg,
      );
      set({ editableModel: res.model });
      get().upsertTabFromSummary(res.summary);
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  deleteSelectedObjects: async () => {
    const { activeDocId, tabs, selectedNodeIds, editableModel } = get();
    if (!activeDocId || !isTauriRuntime() || selectedNodeIds.length === 0) return;
    const tab = tabs[activeDocId];
    if (!tab) return;
    try {
      const opStartMap = new Map<string, number>();
      if (editableModel && editableModel.page_number === tab.primaryPage) {
        for (const p of editableModel.paragraphs) opStartMap.set(p.block_id, p.op_start);
        for (const i of editableModel.images) opStartMap.set(i.node_id, i.op_start);
        for (const pt of editableModel.paths) opStartMap.set(pt.node_id, pt.op_start);
      }
      const ordered = [...selectedNodeIds].sort(
        (a, b) => (opStartMap.get(b) ?? -1) - (opStartMap.get(a) ?? -1),
      );
      let latest = null;
      for (const nid of ordered) {
        latest = await pdfApi.deletePageObject(activeDocId, tab.primaryPage, nid);
      }
      if (latest) {
        set({ selectedNodeIds: [], activeEditParagraphId: null, editableModel: latest.model });
        get().upsertTabFromSummary(latest.summary);
        get().showToast('info', 'Seçili sayfa nesneleri silindi.');
      }
    } catch (err) {
      get().showToast('error', String(err));
      await get().refreshEditableModel();
    }
  },

  alignSelectedObjects: async (alignment) => {
    const { activeDocId, tabs, selectedNodeIds } = get();
    if (!activeDocId || !isTauriRuntime() || selectedNodeIds.length < 2) return;
    const tab = tabs[activeDocId];
    if (!tab) return;
    try {
      const res = await pdfApi.alignPageObjects(
        activeDocId,
        tab.primaryPage,
        selectedNodeIds,
        alignment,
      );
      set({ editableModel: res.model });
      get().upsertTabFromSummary(res.summary);
      get().showToast('success', 'Seçili nesneler hizalandı.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  applyHeadersFooters: async (config) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const summary = await pdfApi.applyHeadersFooters(id, config);
      set({ headerFooterDialogOpen: false });
      get().upsertTabFromSummary(summary);
      await get().refreshEditableModel();
      get().showToast('success', 'Üstbilgi, altbilgi ve sayfa numaraları uygulandı.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  removeHeadersFooters: async () => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const summary = await pdfApi.removeHeadersFooters(id);
      set({ headerFooterDialogOpen: false });
      get().upsertTabFromSummary(summary);
      await get().refreshEditableModel();
      get().showToast('info', 'Üstbilgi ve altbilgiler kaldırıldı.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  applyWatermark: async (request) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const summary = await pdfApi.applyWatermark(id, request);
      set({ watermarkDialogOpen: false });
      get().upsertTabFromSummary(summary);
      await get().refreshEditableModel();
      get().showToast('success', 'Filigran sayfalara uygulandı.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  removeWatermarks: async () => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const summary = await pdfApi.removeWatermarks(id);
      set({ watermarkDialogOpen: false });
      get().upsertTabFromSummary(summary);
      await get().refreshEditableModel();
      get().showToast('info', 'Filigranlar kaldırıldı.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  applyBackground: async (request) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const summary = await pdfApi.applyBackground(id, request);
      set({ watermarkDialogOpen: false });
      get().upsertTabFromSummary(summary);
      await get().refreshEditableModel();
      get().showToast('success', 'Sayfa arka planı uygulandı.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  removeBackgrounds: async () => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const summary = await pdfApi.removeBackgrounds(id);
      set({ watermarkDialogOpen: false });
      get().upsertTabFromSummary(summary);
      await get().refreshEditableModel();
      get().showToast('info', 'Sayfa arka planları kaldırıldı.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  addHyperlink: async (pageNumber, rect, target, borderRgb) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const res = await pdfApi.addHyperlink(id, pageNumber, rect, target, borderRgb);
      set({ hyperlinkDialogOpen: false, pendingHyperlinkRect: null });
      get().upsertTabFromSummary(res.summary);
      await get().refreshEditableModel();
      get().showToast('success', 'Tıklanabilir köprü eklendi.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  deleteHyperlink: async (pageNumber, annotId) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const summary = await pdfApi.deleteHyperlink(id, pageNumber, annotId);
      get().upsertTabFromSummary(summary);
      await get().refreshEditableModel();
      get().showToast('info', 'Köprü silindi.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  embedMultimediaFromDialog: async (kind, pageNumber, rect) => {
    const { activeDocId, tabs } = get();
    if (!activeDocId || !isTauriRuntime()) return;
    const tab = tabs[activeDocId];
    if (!tab) return;
    const targetPage = pageNumber ?? tab.primaryPage;
    try {
      const filePath = await pickMultimediaPath(kind);
      if (!filePath) return;
      const geom = tab.summary.pages[targetPage - 1];
      const cx0 = geom?.crop_box[0] ?? 0;
      const cy1 = geom?.crop_box[3] ?? 842;
      const targetRect: [number, number, number, number] = rect ?? [
        cx0 + 72,
        Math.max(60, cy1 - 160),
        cx0 + 310,
        Math.max(96, cy1 - 108),
      ];
      const res = await pdfApi.embedMultimediaFromFile(
        activeDocId,
        targetPage,
        targetRect,
        kind,
        filePath,
      );
      get().upsertTabFromSummary(res.summary);
      await get().refreshEditableModel();
      get().showToast('success', `${res.media.filename} sayfaya yerel olarak gömüldü.`);
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  deleteMultimedia: async (pageNumber, annotId) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const summary = await pdfApi.deleteMultimedia(id, pageNumber, annotId);
      get().upsertTabFromSummary(summary);
      await get().refreshEditableModel();
      get().showToast('info', 'Gömülü medya nesnesi kaldırıldı.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  syncAfterPageMutation: async (docId, summary) => {
    const [bookmarks, layers] = await Promise.all([
      pdfApi.getBookmarks(docId),
      pdfApi.getOcgLayers(docId),
    ]);
    set({ selectedNodeIds: [], activeEditParagraphId: null, selectedAnnotId: null });
    get().upsertTabFromSummary(summary, bookmarks, layers);
    await Promise.all([
      get().refreshEditableModel(),
      get().refreshAnnotationsAndAttachments(),
      get().refreshPageScale(),
      get().refreshFormFields(),
      get().refreshStructureTree(),
    ]);
  },

  mergeFilesToNewDoc: async (sources, addBookmarks, outputPath = null) => {
    if (!isTauriRuntime()) return;
    try {
      const summary = await pdfApi.mergeFilesToNewDoc(
        sources,
        addBookmarks,
        outputPath,
      );
      const [bookmarks, layers] = await Promise.all([
        pdfApi.getBookmarks(summary.id),
        pdfApi.getOcgLayers(summary.id),
      ]);
      set({ mergeDialogOpen: false });
      get().upsertTabFromSummary(summary, bookmarks, layers);
      get().showToast(
        'success',
        `${sources.length} dosya tek PDF olarak birleştirildi (${summary.page_count} sayfa).`,
      );
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  appendFilesToActiveDoc: async (sources, insertAfterPage, addBookmarks) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const res = await pdfApi.appendFilesToDoc(
        id,
        sources,
        insertAfterPage,
        addBookmarks,
      );
      set({ mergeDialogOpen: false });
      await get().syncAfterPageMutation(id, res.summary);
      get().showToast(
        'success',
        `${res.report.merged_files} dosya etkin belgeye eklendi (Toplam ${res.report.total_pages} sayfa).`,
      );
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  splitActiveDocument: async (outputDir, filenamePrefix, mode) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return null;
    try {
      const report = await pdfApi.splitDocument(id, outputDir, filenamePrefix, mode);
      get().showToast(
        'success',
        `Belge ${report.files.length} ayrı PDF dosyasına bölündü.`,
      );
      return report;
    } catch (err) {
      get().showToast('error', String(err));
      return null;
    }
  },

  reorderActivePages: async (newOrder) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const summary = await pdfApi.reorderPages(id, newOrder);
      await get().syncAfterPageMutation(id, summary);
      get().showToast('success', 'Sayfa sırası güncellendi.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  rotateActivePages: async (pageNumbers, deltaDeg) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const summary = await pdfApi.rotatePages(id, pageNumbers, deltaDeg);
      await get().syncAfterPageMutation(id, summary);
      get().showToast('success', `${pageNumbers.length} sayfa döndürüldü.`);
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  deleteActivePages: async (pageNumbers) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const summary = await pdfApi.deletePages(id, pageNumbers);
      await get().syncAfterPageMutation(id, summary);
      get().showToast('info', `${pageNumbers.length} sayfa belgeden silindi.`);
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  duplicateActivePages: async (pageNumbers) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const summary = await pdfApi.duplicatePages(id, pageNumbers);
      await get().syncAfterPageMutation(id, summary);
      get().showToast('success', `${pageNumbers.length} sayfa çoğaltıldı.`);
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  extractPagesToNewTab: async (pageNumbers) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const summary = await pdfApi.extractPagesToNewDoc(id, pageNumbers);
      const [bookmarks, layers] = await Promise.all([
        pdfApi.getBookmarks(summary.id),
        pdfApi.getOcgLayers(summary.id),
      ]);
      set({ organizerModalOpen: false });
      get().upsertTabFromSummary(summary, bookmarks, layers);
      get().showToast(
        'success',
        `${summary.page_count} sayfa yeni sekmeye ayıklandı.`,
      );
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  extractPagesToFile: async (pageNumbers, outputPath) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const rep = await pdfApi.extractPagesToFile(id, pageNumbers, outputPath);
      get().showToast(
        'success',
        `${rep.page_count} sayfa dışa aktarıldı (${rep.path}).`,
      );
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  replaceActivePages: async (
    targetStartPage,
    targetEndPage,
    sourcePdfPath,
    sourceStartPage,
  ) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const res = await pdfApi.replacePages(
        id,
        targetStartPage,
        targetEndPage,
        sourcePdfPath,
        sourceStartPage,
      );
      set({ replacePagesDialogOpen: false, replaceDefaultPage: null });
      await get().syncAfterPageMutation(id, res.summary);
      get().showToast(
        'success',
        `${res.replaced_count} sayfa yer imleri ve köprüler korunarak değiştirildi.`,
      );
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  insertBlankPages: async (insertAfterPage, count, size, orientation) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const summary = await pdfApi.insertBlankPages(
        id,
        insertAfterPage,
        count,
        size,
        orientation,
      );
      set({ insertBlankDialogOpen: false });
      await get().syncAfterPageMutation(id, summary);
      get().showToast('success', `${count} boş sayfa eklendi.`);
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  scanAndInsertPage: async (insertAfterPage, options) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const summary = await pdfApi.scanAndInsertPage(id, insertAfterPage, options);
      set({ scanDialogOpen: false });
      await get().syncAfterPageMutation(id, summary);
      get().showToast('success', 'Tarayıcıdan alınan sayfa belgeye eklendi.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  insertScannedImageFromDialog: async (insertAfterPage, dpi) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const imgPath = await pickImagePath();
      if (!imgPath) return;
      const summary = await pdfApi.insertScannedImageFile(
        id,
        insertAfterPage,
        imgPath,
        dpi,
      );
      set({ scanDialogOpen: false });
      await get().syncAfterPageMutation(id, summary);
      get().showToast('success', 'Taranmış görsel yeni PDF sayfası olarak eklendi.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  cropActivePages: async (spec, range, updateMediaBox) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const res = await pdfApi.cropPages(id, spec, range, updateMediaBox);
      set({ cropResizeDialogOpen: false });
      await get().syncAfterPageMutation(id, res.summary);
      get().showToast('success', `${res.affected_pages} sayfa kırpıldı.`);
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  resizeActivePages: async (targetSize, orientation, scaleContent, range) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const res = await pdfApi.resizePages(
        id,
        targetSize,
        orientation,
        scaleContent,
        range,
      );
      set({ cropResizeDialogOpen: false });
      await get().syncAfterPageMutation(id, res.summary);
      get().showToast(
        'success',
        `${res.affected_pages} sayfa hedef standart boyuta ayarlandı.`,
      );
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  applyBatesActive: async (config) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const res = await pdfApi.applyBates(id, config);
      set({ batesDialogOpen: false });
      await get().syncAfterPageMutation(id, res.summary);
      get().showToast(
        'success',
        `${res.result.pages_stamped} sayfaya Bates numarası eklendi (${res.result.first_label ?? ''} - ${res.result.last_label ?? ''}).`,
      );
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  removeBatesActive: async () => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const res = await pdfApi.removeBates(id);
      set({ batesDialogOpen: false });
      await get().syncAfterPageMutation(id, res.summary);
      get().showToast('info', `${res.affected_pages} sayfadan Bates numarası kaldırıldı.`);
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  applyBatesToFiles: async (inputPaths, outputDir, config) => {
    if (!isTauriRuntime()) return null;
    try {
      const report = await pdfApi.applyBatesToFiles(inputPaths, outputDir, config);
      get().showToast(
        'success',
        `${report.files.length} PDF dosyasına toplam ${report.total_pages_stamped} Bates numarası uygulandı.`,
      );
      return report;
    } catch (err) {
      get().showToast('error', String(err));
      return null;
    }
  },

  // =========================================================================
  // Faz 5 — Açıklamalar, Ölçümler, Damgalar, Ekler, XFDF & Yorum Özeti
  // =========================================================================

  refreshAnnotationsAndAttachments: async () => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) {
      set({ allAnnotations: [], attachments: [] });
      return;
    }
    try {
      const [allAnnotations, attachments] = await Promise.all([
        pdfApi.listAnnotations(id, null, null, get().annotSortBy),
        pdfApi.listAttachments(id),
      ]);
      set({ allAnnotations, attachments });
    } catch {
      // Yoksay
    }
  },

  refreshPageScale: async () => {
    const id = get().activeDocId;
    const tab = id ? get().tabs[id] : undefined;
    if (!id || !tab || !isTauriRuntime()) return;
    try {
      const scale = await pdfApi.getPageScale(id, tab.primaryPage);
      set({ pageScale: scale });
    } catch {
      // Yoksay
    }
  },

  syncAfterAnnotMutation: async (docId, summary, selectedAnnotId = null) => {
    get().upsertTabFromSummary(summary);
    if (selectedAnnotId !== undefined) {
      set({ selectedAnnotId });
    }
    if (isTauriRuntime() && docId === get().activeDocId) {
      await get().refreshAnnotationsAndAttachments();
    }
  },

  addTextMarkup: async (req) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const res = await pdfApi.addTextMarkup(id, req);
      await get().syncAfterAnnotMutation(id, res.summary, res.annotation.annot_id);
      get().showToast('success', `${TR.annot.kinds[res.annotation.kind]} eklendi.`);
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  addStickyNote: async (req) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const res = await pdfApi.addStickyNote(id, req);
      await get().syncAfterAnnotMutation(id, res.summary, res.annotation.annot_id);
      get().showToast('success', 'Yapışkan not eklendi.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  replyToAnnotation: async (pageNumber, parentAnnotId, contents) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime() || !contents.trim()) return;
    try {
      const res = await pdfApi.replyToAnnotation(
        id,
        pageNumber,
        parentAnnotId,
        get().annotAuthor,
        contents.trim(),
      );
      await get().syncAfterAnnotMutation(id, res.summary, parentAnnotId);
      get().showToast('success', 'Yanıt eklendi.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  addCallout: async (req) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const res = await pdfApi.addCallout(id, req);
      await get().syncAfterAnnotMutation(id, res.summary, res.annotation.annot_id);
      get().showToast('success', 'Çağrı kutusu eklendi.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  addInkDrawing: async (req) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const res = await pdfApi.addInkDrawing(id, req);
      await get().syncAfterAnnotMutation(id, res.summary, res.annotation.annot_id);
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  addShapeAnnotation: async (req) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const res = await pdfApi.addShapeAnnotation(id, req);
      await get().syncAfterAnnotMutation(id, res.summary, res.annotation.annot_id);
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  updateAnnotation: async (req) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const res = await pdfApi.updateAnnotation(id, req);
      await get().syncAfterAnnotMutation(id, res.summary, res.annotation.annot_id);
      get().showToast('success', 'Açıklama güncellendi.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  deleteAnnotation: async (pageNumber, annotId) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const res = await pdfApi.deleteAnnotation(id, pageNumber, annotId);
      await get().syncAfterAnnotMutation(id, res.summary, null);
      get().showToast('info', 'Açıklama kaldırıldı.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  setPageScaleActive: async (calibration, applyToAllPages) => {
    const id = get().activeDocId;
    const tab = id ? get().tabs[id] : undefined;
    if (!id || !tab || !isTauriRuntime()) return;
    try {
      const res = await pdfApi.setPageScale(id, tab.primaryPage, calibration, applyToAllPages);
      set({
        pageScale: res.calibration,
        scaleCalibrationDialogOpen: false,
        calibrationSegment: null,
      });
      get().upsertTabFromSummary(res.summary);
      get().showToast('success', `Ölçek güncellendi: ${res.calibration.scale_label}`);
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  addDistanceMeasurement: async (pageNumber, p1, p2) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const { annotColor, annotBorderWidth, annotOpacity, annotAuthor } = get();
      const res = await pdfApi.addDistanceMeasurement(
        id,
        pageNumber,
        p1,
        p2,
        annotColor,
        annotBorderWidth,
        annotOpacity,
        annotAuthor,
        null,
      );
      await get().syncAfterAnnotMutation(id, res.summary, res.annotation.annot_id);
      get().showToast('success', `Mesafe ölçümü: ${res.annotation.measure_display ?? ''}`);
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  addPerimeterMeasurement: async (pageNumber, vertices) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const { annotColor, annotBorderWidth, annotOpacity, annotAuthor } = get();
      const res = await pdfApi.addPerimeterMeasurement(
        id,
        pageNumber,
        vertices,
        annotColor,
        annotBorderWidth,
        annotOpacity,
        annotAuthor,
        null,
      );
      await get().syncAfterAnnotMutation(id, res.summary, res.annotation.annot_id);
      get().showToast('success', `Çevre ölçümü: ${res.annotation.measure_display ?? ''}`);
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  addAreaMeasurement: async (pageNumber, vertices) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const { annotColor, annotInteriorColor, annotBorderWidth, annotOpacity, annotAuthor } = get();
      const res = await pdfApi.addAreaMeasurement(
        id,
        pageNumber,
        vertices,
        annotColor,
        annotInteriorColor,
        annotBorderWidth,
        annotOpacity,
        annotAuthor,
        null,
      );
      await get().syncAfterAnnotMutation(id, res.summary, res.annotation.annot_id);
      get().showToast('success', `Alan ölçümü: ${res.annotation.measure_display ?? ''}`);
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  placeConfiguredStamp: async (pageNumber, rect) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    const cfg = get().pendingStampConfig;
    const author = get().annotAuthor;
    try {
      const res =
        cfg.mode === 'image' && cfg.imagePath
          ? await pdfApi.addImageStampFromFile(
              id,
              pageNumber,
              cfg.imagePath,
              rect,
              cfg.opacity,
              cfg.angleDeg,
              author,
              null,
            )
          : await pdfApi.addDynamicStamp(id, {
              page_number: pageNumber,
              preset: cfg.preset,
              title_override: cfg.titleOverride.trim() ? cfg.titleOverride.trim() : null,
              reviewer_name: cfg.reviewerName.trim() ? cfg.reviewerName.trim() : null,
              include_datetime: cfg.includeDatetime,
              rect,
              color_rgb: cfg.colorRgb,
              opacity: cfg.opacity,
              angle_deg: cfg.angleDeg,
              author,
              contents: null,
            });
      await get().syncAfterAnnotMutation(id, res.summary, res.annotation.annot_id);
      get().showToast('success', 'Damga sayfaya eklendi.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  addDocumentAttachmentFromDialog: async (description = '') => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const filePath = await pickAnyLocalFilePath('Belgeye Eklenecek Yerel Dosyayı Seçin');
      if (!filePath) return;
      const res = await pdfApi.addDocumentAttachmentFromFile(id, filePath, description);
      await get().syncAfterAnnotMutation(id, res.summary, null);
      get().showToast('success', `${res.attachment.filename} belgeye gömüldü.`);
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  addPageAttachmentAtPoint: async (pageNumber, point, description = '') => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const filePath = await pickAnyLocalFilePath('Sayfaya İğnelenecek Yerel Dosyayı Seçin');
      if (!filePath) return;
      const res = await pdfApi.addPageAttachmentFromFile(
        id,
        pageNumber,
        point,
        filePath,
        description,
        get().annotColor,
        get().annotAuthor,
      );
      await get().syncAfterAnnotMutation(id, res.summary, res.annotation.annot_id);
      get().showToast('success', 'Dosya eki sayfaya iğnelendi.');
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  extractAttachmentFromDialog: async (att) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const ext = att.filename.includes('.') ? att.filename.split('.').pop() ?? '*' : '*';
      const outPath = await pickSaveFilePath(att.filename, 'Dosya Eki', [ext]);
      if (!outPath) return;
      await pdfApi.extractAttachmentToFile(id, att.filespec_id, outPath);
      get().showToast('success', `${att.filename} diske kaydedildi.`);
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  deleteAttachmentItem: async (att) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const res = await pdfApi.deleteAttachment(
        id,
        att.filespec_id,
        att.page_number,
        att.annot_id,
      );
      await get().syncAfterAnnotMutation(id, res.summary, null);
      get().showToast('info', `${att.filename} belgeden kaldırıldı.`);
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  exportXfdfFromDialog: async (useActiveFilter = false) => {
    const id = get().activeDocId;
    const tab = id ? get().tabs[id] : undefined;
    if (!id || !tab || !isTauriRuntime()) return;
    try {
      const base = tab.summary.display_name.replace(/\.pdf$/i, '');
      const outPath = await pickSaveXfdfPath(`${base}_yorumlar.xfdf`);
      if (!outPath) return;
      const count = await pdfApi.exportXfdfToFile(
        id,
        outPath,
        useActiveFilter ? get().annotFilter : null,
      );
      get().showToast('success', `${count} açıklama XFDF dosyasına aktarıldı.`);
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  importXfdfFromDialog: async (mode = 'Merge') => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return;
    try {
      const xfdfPath = await pickOpenXfdfPath();
      if (!xfdfPath) return;
      const res = await pdfApi.importXfdfFromFile(id, xfdfPath, mode);
      await get().syncAfterAnnotMutation(id, res.summary, null);
      get().showToast(
        'success',
        `${res.report.imported_count} açıklama içe aktarıldı (${res.report.replies_linked} yanıt bağlandı).`,
      );
    } catch (err) {
      get().showToast('error', String(err));
    }
  },

  exportCommentSummaryFromDialog: async (format, useActiveFilter, sortBy) => {
    const id = get().activeDocId;
    const tab = id ? get().tabs[id] : undefined;
    if (!id || !tab || !isTauriRuntime()) return false;
    try {
      const ext = format === 'Pdf' ? 'pdf' : format === 'Html' ? 'html' : 'csv';
      const label =
        format === 'Pdf'
          ? 'PDF Belgesi'
          : format === 'Html'
            ? 'HTML Raporu'
            : 'CSV Tablosu';
      const base = tab.summary.display_name.replace(/\.pdf$/i, '');
      const outPath = await pickSaveFilePath(`${base}_yorum_ozeti.${ext}`, label, [ext]);
      if (!outPath) return false;
      const rep = await pdfApi.exportCommentSummary(
        id,
        useActiveFilter ? get().annotFilter : null,
        sortBy,
        format,
        outPath,
      );
      set({ commentSummaryDialogOpen: false });
      get().showToast(
        'success',
        `Yorum özeti (${rep.annotation_count} kayıt) kaydedildi.`,
      );
      return true;
    } catch (err) {
      get().showToast('error', String(err));
      return false;
    }
  },

  refreshConvertCapabilities: async () => {
    if (!isTauriRuntime()) return;
    try {
      const [ocrStatus, localOfficeCaps] = await Promise.all([
        pdfApi.getOcrStatus(),
        pdfApi.detectLocalOfficeEngines(),
      ]);
      set({ ocrStatus, localOfficeCaps });
    } catch {
      // Yoksay
    }
  },

  exportActiveToDocx: async (outputPath, options) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return null;
    set({ convertBusy: true });
    try {
      const rep = await pdfApi.convertPdfToDocx(id, outputPath, options);
      get().showToast(
        'success',
        `Word (.docx) oluşturuldu (${rep.pages_processed} sayfa).`,
      );
      return rep;
    } catch (err) {
      get().showToast('error', String(err));
      return null;
    } finally {
      set({ convertBusy: false });
    }
  },

  exportActiveToXlsx: async (outputPath, options) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return null;
    set({ convertBusy: true });
    try {
      const rep = await pdfApi.convertPdfToXlsx(id, outputPath, options);
      get().showToast(
        'success',
        `Excel (.xlsx) oluşturuldu (${rep.pages_processed} sayfa).`,
      );
      return rep;
    } catch (err) {
      get().showToast('error', String(err));
      return null;
    } finally {
      set({ convertBusy: false });
    }
  },

  exportActiveToPptx: async (outputPath, options) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return null;
    set({ convertBusy: true });
    try {
      const rep = await pdfApi.convertPdfToPptx(id, outputPath, options);
      get().showToast(
        'success',
        `PowerPoint (.pptx) oluşturuldu (${rep.pages_processed} slayt).`,
      );
      return rep;
    } catch (err) {
      get().showToast('error', String(err));
      return null;
    } finally {
      set({ convertBusy: false });
    }
  },

  exportActiveToHtml: async (outputPath, options) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return null;
    set({ convertBusy: true });
    try {
      const rep = await pdfApi.convertPdfToHtml(id, outputPath, options);
      get().showToast(
        'success',
        `HTML dosyası oluşturuldu (${rep.pages_processed} sayfa).`,
      );
      return rep;
    } catch (err) {
      get().showToast('error', String(err));
      return null;
    } finally {
      set({ convertBusy: false });
    }
  },

  exportActiveToImages: async (outputDir, filenamePrefix, options) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return null;
    set({ convertBusy: true });
    try {
      const rep = await pdfApi.convertPdfToImages(
        id,
        outputDir,
        filenamePrefix,
        options,
      );
      get().showToast(
        'success',
        `${rep.files.length} görsel dosyası (${rep.format_label}) kaydedildi.`,
      );
      return rep;
    } catch (err) {
      get().showToast('error', String(err));
      return null;
    } finally {
      set({ convertBusy: false });
    }
  },

  convertLocalFilesToPdf: async (inputPaths, options, outputPath, openInTab) => {
    if (!isTauriRuntime() || inputPaths.length === 0) return null;
    set({ convertBusy: true });
    try {
      const res = await pdfApi.convertFilesToPdf(
        inputPaths,
        options,
        outputPath,
        openInTab,
      );
      if (res.summary) {
        const [bms, layers] = await Promise.all([
          pdfApi.getBookmarks(res.summary.id),
          pdfApi.getOcgLayers(res.summary.id),
        ]);
        get().upsertTabFromSummary(res.summary, bms, layers);
        set({
          docSearchHits: [],
          activeHitIndex: -1,
          editableModel: null,
        });
        await get().refreshAnnotationsAndAttachments();
        await get().refreshPageScale();
      }
      set({ fromFilesDialogOpen: false });
      get().showToast(
        'success',
        `PDF oluşturuldu (${res.report.pages_processed} sayfa).`,
      );
      return res;
    } catch (err) {
      get().showToast('error', String(err));
      return null;
    } finally {
      set({ convertBusy: false });
    }
  },

  runOcrOnActiveDocument: async (options) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return null;
    set({ convertBusy: true });
    try {
      const res = await pdfApi.runOcrOnDocument(id, options);
      get().upsertTabFromSummary(res.summary);
      set({ docSearchHits: [], activeHitIndex: -1, editableModel: null });
      await Promise.all([
        get().refreshEditableModel(),
        get().refreshAnnotationsAndAttachments(),
        get().refreshFormFields(),
        get().refreshStructureTree(),
      ]);
      get().showToast(
        'success',
        `OCR tamamlandı: ${res.report.pages_processed} sayfa, ${res.report.total_words} kelime tanındı.`,
      );
      return res.report;
    } catch (err) {
      get().showToast('error', String(err));
      return null;
    } finally {
      set({ convertBusy: false });
    }
  },

  setOptimizeDialogOpen: (open) => set({ optimizeDialogOpen: open }),
  setFlattenDialogOpen: (open) => set({ flattenDialogOpen: open }),
  openStandardsDialog: (mode) =>
    set({ standardsDialogOpen: true, standardsDialogMode: mode }),
  setStandardsDialogOpen: (open) => set({ standardsDialogOpen: open }),
  setPreflightDialogOpen: (open) => set({ preflightDialogOpen: open }),

  refreshIccStatus: async () => {
    if (!isTauriRuntime()) return;
    try {
      const iccStatus = await pdfApi.getIccEnvironmentStatus();
      set({ iccStatus });
    } catch {
      // Başlangıçta yoksay
    }
  },

  runOptimizeOnActiveDocument: async (options, saveOutputPath) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return null;
    set({ optimizeBusy: true });
    try {
      const outcome = await pdfApi.optimizePdf(id, options, saveOutputPath);
      const [bookmarks, layers] = await Promise.all([
        pdfApi.getBookmarks(id),
        pdfApi.getOcgLayers(id),
      ]);
      set({ selectedNodeIds: [], activeEditParagraphId: null, selectedAnnotId: null });
      get().upsertTabFromSummary(outcome.summary, bookmarks, layers);
      await Promise.all([
        get().refreshEditableModel(),
        get().refreshAnnotationsAndAttachments(),
        get().refreshPageScale(),
      ]);
      get().showToast(
        'success',
        outcome.saved_path
          ? `PDF optimize edildi ve kaydedildi: ${outcome.saved_path}`
          : 'PDF optimizasyonu başarıyla tamamlandı.',
      );
      return outcome;
    } catch (err) {
      get().showToast('error', String(err));
      return null;
    } finally {
      set({ optimizeBusy: false });
    }
  },

  runFlattenOnActiveDocument: async (options) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return null;
    set({ optimizeBusy: true });
    try {
      const outcome = await pdfApi.flattenPdf(id, options);
      const [bookmarks, layers] = await Promise.all([
        pdfApi.getBookmarks(id),
        pdfApi.getOcgLayers(id),
      ]);
      set({ selectedNodeIds: [], activeEditParagraphId: null, selectedAnnotId: null });
      get().upsertTabFromSummary(outcome.summary, bookmarks, layers);
      await Promise.all([
        get().refreshEditableModel(),
        get().refreshAnnotationsAndAttachments(),
        get().refreshPageScale(),
        get().refreshFormFields(),
      ]);
      get().showToast(
        'success',
        `Düzleştirme tamamlandı (${outcome.report.pages_modified} sayfa güncellendi).`,
      );
      return outcome.report;
    } catch (err) {
      get().showToast('error', String(err));
      return null;
    } finally {
      set({ optimizeBusy: false });
    }
  },

  runPreflightOnActiveDocument: async (options) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return null;
    set({ optimizeBusy: true });
    try {
      const summary = await pdfApi.runPreflight(id, options);
      set({ lastPreflightSummary: summary });
      get().showToast(
        summary.passed ? 'success' : 'info',
        summary.passed
          ? 'Ön kontrol uyumlu: hiçbir engel saptanmadı.'
          : `Ön kontrol tamamlandı: ${summary.error_count} hata, ${summary.warning_count} uyarı.`,
      );
      return summary;
    } catch (err) {
      get().showToast('error', String(err));
      return null;
    } finally {
      set({ optimizeBusy: false });
    }
  },

  runPreflightAutofixOnActiveDocument: async (profile) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return null;
    set({ optimizeBusy: true });
    try {
      const outcome = await pdfApi.applyPreflightAutofix(id, profile);
      const [bookmarks, layers] = await Promise.all([
        pdfApi.getBookmarks(id),
        pdfApi.getOcgLayers(id),
      ]);
      set({
        selectedNodeIds: [],
        activeEditParagraphId: null,
        selectedAnnotId: null,
        lastPreflightSummary: outcome.report.preflight_after,
      });
      get().upsertTabFromSummary(outcome.summary, bookmarks, layers);
      await Promise.all([
        get().refreshEditableModel(),
        get().refreshAnnotationsAndAttachments(),
        get().refreshPageScale(),
      ]);
      get().showToast(
        outcome.report.preflight_after.passed ? 'success' : 'info',
        outcome.report.preflight_after.passed
          ? 'Otomatik düzeltme tamamlandı: belge standarttan geçti.'
          : 'Otomatik düzeltme uygulandı; kalan bulguları inceleyin.',
      );
      return outcome.report;
    } catch (err) {
      get().showToast('error', String(err));
      return null;
    } finally {
      set({ optimizeBusy: false });
    }
  },

  runConvertPdfAOnActiveDocument: async (options, outputPath) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return null;
    set({ optimizeBusy: true });
    try {
      const outcome = await pdfApi.convertToPdfA(id, options, outputPath);
      const [bookmarks, layers] = await Promise.all([
        pdfApi.getBookmarks(id),
        pdfApi.getOcgLayers(id),
      ]);
      set({
        selectedNodeIds: [],
        activeEditParagraphId: null,
        selectedAnnotId: null,
        lastPreflightSummary: outcome.report.preflight_after,
      });
      get().upsertTabFromSummary(outcome.summary, bookmarks, layers);
      await Promise.all([
        get().refreshEditableModel(),
        get().refreshAnnotationsAndAttachments(),
        get().refreshPageScale(),
        get().refreshFormFields(),
      ]);
      get().showToast(
        'success',
        outcome.report.output_path
          ? `${outcome.report.standard_label_tr} kaydedildi.`
          : `${outcome.report.standard_label_tr} dönüşümü tamamlandı.`,
      );
      return outcome.report;
    } catch (err) {
      get().showToast('error', String(err));
      return null;
    } finally {
      set({ optimizeBusy: false });
    }
  },

  runConvertPdfXOnActiveDocument: async (options, outputPath) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return null;
    set({ optimizeBusy: true });
    try {
      const outcome = await pdfApi.convertToPdfX(id, options, outputPath);
      const [bookmarks, layers] = await Promise.all([
        pdfApi.getBookmarks(id),
        pdfApi.getOcgLayers(id),
      ]);
      set({
        selectedNodeIds: [],
        activeEditParagraphId: null,
        selectedAnnotId: null,
        lastPreflightSummary: outcome.report.preflight_after,
      });
      get().upsertTabFromSummary(outcome.summary, bookmarks, layers);
      await Promise.all([
        get().refreshEditableModel(),
        get().refreshAnnotationsAndAttachments(),
        get().refreshPageScale(),
        get().refreshFormFields(),
      ]);
      get().showToast(
        'success',
        outcome.report.output_path
          ? `${outcome.report.standard_label_tr} kaydedildi.`
          : `${outcome.report.standard_label_tr} dönüşümü tamamlandı.`,
      );
      return outcome.report;
    } catch (err) {
      get().showToast('error', String(err));
      return null;
    } finally {
      set({ optimizeBusy: false });
    }
  },

  exportPreflightReportHtml: async (summary, outputPath) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return false;
    try {
      await pdfApi.exportPreflightReportHtml(id, summary, outputPath);
      get().showToast('success', `Ön kontrol HTML raporu dışa aktarıldı: ${outputPath}`);
      return true;
    } catch (err) {
      get().showToast('error', String(err));
      return false;
    }
  },

  // ---------- Faz 8: Etkileşimli Formlar, JS Hesaplama ve Veri Yönetimi ----------

  setFormDesignerMode: (enabled) =>
    set((s) => ({
      formDesignerMode: enabled,
      activeFormTool: enabled ? s.activeFormTool : 'none',
      editTool: enabled ? 'none' : s.editTool,
      annotTool: enabled ? 'none' : s.annotTool,
      selectedNodeIds: enabled ? [] : s.selectedNodeIds,
      activeEditParagraphId: enabled ? null : s.activeEditParagraphId,
      selectedAnnotId: enabled ? null : s.selectedAnnotId,
      selectedFormWidgetId: enabled ? s.selectedFormWidgetId : null,
    })),

  setFormTool: (tool) =>
    set((s) => {
      const next = s.activeFormTool === tool && tool !== 'none' ? 'none' : tool;
      const activating = next !== 'none';
      return {
        activeFormTool: next,
        formDesignerMode: activating ? true : s.formDesignerMode,
        editTool: activating ? 'none' : s.editTool,
        annotTool: activating ? 'none' : s.annotTool,
        selectedNodeIds: activating ? [] : s.selectedNodeIds,
        activeEditParagraphId: activating ? null : s.activeEditParagraphId,
        selectedAnnotId: activating ? null : s.selectedAnnotId,
      };
    }),

  setSelectedFormWidgetId: (id) => set({ selectedFormWidgetId: id }),
  setFormAutoDetectDialogOpen: (open) => set({ formAutoDetectDialogOpen: open }),
  setFormCalcDialogOpen: (open) => set({ formCalcDialogOpen: open }),
  openFormDataIoDialog: (mode) => set({ formDataIoDialogOpen: true, formDataIoMode: mode }),
  closeFormDataIoDialog: () => set({ formDataIoDialogOpen: false }),
  setFormAggregateDialogOpen: (open) => set({ formAggregateDialogOpen: open }),

  refreshFormFields: async () => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) {
      set({ formFields: [], formValidations: [] });
      return;
    }
    try {
      const fields = await pdfApi.listFormFields(id);
      if (get().activeDocId === id) {
        set({ formFields: fields });
      }
    } catch {
      // Eski veya kapalı oturum hatalarını sessizce yoksay
    }
  },

  detectFormFieldsOnPage: async (pageNumber) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return [];
    set({ formBusy: true });
    try {
      const cands = await pdfApi.detectFormFields(id, pageNumber);
      set({ detectedFormCandidates: cands });
      get().showToast(
        'info',
        cands.length > 0
          ? `${pageNumber}. sayfada ${cands.length} olası form alanı bulundu.`
          : `${pageNumber}. sayfada yeni form alanı adayı bulunamadı.`,
      );
      return cands;
    } catch (err) {
      get().showToast('error', String(err));
      return [];
    } finally {
      set({ formBusy: false });
    }
  },

  applyDetectedFormFields: async (candidates) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime() || candidates.length === 0) return false;
    set({ formBusy: true });
    try {
      const outcome = await pdfApi.applyDetectedFormFields(id, candidates);
      get().upsertTabFromSummary(outcome.summary);
      set({ formFields: outcome.fields, detectedFormCandidates: [] });
      get().showToast('success', `${candidates.length} algılanan form alanı belgeye eklendi.`);
      return true;
    } catch (err) {
      get().showToast('error', String(err));
      return false;
    } finally {
      set({ formBusy: false });
    }
  },

  createFormField: async (req) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return false;
    set({ formBusy: true });
    try {
      const outcome = await pdfApi.createFormField(id, req);
      get().upsertTabFromSummary(outcome.summary);
      const created = outcome.fields.find((f) => f.name === req.name) ?? null;
      set({
        formFields: outcome.fields,
        selectedFormWidgetId: created ? created.widget_id : null,
      });
      get().showToast('success', `Form alanı eklendi: ${req.name}`);
      return true;
    } catch (err) {
      get().showToast('error', String(err));
      return false;
    } finally {
      set({ formBusy: false });
    }
  },

  updateFormField: async (req) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return null;
    set({ formBusy: true });
    try {
      const outcome = await pdfApi.updateFormField(id, req);
      get().upsertTabFromSummary(outcome.summary);
      set({
        formFields: outcome.report.fields,
        formValidations: outcome.report.validations,
      });
      if (outcome.report.js_warnings_tr.length > 0) {
        get().showToast('info', outcome.report.js_warnings_tr[0]);
      } else {
        get().showToast('success', 'Form alanı güncellendi.');
      }
      return outcome.report;
    } catch (err) {
      get().showToast('error', String(err));
      return null;
    } finally {
      set({ formBusy: false });
    }
  },

  setFormFieldValue: async (fieldName, value) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return null;
    try {
      const outcome = await pdfApi.setFormFieldValue(id, fieldName, value);
      get().upsertTabFromSummary(outcome.summary);
      set({
        formFields: outcome.report.fields,
        formValidations: outcome.report.validations,
      });
      if (outcome.report.js_warnings_tr.length > 0) {
        get().showToast('error', outcome.report.js_warnings_tr[0]);
      }
      return outcome.report;
    } catch (err) {
      get().showToast('error', String(err));
      return null;
    }
  },

  deleteFormField: async (widgetId) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return false;
    set({ formBusy: true });
    try {
      const outcome = await pdfApi.deleteFormField(id, widgetId);
      get().upsertTabFromSummary(outcome.summary);
      set({
        formFields: outcome.fields,
        selectedFormWidgetId: null,
      });
      get().showToast('success', 'Form alanı silindi.');
      return true;
    } catch (err) {
      get().showToast('error', String(err));
      return false;
    } finally {
      set({ formBusy: false });
    }
  },

  clearFormValues: async () => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return false;
    set({ formBusy: true });
    try {
      const outcome = await pdfApi.clearFormValues(id);
      get().upsertTabFromSummary(outcome.summary);
      set({
        formFields: outcome.report.fields,
        formValidations: outcome.report.validations,
      });
      get().showToast('info', 'Tüm form alan değerleri temizlendi.');
      return true;
    } catch (err) {
      get().showToast('error', String(err));
      return false;
    } finally {
      set({ formBusy: false });
    }
  },

  recalculateForm: async () => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return null;
    set({ formBusy: true });
    try {
      const outcome = await pdfApi.recalculateForm(id);
      get().upsertTabFromSummary(outcome.summary);
      set({
        formFields: outcome.report.fields,
        formValidations: outcome.report.validations,
      });
      const invalids = outcome.report.validations.filter((v) => !v.valid).length;
      if (invalids > 0) {
        get().showToast(
          'info',
          `Hesaplama tamamlandı (${invalids} alanda doğrulama uyarısı var).`,
        );
      } else {
        get().showToast('success', 'Form hesaplamaları ve doğrulamaları güncel.');
      }
      return outcome.report;
    } catch (err) {
      get().showToast('error', String(err));
      return null;
    } finally {
      set({ formBusy: false });
    }
  },

  previewFormJs: async (script, targetFieldName, initialValue) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return null;
    try {
      return await pdfApi.previewFormJs(id, script, targetFieldName, initialValue);
    } catch (err) {
      get().showToast('error', String(err));
      return null;
    }
  },

  exportFormData: async (format, outputPath) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return null;
    set({ formBusy: true });
    try {
      const count = await pdfApi.exportFormData(id, format, outputPath);
      get().showToast(
        'success',
        `${count} form alanı ${format} olarak dışa aktarıldı.`,
      );
      return count;
    } catch (err) {
      get().showToast('error', String(err));
      return null;
    } finally {
      set({ formBusy: false });
    }
  },

  importFormData: async (inputPath, format) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return null;
    set({ formBusy: true });
    try {
      const outcome = await pdfApi.importFormData(id, inputPath, format);
      get().upsertTabFromSummary(outcome.summary);
      set({ formFields: outcome.fields });
      get().showToast(
        'success',
        `${outcome.report.fields_imported} form alanı içe aktarıldı.`,
      );
      return outcome.report;
    } catch (err) {
      get().showToast('error', String(err));
      return null;
    } finally {
      set({ formBusy: false });
    }
  },

  aggregateFormsSpreadsheet: async (inputPaths, outputPath, options) => {
    if (!isTauriRuntime()) return null;
    set({ formBusy: true });
    try {
      const report = await pdfApi.aggregateFormsSpreadsheet(
        inputPaths,
        outputPath,
        options,
      );
      get().showToast(
        'success',
        `${report.rows_exported} form tek tabloda birleştirildi: ${report.output_path}`,
      );
      return report;
    } catch (err) {
      get().showToast('error', String(err));
      return null;
    } finally {
      set({ formBusy: false });
    }
  },

  // ---------- Faz 9: Çevrimdışı Sesli Okuma (TTS) ve PDF/UA Erişilebilirlik ----------

  setTtsBarOpen: (open) => {
    set({ ttsBarOpen: open });
    if (open) {
      void get().loadTtsVoices();
      void get().loadTtsSentences();
    } else {
      void get().stopTtsPlayback();
    }
  },

  loadTtsVoices: async () => {
    const merged: TtsVoice[] = [];
    const seen = new Set<string>();

    if (isTauriRuntime()) {
      try {
        const nativeVoices = await pdfApi.listTtsVoices();
        for (const v of nativeVoices) {
          const key = `${v.name.toLowerCase()}|${v.lang.toLowerCase()}`;
          if (!seen.has(key)) {
            seen.add(key);
            merged.push(v);
          }
        }
      } catch {
        // Sistemde yerel ses yoksa web speechSynthesis listesine düş
      }
    }

    if (
      merged.length === 0 &&
      typeof window !== 'undefined' &&
      'speechSynthesis' in window
    ) {
      const browserVoices = window.speechSynthesis.getVoices();
      for (const bv of browserVoices) {
        const key = `${bv.name.toLowerCase()}|${bv.lang.toLowerCase()}`;
        if (!seen.has(key)) {
          seen.add(key);
          merged.push({
            id: `web:${bv.voiceURI}`,
            name: bv.name,
            lang: bv.lang,
            gender: 'NotSet',
            backend: 'WebView SpeechSynthesis',
          });
        }
      }
    }

    set({ ttsVoices: merged });
  },

  setTtsSelectedVoiceId: (voiceId) => set({ ttsSelectedVoiceId: voiceId }),
  setTtsAutoLang: (enabled) => set({ ttsAutoLang: enabled }),
  setTtsRate: (rate) => set({ ttsRate: Math.max(0.5, Math.min(2.0, rate)) }),
  setTtsVolume: (volume) => set({ ttsVolume: Math.max(0, Math.min(100, Math.round(volume))) }),
  setTtsScope: (scope) => {
    set({ ttsScope: scope, ttsActiveIndex: -1 });
    void get().loadTtsSentences();
  },

  loadTtsSentences: async (pageOverride) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) {
      set({ ttsSentences: [], ttsActiveIndex: -1 });
      return [];
    }
    const tab = get().tabs[id];
    const targetPage =
      get().ttsScope === 'page'
        ? pageOverride ?? tab?.primaryPage ?? 1
        : null;
    try {
      const sentences = await pdfApi.getReadingOrderSentences(id, targetPage);
      if (get().activeDocId === id) {
        set({
          ttsSentences: sentences,
          ttsActiveIndex: sentences.length > 0 ? 0 : -1,
        });
      }
      return sentences;
    } catch (err) {
      get().showToast('error', String(err));
      return [];
    }
  },

  setTtsPlaybackState: (patch) =>
    set((s) => ({
      ttsPlaying: patch.playing ?? s.ttsPlaying,
      ttsPaused: patch.paused ?? s.ttsPaused,
      ttsActiveIndex: patch.activeIndex ?? s.ttsActiveIndex,
    })),

  stopTtsPlayback: async () => {
    set({ ttsPlaying: false, ttsPaused: false });
    if (typeof window !== 'undefined' && 'speechSynthesis' in window) {
      try {
        window.speechSynthesis.cancel();
      } catch {
        // yoksay
      }
    }
    if (isTauriRuntime()) {
      try {
        await pdfApi.stopTts();
      } catch {
        // yoksay
      }
    }
  },

  setAccessibilityDialogOpen: (open) => set({ accessibilityDialogOpen: open }),
  setSelectedStructTagId: (id) => set({ selectedStructTagId: id }),

  refreshStructureTree: async () => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) {
      set({ structureTree: [], selectedStructTagId: null });
      return;
    }
    try {
      const tree = await pdfApi.getStructureTree(id);
      if (get().activeDocId === id) {
        set({ structureTree: tree });
      }
    } catch {
      // yoksay
    }
  },

  autoTagActiveDocument: async (options) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return false;
    set({ accessibilityBusy: true });
    try {
      const outcome = await pdfApi.autoTagDocument(id, options);
      get().upsertTabFromSummary(outcome.summary);
      set({ structureTree: outcome.tags });
      get().showToast('success', 'PDF/UA yapı etiket ağacı başarıyla oluşturuldu.');
      return true;
    } catch (err) {
      get().showToast('error', String(err));
      return false;
    } finally {
      set({ accessibilityBusy: false });
    }
  },

  updateStructureTag: async (req) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return false;
    set({ accessibilityBusy: true });
    try {
      const outcome = await pdfApi.updateStructureTag(id, req);
      get().upsertTabFromSummary(outcome.summary);
      set({ structureTree: outcome.tags });
      get().showToast('success', 'Yapı etiketi güncellendi.');
      return true;
    } catch (err) {
      get().showToast('error', String(err));
      return false;
    } finally {
      set({ accessibilityBusy: false });
    }
  },

  addStructureTag: async (req) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return false;
    set({ accessibilityBusy: true });
    try {
      const outcome = await pdfApi.addStructureTag(id, req);
      get().upsertTabFromSummary(outcome.summary);
      set({ structureTree: outcome.tags });
      get().showToast('success', 'Yeni yapı etiketi eklendi.');
      return true;
    } catch (err) {
      get().showToast('error', String(err));
      return false;
    } finally {
      set({ accessibilityBusy: false });
    }
  },

  deleteStructureTag: async (objectId) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return false;
    set({ accessibilityBusy: true });
    try {
      const outcome = await pdfApi.deleteStructureTag(id, objectId);
      get().upsertTabFromSummary(outcome.summary);
      set({ structureTree: outcome.tags, selectedStructTagId: null });
      get().showToast('success', 'Yapı etiketi silindi.');
      return true;
    } catch (err) {
      get().showToast('error', String(err));
      return false;
    } finally {
      set({ accessibilityBusy: false });
    }
  },

  reorderStructureTag: async (objectId, delta) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return false;
    set({ accessibilityBusy: true });
    try {
      const outcome = await pdfApi.reorderStructureTag(id, objectId, delta);
      get().upsertTabFromSummary(outcome.summary);
      set({ structureTree: outcome.tags });
      return true;
    } catch (err) {
      get().showToast('error', String(err));
      return false;
    } finally {
      set({ accessibilityBusy: false });
    }
  },

  runAccessibilityCheck: async () => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return null;
    set({ accessibilityBusy: true });
    try {
      const report = await pdfApi.checkAccessibility(id);
      set({ lastAccessibilityReport: report });
      get().showToast(
        report.passed ? 'success' : 'info',
        report.passed
          ? `PDF/UA uyumlu (Puan: %${report.score_percent}).`
          : `PDF/UA denetimi: ${report.error_count} hata, ${report.warning_count} uyarı.`,
      );
      return report;
    } catch (err) {
      get().showToast('error', String(err));
      return null;
    } finally {
      set({ accessibilityBusy: false });
    }
  },

  runAccessibilityAutofix: async (defaultLang = 'tr-TR') => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return null;
    set({ accessibilityBusy: true });
    try {
      const outcome = await pdfApi.autofixAccessibility(id, defaultLang);
      get().upsertTabFromSummary(outcome.summary);
      set({
        lastAccessibilityReport: outcome.report,
        structureTree: outcome.tags,
      });
      get().showToast(
        outcome.report.passed ? 'success' : 'info',
        outcome.report.passed
          ? 'Otomatik düzeltme tamamlandı: belge PDF/UA temel denetimlerinden geçti.'
          : 'Otomatik düzeltme uygulandı; kalan bulguları inceleyin.',
      );
      return outcome.report;
    } catch (err) {
      get().showToast('error', String(err));
      return null;
    } finally {
      set({ accessibilityBusy: false });
    }
  },

  updateAccessibilityMeta: async (
    lang,
    title,
    displayDocTitle,
    markPdfUaXmp,
  ) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return null;
    set({ accessibilityBusy: true });
    try {
      const outcome = await pdfApi.setAccessibilityMeta(
        id,
        lang,
        title,
        displayDocTitle,
        markPdfUaXmp,
      );
      get().upsertTabFromSummary(outcome.summary);
      set({
        lastAccessibilityReport: outcome.report,
        structureTree: outcome.tags,
      });
      get().showToast('success', 'Erişilebilirlik üstverileri güncellendi.');
      return outcome.report;
    } catch (err) {
      get().showToast('error', String(err));
      return null;
    } finally {
      set({ accessibilityBusy: false });
    }
  },

  exportAccessibilityReportHtml: async (report, outputPath) => {
    const id = get().activeDocId;
    if (!id || !isTauriRuntime()) return false;
    try {
      await pdfApi.exportAccessibilityReportHtml(id, report, outputPath);
      get().showToast(
        'success',
        `Erişilebilirlik HTML raporu kaydedildi: ${outputPath}`,
      );
      return true;
    } catch (err) {
      get().showToast('error', String(err));
      return false;
    }
  },
}));



