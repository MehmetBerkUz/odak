export type SplitViewMode = 'none' | 'horizontal' | 'vertical';

export type RibbonTabId =
  | 'file'
  | 'view'
  | 'edit'
  | 'pages'
  | 'annotate'
  | 'convert'
  | 'forms'
  | 'standards';

export type SidebarTabId =
  | 'none'
  | 'thumbnails'
  | 'bookmarks'
  | 'layers'
  | 'search'
  | 'comments'
  | 'attachments'
  | 'accessibility';

export type ReflowTheme = 'light' | 'sepia' | 'dark';

export type BookmarkDestType = 'Fit' | 'FitH' | 'XYZ' | 'FitV' | 'None';

export interface PageGeometry {
  page_number: number;
  media_box: [number, number, number, number];
  crop_box: [number, number, number, number];
  trim_box: [number, number, number, number] | null;
  bleed_box: [number, number, number, number] | null;
  rotation: number;
  width_pt: number;
  height_pt: number;
}

export interface DocumentMetadata {
  title: string;
  author: string;
  subject: string;
  keywords: string;
  creator: string;
  producer: string;
  creation_date: string;
  mod_date: string;
}

export interface DocumentSummary {
  id: string;
  path: string | null;
  display_name: string;
  page_count: number;
  dirty: boolean;
  revision: number;
  can_undo: boolean;
  can_redo: boolean;
  undo_label: string | null;
  redo_label: string | null;
  pages: PageGeometry[];
  metadata: DocumentMetadata;
}

export interface BookmarkNode {
  id: string;
  title: string;
  target_page: number | null;
  dest_type: BookmarkDestType;
  dest_top: number | null;
  dest_zoom: number | null;
  color_rgb: [number, number, number] | null;
  bold: boolean;
  italic: boolean;
  expanded: boolean;
  children: BookmarkNode[];
}

export interface OcgLayer {
  object_id: [number, number];
  name: string;
  visible: boolean;
  locked: boolean;
  intent: string[];
  children: OcgLayer[];
}

export interface SearchOptions {
  case_sensitive: boolean;
  whole_word: boolean;
  use_regex: boolean;
  turkish_locale: boolean;
}

export interface FolderSearchHit {
  path: string;
  title: string;
  page_number: number;
  match_count: number;
  snippet: string;
}

export interface DocumentSearchHit {
  page_number: number;
  match_index: number;
  matched_text: string;
  snippet: string;
  rects: [number, number, number, number][];
}

export type ReflowBlockKind =
  | 'Heading1'
  | 'Heading2'
  | 'Paragraph'
  | 'ListItem'
  | 'ImagePlaceholder';

export interface ReflowBlock {
  kind: ReflowBlockKind;
  page_number: number;
  text: string;
  font_size: number;
  is_bold: boolean;
  is_italic: boolean;
}

export interface RenderedPageData {
  width: number;
  height: number;
  png_base64: string;
}

export interface FolderIndexReport {
  folder: string;
  scanned_files: number;
  indexed_files: number;
  skipped_unchanged: number;
  failed_files: number;
  total_pages: number;
}

export interface IndexStats {
  file_count: number;
  page_count: number;
}

export interface SaveReport {
  bytes_written: number;
  page_count: number;
  path: string;
}

export interface MutationOutcome {
  summary: DocumentSummary;
  action_label: string;
}

export type TextAlignment = 'Left' | 'Center' | 'Right';

export interface TextStyleSpec {
  font_family: string;
  font_size: number;
  bold: boolean;
  italic: boolean;
  color_rgb: [number, number, number];
  line_height: number;
  align: TextAlignment;
}

export interface EditableParagraph {
  block_id: string;
  page_number: number;
  op_start: number;
  op_end: number;
  enclosing_ctm: [number, number, number, number, number, number];
  bbox: [number, number, number, number];
  text: string;
  style: TextStyleSpec;
  flow_chain_id: string | null;
  flow_order: number | null;
}

export interface EditableImage {
  node_id: string;
  page_number: number;
  op_start: number;
  op_end: number;
  enclosing_ctm: [number, number, number, number, number, number];
  xobject_name: string;
  xobject_id: [number, number];
  bbox: [number, number, number, number];
  rotation_deg: number;
  pixel_width: number;
  pixel_height: number;
}

export interface EditablePath {
  node_id: string;
  page_number: number;
  op_start: number;
  op_end: number;
  enclosing_ctm: [number, number, number, number, number, number];
  bbox: [number, number, number, number];
  fill_rgb: [number, number, number] | null;
  stroke_rgb: [number, number, number] | null;
  line_width: number;
}

export interface FlowFrame {
  page_number: number;
  rect: [number, number, number, number];
  frame_tag: string;
}

export interface FlowChain {
  id: string;
  frames: FlowFrame[];
  text: string;
  style: TextStyleSpec;
}

