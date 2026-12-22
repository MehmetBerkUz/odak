import { beforeEach, describe, expect, it } from 'vitest';
import {
  classifyConvertibleExtension,
  convertibleKindLabelTr,
  defaultExportFilename,
  formatOcrConfidenceTr,
  ocrLanguageLabelTr,
  parseConvertPageRangePreview,
} from '../lib/convertHelpers';
import { useWorkspaceStore } from '../state/workspaceStore';

describe('Faz 6 — dönüştürme yardımcıları ve sayfa aralığı ön izlemesi', () => {
  it('dosya uzantılarını Türkçe etiketlerle sınıflandırır', () => {
    expect(classifyConvertibleExtension('C:\\Raporlar\\Şartname.DOCX')).toBe('word');
    expect(classifyConvertibleExtension('tablo.xlsx')).toBe('excel');
    expect(classifyConvertibleExtension('sunum.pptx')).toBe('powerpoint');
    expect(classifyConvertibleExtension('sayfa.html')).toBe('html');
    expect(classifyConvertibleExtension('sayfa.htm')).toBe('html');
    expect(classifyConvertibleExtension('tarama.tiff')).toBe('image');
    expect(classifyConvertibleExtension('not.md')).toBe('text');
    expect(classifyConvertibleExtension('belge.pdf')).toBe('pdf');
    expect(classifyConvertibleExtension('arsiv.bin')).toBe('unknown');

    expect(convertibleKindLabelTr('word')).toBe('Word');
    expect(convertibleKindLabelTr('image')).toBe('Görsel');
  });

  it('OCR güven puanını Türkçe ondalık virgülüyle biçimlendirir', () => {
    expect(formatOcrConfidenceTr(94.54)).toBe('%94,5');
    expect(formatOcrConfidenceTr(0)).toBe('%0,0');
    expect(formatOcrConfidenceTr(-5)).toBe('%0,0');
    expect(formatOcrConfidenceTr(120)).toBe('%100,0');
    expect(ocrLanguageLabelTr('TurEng')).toBe('Türkçe + İngilizce');
    expect(ocrLanguageLabelTr('Tur')).toBe('Türkçe');
    expect(ocrLanguageLabelTr('Eng')).toBe('İngilizce');
  });

  it('sayfa aralığı ifadesini doğrular ve sınır dışı/ters aralıkları reddeder', () => {
    expect(parseConvertPageRangePreview('', 4)).toEqual({
      valid: true,
      pages: [1, 2, 3, 4],
    });
    expect(parseConvertPageRangePreview('1-2, 4, 2', 5)).toEqual({
      valid: true,
      pages: [1, 2, 4],
    });
    expect(parseConvertPageRangePreview('4-2', 5).valid).toBe(false);
    expect(parseConvertPageRangePreview('1, 9', 5).valid).toBe(false);
    expect(parseConvertPageRangePreview('abc', 5).valid).toBe(false);
    expect(parseConvertPageRangePreview('1', 0).valid).toBe(false);
  });

  it('hedef biçime göre varsayılan dışa aktarma dosya adlarını oluşturur', () => {
    expect(defaultExportFilename('İstanbul Raporu.pdf', 'docx')).toBe('İstanbul Raporu.docx');
    expect(defaultExportFilename('Tablo.pdf', 'xlsx')).toBe('Tablo.xlsx');
    expect(defaultExportFilename('Sunum.pdf', 'pptx')).toBe('Sunum.pptx');
    expect(defaultExportFilename('Belge.pdf', 'html')).toBe('Belge.html');
    expect(defaultExportFilename('Tarama.pdf', 'images', 'TiffMultiPage')).toBe('Tarama.tif');
    expect(defaultExportFilename('Tarama.pdf', 'images', 'Jpeg')).toBe('Tarama.jpg');
    expect(defaultExportFilename('Tarama.pdf', 'images', 'WebP')).toBe('Tarama.webp');
  });
});

describe('Faz 6 — çalışma alanı dönüştürme ve OCR iletişim kutusu durumları', () => {
  beforeEach(() => {
    useWorkspaceStore.setState({
      exportConvertDialogOpen: false,
      exportConvertTarget: 'docx',
      fromFilesDialogOpen: false,
      ocrDialogOpen: false,
      convertBusy: false,
    });
  });

  it('dışa aktarma, dosyadan PDF ve OCR diyalog durumlarını açıp kapatır', () => {
    const store = useWorkspaceStore.getState();

    store.openExportConvertDialog('xlsx');
    let st = useWorkspaceStore.getState();
    expect(st.exportConvertDialogOpen).toBe(true);
    expect(st.exportConvertTarget).toBe('xlsx');

    store.openExportConvertDialog('images');
    st = useWorkspaceStore.getState();
    expect(st.exportConvertTarget).toBe('images');

    store.closeExportConvertDialog();
    expect(useWorkspaceStore.getState().exportConvertDialogOpen).toBe(false);

    store.setFromFilesDialogOpen(true);
    expect(useWorkspaceStore.getState().fromFilesDialogOpen).toBe(true);
    store.setFromFilesDialogOpen(false);
    expect(useWorkspaceStore.getState().fromFilesDialogOpen).toBe(false);

    store.setOcrDialogOpen(true);
    expect(useWorkspaceStore.getState().ocrDialogOpen).toBe(true);
    store.setOcrDialogOpen(false);
    expect(useWorkspaceStore.getState().ocrDialogOpen).toBe(false);
  });
});
