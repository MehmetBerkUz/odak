import { beforeEach, describe, expect, it } from 'vitest';
import {
  computePolygonAreaPt2,
  computePolylineLengthPt,
  defaultUnitsPerPt,
  filterAnnotationsClient,
  formatMeasureValueTr,
  formatNumberTr,
  formatPdfDateTr,
  groupAnnotationsWithReplies,
  sortAnnotationsTr,
  viewportNormPointToPdf,
} from '../lib/annotHelpers';
import { hexToRgb, rgbToHex } from '../components/AnnotateRibbonGroup';
import { formatByteSizeTr } from '../components/sidebar/AttachmentsPanel';
import { TR } from '../i18n/tr';
import { useWorkspaceStore } from '../state/workspaceStore';
import type {
  AnnotationFilter,
  AnnotationKind,
  AnnotationRecord,
  PageGeometry,
} from '../types/pdf';

const EMPTY_FILTER: AnnotationFilter = {
  kinds: null,
  authors: null,
  states: null,
  query: null,
  page_number: null,
};

let seq = 0;
function rec(partial: Partial<AnnotationRecord>): AnnotationRecord {
  seq += 1;
  return {
    annot_id: [seq, 0],
    nm: `nm-${seq}`,
    page_number: 1,
    kind: 'StickyNote',
    rect: [0, 0, 10, 10],
    quad_points: [],
    ink_paths: [],
    vertices: [],
    line_points: null,
    callout_points: [],
    color_rgb: [1, 1, 0],
    interior_rgb: null,
    opacity: 1,
    border_width: 1,
    author: 'Yerel Kullanıcı',
    subject: '',
    contents: '',
    created_date: "D:20261218101500+03'00'",
    modified_date: "D:20261218101500+03'00'",
    state: 'None',
    in_reply_to_nm: null,
    reply_type: null,
    icon_name: null,
    stamp_name: null,
    measure_value: null,
    measure_unit: null,
    measure_display: null,
    attachment_filename: null,
    attachment_size: null,
    ...partial,
  };
}

const A4: PageGeometry = {
  page_number: 1,
  media_box: [0, 0, 595, 842],
  crop_box: [0, 0, 595, 842],
  trim_box: null,
  bleed_box: null,
  rotation: 0,
  width_pt: 595,
  height_pt: 842,
};

describe('Faz 5 — ölçüm ve Türkçe sayı biçimlendirme', () => {
  it('Türkçe ondalık virgül ve binlik nokta kullanır', () => {
    expect(formatNumberTr(1234.567, 2)).toBe('1.234,57');
    expect(formatNumberTr(-0.5, 1)).toBe('-0,5');
    expect(formatMeasureValueTr(12.345, 'M', false, 2)).toBe('12,35 m');
    expect(formatMeasureValueTr(3.5, 'Cm', true, 1)).toBe('3,5 cm²');
    expect(formatMeasureValueTr(2, 'In', false, 0)).toBe('2 inç');
  });

  it('çoklu çizgi uzunluğunu ve çokgen alanını doğru hesaplar', () => {
    expect(computePolylineLengthPt([[0, 0], [3, 4], [3, 10]])).toBeCloseTo(11);
    expect(computePolylineLengthPt([[5, 5]])).toBe(0);
    expect(computePolygonAreaPt2([[0, 0], [10, 0], [10, 5], [0, 5]])).toBeCloseTo(50);
    // Saat yönü / ters yön aynı mutlak alanı verir
    expect(computePolygonAreaPt2([[0, 5], [10, 5], [10, 0], [0, 0]])).toBeCloseTo(50);
    // 72 pt = 1 inç = 25,4 mm
    expect(72 * defaultUnitsPerPt('Mm')).toBeCloseTo(25.4);
  });

  it('görüntü koordinatını sayfa döndürmesini dikkate alarak PDF noktasına çevirir', () => {
    expect(viewportNormPointToPdf(0, 0, A4)).toEqual([0, 842]);
    expect(viewportNormPointToPdf(1, 1, A4)).toEqual([595, 0]);
    const [x, y] = viewportNormPointToPdf(0.5, 0.25, A4);
    expect(x).toBeCloseTo(297.5);
    expect(y).toBeCloseTo(631.5);
    const rotated: PageGeometry = { ...A4, rotation: 90 };
    // 90° döndürülmüş sayfada görünür sol-üst köşe PDF sol-alt köşesidir
    expect(viewportNormPointToPdf(0, 0, rotated)).toEqual([0, 0]);
  });
});