export type HyperlinkTarget =
  | { InternalPage: { page_number: number; top_pt: number | null } }
  | { ExternalUrl: { url: string } }
  | { LocalFile: { path: string } };

export interface HyperlinkInfo {
  annot_id: [number, number];
  page_number: number;
  rect: [number, number, number, number];
  target: HyperlinkTarget;
  border_rgb: [number, number, number] | null;
}

export type MultimediaKind = 'Audio' | 'Video' | 'Model3D';

export interface MultimediaInfo {
  annot_id: [number, number];
  page_number: number;
  rect: [number, number, number, number];
  kind: MultimediaKind;
  filename: string;
  mime_type: string;
  byte_size: number;
}

export interface PageEditableModel {
  page_number: number;
  paragraphs: EditableParagraph[];
  images: EditableImage[];
  paths: EditablePath[];
  hyperlinks: HyperlinkInfo[];
  multimedia: MultimediaInfo[];
  flow_chains: FlowChain[];
}

export type AlignmentKind =
  | 'Left'
  | 'CenterH'
  | 'Right'
  | 'Top'
  | 'CenterV'
  | 'Bottom'
  | 'DistributeH'
  | 'DistributeV';

export type VectorShapeKind = 'Rectangle' | 'Ellipse' | 'Line' | 'Arrow';

export interface VectorShapeSpec {
  kind: VectorShapeKind;
  rect: [number, number, number, number];
  fill_rgb: [number, number, number] | null;
  stroke_rgb: [number, number, number];
  line_width: number;
  opacity: number;
}

export type PageRangeSpec =
  | 'All'
  | 'Even'
  | 'Odd'
  | { Range: { start: number; end: number } };

export interface HeaderFooterConfig {
  top_left: string;
  top_center: string;
  top_right: string;
  bottom_left: string;
  bottom_center: string;
  bottom_right: string;
  font_family: string;
  font_size: number;
  color_rgb: [number, number, number];
  margin_top_pt: number;
  margin_bottom_pt: number;
  margin_x_pt: number;
  page_range: PageRangeSpec;
  start_page_number: number;
}

export type WatermarkLayer = 'BehindContent' | 'InFrontOfContent';

export interface WatermarkRequest {
  is_image: boolean;
  text: string | null;
  font_family: string | null;
  font_size: number | null;
  color_rgb: [number, number, number] | null;
  image_path: string | null;
  image_scale: number | null;
  opacity: number;
  angle_deg: number;
  layer: WatermarkLayer;
  page_range: PageRangeSpec;
}

export interface BackgroundRequest {
  is_image: boolean;
  color_rgb: [number, number, number] | null;
  image_path: string | null;
  opacity: number | null;
  page_range: PageRangeSpec;
}

export interface EditPageOutcome {
  summary: DocumentSummary;
  model: PageEditableModel;
}

export interface EditFlowOutcome {
  summary: DocumentSummary;
  chain: FlowChain;
}

export interface HyperlinkOutcome {
  summary: DocumentSummary;
  link: HyperlinkInfo;
}

export interface MultimediaOutcome {
  summary: DocumentSummary;
  media: MultimediaInfo;
}

export interface ExtractedMultimediaData {
  filename: string;
  mime_type: string;
  base64_data: string;
}

export type EditToolMode =
  | 'none'
  | 'editText'
  | 'addText'
  | 'linkBlocks'
  | 'editObjects'
  | 'addShape'
  | 'hyperlink';

export interface MergeSourceInput {
  path: string;
  bookmark_title: string | null;
}

export interface MergeReport {
  output_path: string | null;
  total_pages: number;
  merged_files: number;
}

export interface AppendMergeOutcome {
  summary: DocumentSummary;
  report: MergeReport;
}

export type SplitMode =
  | { PagesPerFile: { pages_per_file: number } }
  | { MaxBytes: { max_bytes: number } }
  | 'ByTopLevelBookmarks'
  | { CustomRanges: { ranges: string[] } };

export interface SplitFileEntry {
  path: string;
  start_page: number;
  end_page: number;
  page_count: number;
  bytes_written: number;
  bookmark_title: string | null;
}

export interface SplitReport {
  output_dir: string;
  files: SplitFileEntry[];
}

export type StandardPageSize =
  | 'A4'
  | 'A3'
  | 'A5'
  | 'Letter'
  | 'Legal'
  | 'MatchCurrent'
  | { Custom: { width_pt: number; height_pt: number } };

export type PageOrientation = 'Portrait' | 'Landscape' | 'Preserve';

export type PageRangeFilter =
  | 'All'
  | 'Even'
  | 'Odd'
  | { Range: { start: number; end: number } }
  | { Specific: { pages: number[] } };

export type CropSpec =
  | { Margins: { top_pt: number; bottom_pt: number; left_pt: number; right_pt: number } }
  | { ExplicitBox: { box_pt: [number, number, number, number] } };

export type BatesPosition =
  | 'TopLeft'
  | 'TopCenter'
  | 'TopRight'
  | 'BottomLeft'
  | 'BottomCenter'
  | 'BottomRight';

export interface BatesConfig {
  prefix: string;
  suffix: string;
  digits: number;
  start_number: number;
  position: BatesPosition;
  font_family: string;
  font_size: number;
  color_rgb: [number, number, number];
  margin_x_pt: number;
  margin_y_pt: number;
  page_range: PageRangeFilter;
}

export interface BatesApplyResult {
  pages_stamped: number;
  first_label: string | null;
  last_label: string | null;
  next_number: number;
}

export interface BatesFileEntry {
  input_path: string;
  output_path: string;
  pages_stamped: number;
  first_label: string | null;
  last_label: string | null;
}

export interface BatesBatchReport {
  files: BatesFileEntry[];
  total_pages_stamped: number;
  next_number: number;
}

export interface ScannerDevice {
  id: string;
  name: string;
  manufacturer: string;
  backend: string;
}

export type ScanColorMode = 'Color' | 'Grayscale' | 'BlackWhite';

export interface ScanOptions {
  device_id: string | null;
  dpi: number;
  color_mode: ScanColorMode;
  page_width_mm: number | null;
  page_height_mm: number | null;
}

export interface ReplacePagesOutcome {
  summary: DocumentSummary;
  replaced_count: number;
}

export interface PageOpOutcome {
  summary: DocumentSummary;
  affected_pages: number;
}

export interface BatesSingleOutcome {
  summary: DocumentSummary;
  result: BatesApplyResult;
}

// =========================================================================
// Faz 5 — Açıklamalar, Ölçümler, Damgalar, Ekler, Karşılaştırma & XFDF
// =========================================================================

export type AnnotToolMode =
  | 'none'
  | 'highlight'
  | 'underline'
  | 'strikethrough'
  | 'insertText'
  | 'replaceText'
  | 'stickyNote'
  | 'callout'
  | 'freehand'
  | 'annotLine'
  | 'annotRect'
  | 'annotEllipse'
  | 'annotPolygon'
  | 'annotPolyline'
  | 'measureDistance'
  | 'measurePerimeter'
  | 'measureArea'
  | 'calibrateScale'
  | 'stamp'
  | 'fileAttachment';

export type AnnotationKind =
  | 'Highlight'
  | 'Underline'
  | 'StrikeOut'
  | 'Caret'
  | 'ReplaceText'
  | 'StickyNote'
  | 'Callout'
  | 'FreeText'
  | 'Ink'
  | 'Line'
  | 'Square'
  | 'Circle'
  | 'Polygon'
  | 'PolyLine'
  | 'MeasureDistance'
  | 'MeasurePerimeter'
  | 'MeasureArea'
  | 'Stamp'
  | 'FileAttachment';

export type ReviewState =
  | 'None'
  | 'Accepted'
  | 'Rejected'
  | 'Cancelled'
  | 'Completed';

export type StickyNoteIcon =
  | 'Comment'
  | 'Note'
  | 'Key'
  | 'Help'
  | 'Insert'
  | 'NewParagraph'
  | 'Paragraph';

export type LineEndingStyle =
  | 'None'
  | 'OpenArrow'
  | 'ClosedArrow'
  | 'Butt'
  | 'Circle'
  | 'Square';

export type MeasureUnit = 'Mm' | 'Cm' | 'M' | 'Km' | 'In' | 'Ft' | 'Pt';

export interface PageScaleCalibration {
  scale_label: string;
  unit: MeasureUnit;
  units_per_pt: number;
  precision: number;
}

export type DynamicStampPreset =
  | 'Approved'
  | 'Draft'
  | 'Reviewed'
  | 'Void'
  | 'Urgent'
  | 'ForInfo'
  | 'Copy'
  | 'CustomText';

export interface AnnotationRecord {
  annot_id: [number, number];
  nm: string;
  page_number: number;
  kind: AnnotationKind;
  rect: [number, number, number, number];
  quad_points: [number, number, number, number, number, number, number, number][];
  ink_paths: [number, number][][];
  vertices: [number, number][];
  line_points: [number, number, number, number] | null;
  callout_points: [number, number][];
  color_rgb: [number, number, number];
  interior_rgb: [number, number, number] | null;
  opacity: number;
  border_width: number;
  author: string;
  subject: string;
  contents: string;
  created_date: string;
  modified_date: string;
  state: ReviewState;
  in_reply_to_nm: string | null;
  reply_type: string | null;
  icon_name: string | null;
  stamp_name: string | null;
  measure_value: number | null;
  measure_unit: MeasureUnit | null;
  measure_display: string | null;
  attachment_filename: string | null;
  attachment_size: number | null;
}