describe('Faz 5 — açıklama filtreleme, sıralama ve yanıt dizileri', () => {
  it('Türkçe i/İ ve ı/I harflerini birbirinden ayrı tutarak arar', () => {
    const items = [
      rec({ contents: 'İSTANBUL şubesi onayı' }),
      rec({ contents: 'ISPARTA raporu' }),
      rec({ contents: 'Kırmızı çizgi' }),
    ];
    const q = (query: string) =>
      filterAnnotationsClient(items, { ...EMPTY_FILTER, query }).map((r) => r.contents);

    expect(q('istanbul')).toEqual(['İSTANBUL şubesi onayı']);
    expect(q('ısparta')).toEqual(['ISPARTA raporu']);
    // "isparta" (noktalı i) Türkçe kurallarına göre "ISPARTA" ile eşleşmez
    expect(q('isparta')).toEqual([]);
    expect(q('KIRMIZI')).toEqual(['Kırmızı çizgi']);
    expect(q('ŞUBESİ')).toEqual(['İSTANBUL şubesi onayı']);
  });

  it('tür, durum, yazar ve sayfa filtrelerini birleştirir', () => {
    const items = [
      rec({ kind: 'Highlight', author: 'Ayşe', state: 'Accepted', page_number: 2 }),
      rec({ kind: 'Highlight', author: 'İlker', state: 'None', page_number: 2 }),
      rec({ kind: 'StickyNote', author: 'Ayşe', state: 'Accepted', page_number: 3 }),
    ];
    const out = filterAnnotationsClient(items, {
      ...EMPTY_FILTER,
      kinds: ['Highlight'],
      authors: ['ayşe'],
      states: ['Accepted'],
      page_number: 2,
    });
    expect(out).toHaveLength(1);
    expect(out[0].author).toBe('Ayşe');
    const byIlker = filterAnnotationsClient(items, { ...EMPTY_FILTER, authors: ['ilker'] });
    expect(byIlker.map((r) => r.author)).toEqual(['İlker']);
  });

  it('yanıtları üst açıklamalarına göre gruplar', () => {
    const parent = rec({ contents: 'Ana yorum' });
    const reply1 = rec({ contents: 'Katılıyorum', in_reply_to_nm: parent.nm });
    const reply2 = rec({ contents: 'Düzeltildi', in_reply_to_nm: parent.nm });
    const orphan = rec({ contents: 'Yetim yanıt', in_reply_to_nm: 'bulunmayan' });
    const { roots, repliesByParentNm } = groupAnnotationsWithReplies([
      parent,
      reply1,
      reply2,
      orphan,
    ]);
    expect(roots.map((r) => r.contents)).toEqual(['Ana yorum', 'Yetim yanıt']);
    expect(repliesByParentNm[parent.nm].map((r) => r.contents)).toEqual([
      'Katılıyorum',
      'Düzeltildi',
    ]);
  });

  it('yazarları Türkçe alfabeye göre sıralar ve tarih/sayfa sıralaması yapar', () => {
    const kindLabel = (k: AnnotationKind) => TR.annot.kinds[k];
    const items = [
      rec({ author: 'Zeynep', page_number: 3, modified_date: 'D:20260101090000' }),
      rec({ author: 'Çağrı', page_number: 1, modified_date: 'D:20261201090000' }),
      rec({ author: 'Ceren', page_number: 2, modified_date: 'D:20260601090000' }),
      rec({ author: 'İpek', page_number: 1, modified_date: 'D:20250101090000' }),
      rec({ author: 'Ilgın', page_number: 2, modified_date: 'D:20240101090000' }),
    ];
    expect(sortAnnotationsTr(items, 'Author', kindLabel).map((r) => r.author)).toEqual([
      'Ceren',
      'Çağrı',
      'Ilgın',
      'İpek',
      'Zeynep',
    ]);
    expect(sortAnnotationsTr(items, 'ModifiedDate', kindLabel).map((r) => r.author)[0]).toBe(
      'Çağrı',
    );
    expect(sortAnnotationsTr(items, 'Page', kindLabel).map((r) => r.page_number)).toEqual([
      1, 1, 2, 2, 3,
    ]);
  });

  it('PDF tarihlerini GG.AA.YYYY SS:dd biçiminde gösterir', () => {
    expect(formatPdfDateTr("D:20261218143005+03'00'")).toBe('18.12.2026 14:30');
    expect(formatPdfDateTr('D:20260305')).toBe('05.03.2026');
    expect(formatPdfDateTr('')).toBe('');
  });

  it('renk ve bayt boyutu dönüştürücüleri doğru çalışır', () => {
    expect(rgbToHex([1, 0.5, 0])).toBe('#ff8000');
    const rgb = hexToRgb('#ff8000');
    expect(rgb?.[0]).toBeCloseTo(1);
    expect(rgb?.[1]).toBeCloseTo(128 / 255);
    expect(hexToRgb('kırmızı')).toBeNull();
    expect(formatByteSizeTr(512)).toBe('512 B');
    expect(formatByteSizeTr(1536)).toBe('1,5 KB');
    expect(formatByteSizeTr(5 * 1024 * 1024)).toBe('5,00 MB');
  });
});