export interface TextSpan {
  text: string;
  bbox: [number, number, number, number];
  font_name: string;
  font_size: number;
  is_bold: boolean;
  is_italic: boolean;
}

export interface TextMarkupRequest {
  page_number: number;
  kind: AnnotationKind;
  rect: [number, number, number, number];
  quad_points: [number, number, number, number, number, number, number, number][] | null;
  color_rgb: [number, number, number];
  opacity: number;
  author: string;
  contents: string;
  subject: string | null;
}

export interface StickyNoteRequest {
  page_number: number;
  point: [number, number];
  icon: StickyNoteIcon;
  color_rgb: [number, number, number];
  opacity: number;
  author: string;
  contents: string;
  subject: string | null;
}

export interface CalloutRequest {
  page_number: number;
  callout_points: [number, number][];
  box_rect: [number, number, number, number];
  font_family: string;
  font_size: number;
  color_rgb: [number, number, number];
  interior_rgb: [number, number, number];
  border_width: number;
  opacity: number;
  line_ending: LineEndingStyle;
  author: string;
  contents: string;
  subject: string | null;
}

export interface InkRequest {
  page_number: number;
  paths: [number, number][][];
  color_rgb: [number, number, number];
  border_width: number;
  opacity: number;
  author: string;
  contents: string;
  subject: string | null;
}

export interface ShapeRequest {
  page_number: number;
  kind: AnnotationKind;
  rect: [number, number, number, number] | null;
  line_points: [number, number, number, number] | null;
  vertices: [number, number][];
  line_endings: [LineEndingStyle, LineEndingStyle] | null;
  color_rgb: [number, number, number];
  interior_rgb: [number, number, number] | null;
  border_width: number;
  opacity: number;
  author: string;
  contents: string;
  subject: string | null;
}

export interface UpdateAnnotationRequest {
  page_number: number;
  annot_id: [number, number];
  contents: string | null;
  author: string | null;
  subject: string | null;
  color_rgb: [number, number, number] | null;
  interior_rgb: [number, number, number] | null | undefined;
  opacity: number | null;
  border_width: number | null;
  state: ReviewState | null;
  rect: [number, number, number, number] | null;
}

export interface AnnotationFilter {
  kinds: AnnotationKind[] | null;
  authors: string[] | null;
  states: ReviewState[] | null;
  query: string | null;
  page_number: number | null;
}

export type AnnotationSortBy = 'Page' | 'Author' | 'Kind' | 'ModifiedDate';

export interface DynamicStampRequest {
  page_number: number;
  preset: DynamicStampPreset;
  title_override: string | null;
  reviewer_name: string | null;
  include_datetime: boolean;
  rect: [number, number, number, number];
  color_rgb: [number, number, number] | null;
  opacity: number;
  angle_deg: number;
  author: string;
  contents: string | null;
}

export interface PendingStampConfig {
  mode: 'dynamic' | 'image';
  preset: DynamicStampPreset;
  titleOverride: string;
  reviewerName: string;
  includeDatetime: boolean;
  colorRgb: [number, number, number];
  opacity: number;
  angleDeg: number;
  widthPt: number;
  heightPt: number;
  imagePath: string | null;
}

export type AttachmentScope = 'DocumentLevel' | 'PageAnnotation';

export interface EmbeddedAttachmentInfo {
  filespec_id: [number, number];
  annot_id: [number, number] | null;
  page_number: number | null;
  scope: AttachmentScope;
  filename: string;
  description: string;
  byte_size: number;
  created_date: string;
  mime_type: string;
}

export type CompareSource =
  | { OpenDoc: { doc_id: string } }
  | { FilePath: { path: string } };

export interface CompareOptions {
  case_sensitive: boolean;
  turkish_locale: boolean;
  ignore_whitespace: boolean;
  include_formatting: boolean;
  include_visual_diff: boolean;
  visual_dpi: number;
  pixel_threshold: number;
}

export type TextDiffKind = 'Added' | 'Removed' | 'Modified';

export interface TextDiffItem {
  id: string;
  page_old: number | null;
  page_new: number | null;
  kind: TextDiffKind;
  old_text: string;
  new_text: string;
  old_rects: [number, number, number, number][];
  new_rects: [number, number, number, number][];
}

export interface FormattingDiffItem {
  page_number: number;
  text: string;
  description_tr: string;
  rect: [number, number, number, number];
}

export type PageCompareStatus =
  | 'Identical'
  | 'TextChanged'
  | 'VisualChanged'
  | 'Added'
  | 'Removed';

export interface PageCompareResult {
  page_number: number;
  status: PageCompareStatus;
  text_diffs: TextDiffItem[];
  formatting_diffs: FormattingDiffItem[];
  visual_diff_boxes: [number, number, number, number][];
  visual_diff_ratio: number;
}