describe('Faz 5 — çalışma alanı durumu', () => {
  beforeEach(() => {
    useWorkspaceStore.setState({
      annotTool: 'none',
      editTool: 'none',
      selectedAnnotId: null,
      stampDialogOpen: false,
      compareModalOpen: false,
      commentSummaryDialogOpen: false,
      scaleCalibrationDialogOpen: false,
      calibrationSegment: null,
    });
    useWorkspaceStore.getState().resetAnnotFilter();
  });

  it('açıklama aracı ile düzenleme aracı birbirini dışlar', () => {
    const s = useWorkspaceStore.getState();
    s.setEditTool('editText');
    expect(useWorkspaceStore.getState().editTool).toBe('editText');

    s.setAnnotTool('highlight');
    expect(useWorkspaceStore.getState().annotTool).toBe('highlight');
    expect(useWorkspaceStore.getState().editTool).toBe('none');

    s.setEditTool('addText');
    expect(useWorkspaceStore.getState().annotTool).toBe('none');

    // Aynı araca ikinci tıklama aracı kapatır
    s.setAnnotTool('measureArea');
    s.setAnnotTool('measureArea');
    expect(useWorkspaceStore.getState().annotTool).toBe('none');
  });

  it('stil değerlerini güvenli aralıklara sınırlar', () => {
    const s = useWorkspaceStore.getState();
    s.setAnnotOpacity(3);
    expect(useWorkspaceStore.getState().annotOpacity).toBe(1);
    s.setAnnotOpacity(0);
    expect(useWorkspaceStore.getState().annotOpacity).toBe(0.05);
    s.setAnnotBorderWidth(100);
    expect(useWorkspaceStore.getState().annotBorderWidth).toBe(20);
    s.setAnnotAuthor('Şükrü Öztürk');
    expect(useWorkspaceStore.getState().annotAuthor).toBe('Şükrü Öztürk');
  });

  it('diyalog ve filtre durumlarını yönetir', () => {
    const s = useWorkspaceStore.getState();
    s.openScaleCalibrationDialog([
      [0, 0],
      [100, 0],
    ]);
    let st = useWorkspaceStore.getState();
    expect(st.scaleCalibrationDialogOpen).toBe(true);
    expect(st.calibrationSegment).toEqual([
      [0, 0],
      [100, 0],
    ]);
    s.closeScaleCalibrationDialog();
    st = useWorkspaceStore.getState();
    expect(st.scaleCalibrationDialogOpen).toBe(false);

    s.setStampDialogOpen(true);
    s.setCompareModalOpen(true);
    s.setCommentSummaryDialogOpen(true);
    st = useWorkspaceStore.getState();
    expect([st.stampDialogOpen, st.compareModalOpen, st.commentSummaryDialogOpen]).toEqual([
      true,
      true,
      true,
    ]);

    s.setAnnotFilter({ query: 'İzmir', kinds: ['Highlight'] });
    s.setAnnotFilter({ states: ['Accepted'] });
    st = useWorkspaceStore.getState();
    expect(st.annotFilter.query).toBe('İzmir');
    expect(st.annotFilter.kinds).toEqual(['Highlight']);
    expect(st.annotFilter.states).toEqual(['Accepted']);
    s.resetAnnotFilter();
    st = useWorkspaceStore.getState();
    expect(st.annotFilter.kinds).toBeNull();
    expect(st.annotFilter.states).toBeNull();

    s.setPendingStampConfig({ preset: 'Draft', reviewerName: 'Gülşen' });
    st = useWorkspaceStore.getState();
    expect(st.pendingStampConfig.preset).toBe('Draft');
    expect(st.pendingStampConfig.reviewerName).toBe('Gülşen');
  });
});