export interface CompareReport {
  old_name: string;
  new_name: string;
  old_page_count: number;
  new_page_count: number;
  total_text_changes: number;
  total_formatting_changes: number;
  total_visual_regions: number;
  pages: PageCompareResult[];
}

export interface ComparePageRenderPairBase64 {
  page_number: number;
  old_png_base64: string;
  new_png_base64: string;
  diff_overlay_png_base64: string;
  diff_ratio: number;
}

export type CompareReportFormat = 'Pdf' | 'Html';
export type XfdfImportMode = 'Merge' | 'ReplaceAll';

export interface XfdfImportReport {
  imported_count: number;
  skipped_duplicates: number;
  replies_linked: number;
}

export type CommentSummaryFormat = 'Pdf' | 'Html' | 'Csv';

export interface SummaryExportReport {
  format: CommentSummaryFormat;
  annotation_count: number;
  output_path: string;
}

export interface AnnotMutationOutcome {
  summary: DocumentSummary;
  annotation: AnnotationRecord;
}

export interface AnnotDeleteOutcome {
  summary: DocumentSummary;
  deleted_ids: [number, number][];
}

export interface PageScaleOutcome {
  summary: DocumentSummary;
  calibration: PageScaleCalibration;
}

export interface AttachmentMutationOutcome {
  summary: DocumentSummary;
  attachment: EmbeddedAttachmentInfo;
}

export interface AttachmentDeleteOutcome {
  summary: DocumentSummary;
  deleted: boolean;
}

export interface XfdfImportOutcome {
  summary: DocumentSummary;
  report: XfdfImportReport;
}

// =========================================================================
// Faz 6 — Çift Yönlü Dönüştürme (Office / HTML / Görsel) ve Çevrimdışı OCR
// =========================================================================

export type ConvertExportTarget = 'docx' | 'xlsx' | 'pptx' | 'html' | 'images';

export type ImageExportFormat =
  | 'Png'
  | 'Jpeg'
  | 'TiffSinglePage'
  | 'TiffMultiPage'
  | 'WebP'
  | 'Bmp';

export type XlsxSheetMode = 'OneSheetPerPage' | 'SingleCombinedSheet';

export type PptxExportMode = 'EditableSlides' | 'VisualSlideImages';

export type HtmlExportMode = 'SemanticFlow' | 'FixedVisual';

export type ConvertEnginePreference = 'NativeStandalone' | 'LocalOfficeIfAvailable';

export type PdfPageFitMode =
  | 'FitA4AutoOrient'
  | 'FitA4Portrait'
  | 'FitLetter'
  | 'MatchImageNative';

export interface DocxExportOptions {
  page_range: string | null;
  detect_tables: boolean;
  include_images: boolean;
  preserve_page_breaks: boolean;
}

export interface XlsxExportOptions {
  page_range: string | null;
  sheet_mode: XlsxSheetMode;
  parse_turkish_numbers: boolean;
}

export interface PptxExportOptions {
  page_range: string | null;
  mode: PptxExportMode;
  dpi: number;
}

export interface HtmlExportOptions {
  page_range: string | null;
  mode: HtmlExportMode;
  embed_images_base64: boolean;
  dpi: number;
}

export interface ImageExportOptions {
  format: ImageExportFormat;
  dpi: number;
  jpeg_quality: number;
  page_range: string | null;
}

export interface ToPdfOptions {
  fit_mode: PdfPageFitMode;
  dpi: number;
  margin_pt: number;
  add_bookmarks: boolean;
  engine_preference: ConvertEnginePreference;
}

export interface ConversionReport {
  output_path: string | null;
  format_label: string;
  pages_processed: number;
  items_exported: number;
  bytes_written: number;
  engine_used: string;
  warnings: string[];
}

export interface ImageExportReport {
  output_dir: string;
  files: string[];
  pages_exported: number;
  total_bytes: number;
  format_label: string;
}

export interface ConvertToPdfOutcome {
  summary: DocumentSummary | null;
  report: ConversionReport;
}

export interface LocalOfficeCapabilities {
  libreoffice_path: string | null;
  ms_office_available: boolean;
}

export type OcrLanguage = 'TurEng' | 'Tur' | 'Eng';

export type OcrOutputMode = 'SearchableImage' | 'EditableText';

export interface OcrOptions {
  language: OcrLanguage;
  output_mode: OcrOutputMode;
  dpi: number;
  page_range: string | null;
  deskew: boolean;
  denoise: boolean;
  enhance_contrast: boolean;
  skip_pages_with_existing_text: boolean;
  replace_with_deskewed_image: boolean;
}

export interface OcrEnvironmentStatus {
  tesseract_available: boolean;
  tesseract_version: string | null;
  tessdata_dir: string | null;
  has_tur: boolean;
  has_eng: boolean;
}

export interface OcrReport {
  pages_processed: number;
  pages_skipped: number;
  total_words: number;
  average_confidence: number;
  detected_skew_angles: [number, number][];
  sample_text: string;
}

export interface OcrRunOutcome {
  summary: DocumentSummary;
  report: OcrReport;
}

// --- Faz 7: Sıkıştırma, Düzleştirme, PDF/A, PDF/X ve Ön Kontrol ---

export interface IccEnvironmentStatus {
  srgb_available: boolean;
  cmyk_available: boolean;
  srgb_path: string | null;
  cmyk_path: string | null;
  srgb_name: string | null;
  cmyk_name: string | null;
}

export type ColorRenderingIntent =
  | 'Perceptual'
  | 'RelativeColorimetric'
  | 'Saturation'
  | 'AbsoluteColorimetric';

export type ImageRecompressionMode = 'KeepExisting' | 'Jpeg' | 'FlateLossless';

export interface OptimizeOptions {
  downsample_images: boolean;
  color_target_dpi: number;
  grayscale_target_dpi: number;
  monochrome_target_dpi: number;
  downsample_above_dpi: number;
  image_compression: ImageRecompressionMode;
  jpeg_quality: number;
  remove_unused_fonts: boolean;
  deduplicate_streams: boolean;
  compress_streams: boolean;
  remove_unused_objects: boolean;
  remove_thumbnails: boolean;
  remove_metadata: boolean;
  use_object_streams: boolean;
}

export interface OptimizeReport {
  original_size_bytes: number;
  optimized_size_bytes: number;
  saved_bytes: number;
  reduction_percent: number;
  images_inspected: number;
  images_downsampled: number;
  images_recompressed: number;
  unused_fonts_removed: number;
  duplicate_streams_merged: number;
  streams_compressed: number;
  unused_objects_pruned: number;
  thumbnails_removed: number;
  object_streams_enabled: boolean;
  warnings_tr: string[];
}

export interface OptimizeRunOutcome {
  summary: DocumentSummary;
  report: OptimizeReport;
  saved_path: string | null;
  bytes_written: number | null;
}

export interface FlattenOptions {
  flatten_annotations: boolean;
  flatten_stamps: boolean;
  flatten_form_fields: boolean;
  flatten_ocg_layers: boolean;
  preserve_links: boolean;
  page_range: string | null;
}

export interface FlattenReport {
  pages_modified: number;
  annotations_flattened: number;
  stamps_flattened: number;
  form_fields_flattened: number;
  links_preserved: number;
  ocg_layers_flattened: number;
  acroform_removed: boolean;
  ocproperties_removed: boolean;
}

export interface FlattenRunOutcome {
  summary: DocumentSummary;
  report: FlattenReport;
}

export type PreflightProfile =
  | 'PdfA1b'
  | 'PdfA2b'
  | 'PdfA2u'
  | 'PdfA3b'
  | 'PdfX1a'
  | 'PdfX3'
  | 'PdfX4'
  | 'GeneralPrint';

export type PreflightSeverity = 'Error' | 'Warning' | 'Info';

export type PreflightCategory =
  | 'Fonts'
  | 'Color'
  | 'Transparency'
  | 'Geometry'
  | 'Resolution'
  | 'Standards'
  | 'Interactive';

export interface PreflightIssue {
  rule_id: string;
  severity: PreflightSeverity;
  category: PreflightCategory;
  title_tr: string;
  description_tr: string;
  page_numbers: number[];
  fixable: boolean;
  autofix_hint_tr: string | null;
}

export interface PreflightOptions {
  profile: PreflightProfile;
  min_image_dpi: number;
  require_bleed_box: boolean;
}

export interface PreflightSummary {
  profile: PreflightProfile;
  passed: boolean;
  error_count: number;
  warning_count: number;
  info_count: number;
  total_pages: number;
  fonts_checked: number;
  fonts_embedded: number;
  images_checked: number;
  min_image_dpi: number | null;
  has_transparency: boolean;
  has_cmyk_content: boolean;
  has_rgb_content: boolean;
  has_spot_colors: boolean;
  has_output_intent: boolean;
  output_intent_name: string | null;
  has_xmp_metadata: boolean;
  has_ocg_layers: boolean;
  has_annotations_or_forms: boolean;
  issues: PreflightIssue[];
  checked_at_tr: string;
}

export type PdfAConformance = 'PdfA1b' | 'PdfA2b' | 'PdfA2u' | 'PdfA3b';

export interface PdfAConvertOptions {
  conformance: PdfAConformance;
  flatten_annotations: boolean;
  flatten_form_fields: boolean;
  flatten_ocg_layers: boolean;
  embed_standard_fonts: boolean;
  custom_srgb_icc_path: string | null;
}

export type PdfXConformance = 'PdfX1a' | 'PdfX3' | 'PdfX4';

export interface PdfXConvertOptions {
  conformance: PdfXConformance;
  rendering_intent: ColorRenderingIntent;
  convert_rgb_to_cmyk: boolean;
  flatten_transparency: boolean;
  flatten_annotations_and_forms: boolean;
  bleed_mm: number;
  output_condition_id: string;
  custom_cmyk_icc_path: string | null;
}

export interface StandardConversionReport {
  standard_label_tr: string;
  output_path: string | null;
  bytes_written: number | null;
  fonts_embedded: number;
  images_converted_to_cmyk: number;
  vector_streams_converted_to_cmyk: number;
  transparency_items_flattened: number;
  trim_bleed_pages_updated: number;
  actions_applied_tr: string[];
  preflight_after: PreflightSummary;
}

export interface StandardConvertOutcome {
  summary: DocumentSummary;
  report: StandardConversionReport;
}

// ---------- Faz 8: Etkileşimli Formlar, JS Hesaplama ve Veri Yönetimi ----------

export type FormFieldKind = 'Text' | 'Checkbox' | 'Radio' | 'Dropdown' | 'ListBox';

export type FormToolMode = 'none' | FormFieldKind;

export type FormTextAlign = 'Left' | 'Center' | 'Right';

export type CalcOp = 'Sum' | 'Product' | 'Average' | 'Min' | 'Max';

export type CalculationSpec =
  | 'None'
  | {
      Preset: {
        op: CalcOp;
        source_fields: string[];
        decimal_places: number;
        turkish_format: boolean;
      };
    }
  | {
      CustomJs: {
        script: string;
      };
    };

export type FieldFormatKind =
  | 'None'
  | 'NumberTr'
  | 'NumberEn'
  | 'CurrencyTry'
  | 'Percent'
  | 'DateTr'
  | 'DateIso'
  | 'Email'
  | 'TurkishTcKimlik'
  | 'Regex';

export interface ValidationSpec {
  format: FieldFormatKind;
  min_number: number | null;
  max_number: number | null;
  pattern: string | null;
  custom_js: string | null;
  custom_error_tr: string | null;
}

export type VisibilityOp =
  | 'Equals'
  | 'NotEquals'
  | 'Contains'
  | 'NotEmpty'
  | 'IsEmpty'
  | 'GreaterThan'
  | 'LessThan'
  | 'Checked'
  | 'Unchecked';

export type VisibilityAction = 'ShowWhenMatched' | 'HideWhenMatched';

export interface VisibilityRule {
  trigger_field: string;
  op: VisibilityOp;
  target_value: string;
  action: VisibilityAction;
}

export interface FormFieldRecord {
  widget_id: [number, number];
  page_number: number;
  kind: FormFieldKind;
  name: string;
  tooltip: string;
  value: string;
  default_value: string;
  export_value: string;
  rect: [number, number, number, number];
  options: string[];
  required: boolean;
  read_only: boolean;
  multiline: boolean;
  hidden: boolean;
  align: FormTextAlign;
  font_family: string;
  font_size: number;
  text_rgb: [number, number, number];
  border_rgb: [number, number, number] | null;
  fill_rgb: [number, number, number] | null;
  calculation: CalculationSpec;
  validation: ValidationSpec;
  visibility_rule: VisibilityRule | null;
}

export interface CreateFormFieldRequest {
  page_number: number;
  kind: FormFieldKind;
  name: string;
  tooltip: string;
  rect: [number, number, number, number];
  default_value: string;
  export_value: string;
  options: string[];
  required: boolean;
  read_only: boolean;
  multiline: boolean;
  align: FormTextAlign;
  font_family: string;
  font_size: number;
}

export interface UpdateFormFieldRequest {
  widget_id: [number, number];
  name: string | null;
  tooltip: string | null;
  rect: [number, number, number, number] | null;
  value: string | null;
  default_value: string | null;
  export_value: string | null;
  options: string[] | null;
  required: boolean | null;
  read_only: boolean | null;
  multiline: boolean | null;
  hidden: boolean | null;
  align: FormTextAlign | null;
  font_family: string | null;
  font_size: number | null;
  calculation: CalculationSpec | null;
  validation: ValidationSpec | null;
  visibility_rule: VisibilityRule | null | undefined;
}

export interface FieldValidationResult {
  field_name: string;
  valid: boolean;
  message_tr: string | null;
}

export interface FormRecalcReport {
  fields: FormFieldRecord[];
  validations: FieldValidationResult[];
  updated_calculated_fields: string[];
  visibility_changed_fields: string[];
  js_warnings_tr: string[];
}

export interface JsPreviewResult {
  success: boolean;
  value_str: string;
  accepted: boolean;
  display_hidden: boolean | null;
  steps_executed: number;
  error_tr: string | null;
}

export interface DetectedFieldCandidate {
  page_number: number;
  kind: FormFieldKind;
  suggested_name: string;
  suggested_label: string;
  rect: [number, number, number, number];
  suggested_format: FieldFormatKind;
  confidence: number;
}

export type FormDataFormat = 'Xfdf' | 'Fdf' | 'Xml' | 'Csv';

export interface FormImportReport {
  format: FormDataFormat;
  fields_imported: number;
  fields_unmatched: number;
  unmatched_names: string[];
  warnings_tr: string[];
}

export type FormAggregateFormat = 'Xlsx' | 'Csv';

export interface FormAggregateOptions {
  format: FormAggregateFormat;
  parse_turkish_numbers: boolean;
  csv_delimiter: string;
  include_source_filename: boolean;
}

export interface FormAggregationReport {
  files_processed: number;
  files_skipped: number;
  columns_count: number;
  rows_exported: number;
  bytes_written: number;
  output_path: string;
  warnings_tr: string[];
}

export interface FormMutateOutcome {
  summary: DocumentSummary;
  fields: FormFieldRecord[];
}

export interface FormRecalcOutcome {
  summary: DocumentSummary;
  report: FormRecalcReport;
}

export interface FormImportOutcome {
  summary: DocumentSummary;
  report: FormImportReport;
  fields: FormFieldRecord[];
}

// ---------- Faz 9: Çevrimdışı Sesli Okuma (TTS) ve PDF/UA Erişilebilirlik ----------

export interface TtsVoice {
  id: string;
  name: string;
  lang: string;
  gender: string;
  backend: string;
}

export interface TtsSpeakRequest {
  text: string;
  voice_id: string | null;
  lang: string;
  rate: number;
  volume: number;
}

export type StructRole =
  | 'Document'
  | 'Part'
  | 'Sect'
  | 'H1'
  | 'H2'
  | 'H3'
  | 'H4'
  | 'P'
  | 'L'
  | 'LI'
  | 'Table'
  | 'TR'
  | 'TH'
  | 'TD'
  | 'Figure'
  | 'Formula'
  | 'Caption'
  | 'Link'
  | 'Form'
  | 'Span'
  | 'Artifact';

export interface StructTagNode {
  id: string;
  object_id: [number, number] | null;
  role: StructRole;
  page_number: number | null;
  text_preview: string;
  alt_text: string | null;
  actual_text: string | null;
  lang: string | null;
  mcid: number | null;
  bbox: [number, number, number, number] | null;
  children: StructTagNode[];
}

export interface ReadingOrderSentence {
  index: number;
  page_number: number;
  text: string;
  detected_lang: string;
  role: StructRole;
  rects: [number, number, number, number][];
}

export type AccessibilitySeverity = 'Error' | 'Warning' | 'Info' | 'Pass';

export type AccessibilityCategory =
  | 'DocumentMeta'
  | 'Language'
  | 'StructureTree'
  | 'Headings'
  | 'ImagesAltText'
  | 'Tables'
  | 'Forms'
  | 'Links'
  | 'FontsUnicode'
  | 'ReadingOrder';

export interface AccessibilityIssue {
  rule_id: string;
  clause_pdf_ua: string;
  severity: AccessibilitySeverity;
  category: AccessibilityCategory;
  title_tr: string;
  description_tr: string;
  page_numbers: number[];
  fixable: boolean;
  fix_hint_tr: string | null;
}

export interface AccessibilityReport {
  passed: boolean;
  score_percent: number;
  pdf_ua_identifier_present: boolean;
  marked_tagged: boolean;
  has_struct_tree: boolean;
  display_doc_title: boolean;
  document_lang: string | null;
  document_title: string | null;
  total_tags: number;
  figures_count: number;
  figures_missing_alt: number;
  headings_count: number;
  tables_count: number;
  forms_count: number;
  forms_missing_tooltip: number;
  error_count: number;
  warning_count: number;
  pass_count: number;
  issues: AccessibilityIssue[];
  checked_at_tr: string;
}

export interface AutoTagOptions {
  document_lang: string;
  document_title: string | null;
  mark_pdf_ua_xmp: boolean;
  set_display_doc_title: boolean;
  overwrite_existing: boolean;
}

export interface TagUpdateRequest {
  object_id: [number, number];
  role: StructRole | null;
  alt_text: string | null | undefined;
  actual_text: string | null | undefined;
  lang: string | null | undefined;
}

export interface AddTagRequest {
  parent_object_id: [number, number] | null;
  role: StructRole;
  page_number: number;
  text_preview: string;
  alt_text: string | null;
  lang: string | null;
  bbox: [number, number, number, number] | null;
}

export interface StructureMutateOutcome {
  summary: DocumentSummary;
  tags: StructTagNode[];
}

export interface AccessibilityFixOutcome {
  summary: DocumentSummary;
  report: AccessibilityReport;
  tags: StructTagNode[];
}







