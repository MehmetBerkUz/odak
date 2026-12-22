import React, { useEffect, useMemo, useRef, useState } from 'react';
import { Calculator, Check, Trash2 } from 'lucide-react';
import { TR } from '../../i18n/tr';
import { pdfRectToViewportRect, viewportNormToPdfRect } from '../../lib/bookmarksTree';
import { formFieldKindLabelTr, validateFieldValuePreviewTr } from '../../lib/formHelpers';
import { useWorkspaceStore } from '../../state/workspaceStore';
import type {
  FormFieldKind,
  FormFieldRecord,
  FormTextAlign,
  PageGeometry,
} from '../../types/pdf';

interface CanvasFormOverlayProps {
  pageNumber: number;
  geom?: PageGeometry;
  isPrimary: boolean;
}

interface DrawRectState {
  startX: number;
  startY: number;
  currX: number;
  currY: number;
}

interface WidgetDragState {
  widgetId: [number, number];
  op: 'move' | 'resize';
  startClientX: number;
  startClientY: number;
  initVx0: number;
  initVy0: number;
  initVx1: number;
  initVy1: number;
  dvx: number;
  dvy: number;
}

function widgetKey(id: [number, number]): string {
  return `${id[0]}:${id[1]}`;
}

function defaultFieldPrefix(kind: FormFieldKind): string {
  switch (kind) {
    case 'Text':
      return 'metin_alani';
    case 'Checkbox':
      return 'onay_kutusu';
    case 'Radio':
      return 'radyo_secenek';
    case 'Dropdown':
      return 'acilir_liste';
    case 'ListBox':
      return 'liste_kutusu';
  }
}

export const CanvasFormOverlay: React.FC<CanvasFormOverlayProps> = ({
  pageNumber,
  geom,
  isPrimary,
}) => {
  const {
    editTool,
    annotTool,
    formDesignerMode,
    activeFormTool,
    formFields,
    formValidations,
    selectedFormWidgetId,
    setSelectedFormWidgetId,
    setFormCalcDialogOpen,
    createFormField,
    updateFormField,
    setFormFieldValue,
    deleteFormField,
  } = useWorkspaceStore();

  const overlayRef = useRef<HTMLDivElement | null>(null);
  const [drawRect, setDrawRect] = useState<DrawRectState | null>(null);
  const [widgetDrag, setWidgetDrag] = useState<WidgetDragState | null>(null);
  const widgetDragRef = useRef<WidgetDragState | null>(null);
  widgetDragRef.current = widgetDrag;
  const [draftValues, setDraftValues] = useState<Record<string, string>>({});

  // Seçili alan için üst satır hızlı özellik formu
  const [propName, setPropName] = useState('');
  const [propTooltip, setPropTooltip] = useState('');
  const [propRequired, setPropRequired] = useState(false);
  const [propReadOnly, setPropReadOnly] = useState(false);
  const [propMultiline, setPropMultiline] = useState(false);
  const [propHidden, setPropHidden] = useState(false);
  const [propAlign, setPropAlign] = useState<FormTextAlign>('Left');
  const [propFontSize, setPropFontSize] = useState(11);
  const [propExportValue, setPropExportValue] = useState('Yes');
  const [propOptionsText, setPropOptionsText] = useState('');

  const pageFields = useMemo(
    () => formFields.filter((f) => f.page_number === pageNumber),
    [formFields, pageNumber],
  );

  const selectedField = useMemo(() => {
    if (!selectedFormWidgetId) return null;
    return (
      pageFields.find(
        (f) =>
          f.widget_id[0] === selectedFormWidgetId[0] &&
          f.widget_id[1] === selectedFormWidgetId[1],
      ) ?? null
    );
  }, [pageFields, selectedFormWidgetId]);

  useEffect(() => {
    const next: Record<string, string> = {};
    for (const f of formFields) {
      next[widgetKey(f.widget_id)] = f.value;
    }
    setDraftValues(next);
  }, [formFields]);

  useEffect(() => {
    if (!selectedField) return;
    setPropName(selectedField.name);
    setPropTooltip(selectedField.tooltip);
    setPropRequired(selectedField.required);
    setPropReadOnly(selectedField.read_only);
    setPropMultiline(selectedField.multiline);
    setPropHidden(selectedField.hidden);
    setPropAlign(selectedField.align);
    setPropFontSize(selectedField.font_size);
    setPropExportValue(selectedField.export_value);
    setPropOptionsText(selectedField.options.join(', '));
  }, [selectedField]);

  // Tasarımcı modunda sürükle-taşı veya boyutlandırma dinleyicileri
  const isWidgetDragging = Boolean(widgetDrag);
  useEffect(() => {
    if (!isWidgetDragging || !geom) return;
    const onMove = (e: PointerEvent) => {
      const cur = widgetDragRef.current;
      const box = overlayRef.current?.getBoundingClientRect();
      if (!cur || !box || box.width === 0 || box.height === 0) return;
      const dvx = (e.clientX - cur.startClientX) / box.width;
      const dvy = (e.clientY - cur.startClientY) / box.height;
      const updated = { ...cur, dvx, dvy };
      widgetDragRef.current = updated;
      setWidgetDrag(updated);
    };
    const onUp = () => {
      const cur = widgetDragRef.current;
      widgetDragRef.current = null;
      setWidgetDrag(null);
      if (!cur) return;
      if (Math.abs(cur.dvx) < 0.002 && Math.abs(cur.dvy) < 0.002) {
        return;
      }
      let vx0 = cur.initVx0;
      let vy0 = cur.initVy0;
      let vx1 = cur.initVx1;
      let vy1 = cur.initVy1;
      if (cur.op === 'move') {
        vx0 += cur.dvx;
        vx1 += cur.dvx;
        vy0 += cur.dvy;
        vy1 += cur.dvy;
      } else {
        vx1 = Math.max(vx0 + 0.015, vx1 + cur.dvx);
        vy1 = Math.max(vy0 + 0.015, vy1 + cur.dvy);
      }
      const nextPdfRect = viewportNormToPdfRect(vx0, vy0, vx1, vy1, geom);
      void updateFormField({
        widget_id: cur.widgetId,
        name: null,
        tooltip: null,
        rect: nextPdfRect,
        value: null,
        default_value: null,
        export_value: null,
        options: null,
        required: null,
        read_only: null,
        multiline: null,
        hidden: null,
        align: null,
        font_family: null,
        font_size: null,
        calculation: null,
        validation: null,
        visibility_rule: undefined,
      });
    };
    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
    return () => {
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
    };
  }, [isWidgetDragging, geom, updateFormField]);

  if (!geom) return null;

  const isFillMode =
    !formDesignerMode && editTool === 'none' && annotTool === 'none';
  const canDrawNew =
    isPrimary && formDesignerMode && activeFormTool !== 'none';

  const getNormPoint = (e: React.PointerEvent<HTMLDivElement>): [number, number] | null => {
    const rect = overlayRef.current?.getBoundingClientRect();
    if (!rect || rect.width === 0 || rect.height === 0) return null;
    const x = Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width));
    const y = Math.max(0, Math.min(1, (e.clientY - rect.top) / rect.height));
    return [x, y];
  };

  const handleOverlayPointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!canDrawNew || e.button !== 0) return;
    if ((e.target as HTMLElement).closest('[data-form-ui="true"]')) return;
    const pt = getNormPoint(e);
    if (!pt) return;
    e.stopPropagation();
    setDrawRect({ startX: pt[0], startY: pt[1], currX: pt[0], currY: pt[1] });
  };

  const handleOverlayPointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!drawRect) return;
    const pt = getNormPoint(e);
    if (!pt) return;
    setDrawRect((prev) => (prev ? { ...prev, currX: pt[0], currY: pt[1] } : null));
  };

  const handleOverlayPointerUp = async () => {
    if (!drawRect || !isPrimary || !formDesignerMode || activeFormTool === 'none') return;
    const cur = drawRect;
    setDrawRect(null);

    const wNorm = Math.abs(cur.currX - cur.startX);
    const hNorm = Math.abs(cur.currY - cur.startY);
    let pdfRect: [number, number, number, number];

    if (wNorm < 0.015 && hNorm < 0.015) {
      // Tek tıklamada tür için uygun varsayılan boyut
      const clickRect = viewportNormToPdfRect(cur.startX, cur.startY, cur.startX, cur.startY, geom);
      const cx = clickRect[0];
      const cy = clickRect[3];
      const defW =
        activeFormTool === 'Checkbox' || activeFormTool === 'Radio'
          ? 16
          : activeFormTool === 'ListBox'
            ? 150
            : 145;
      const defH =
        activeFormTool === 'Checkbox' || activeFormTool === 'Radio'
          ? 16
          : activeFormTool === 'ListBox'
            ? 68
            : 22;
      pdfRect = [cx, Math.max(8, cy - defH), cx + defW, cy];
    } else {
      pdfRect = viewportNormToPdfRect(
        cur.startX,
        cur.startY,
        cur.currX,
        cur.currY,
        geom,
      );
    }

    const prefix = defaultFieldPrefix(activeFormTool);
    let idx = formFields.length + 1;
    let uniqueName = `${prefix}_${idx}`;
    const existingLower = new Set(formFields.map((f) => f.name.toLocaleLowerCase('tr-TR')));
    while (existingLower.has(uniqueName.toLocaleLowerCase('tr-TR'))) {
      idx += 1;
      uniqueName = `${prefix}_${idx}`;
    }

    await createFormField({
      page_number: pageNumber,
      kind: activeFormTool,
      name: uniqueName,
      tooltip: '',
      rect: pdfRect,
      default_value: '',
      export_value: activeFormTool === 'Radio' ? `Secenek_${idx}` : 'Evet',
      options:
        activeFormTool === 'Dropdown' || activeFormTool === 'ListBox'
          ? ['Seçenek 1', 'Seçenek 2', 'Seçenek 3']
          : [],
      required: false,
      read_only: false,
      multiline: false,
      align: 'Left',
      font_family: 'Liberation Sans',
      font_size: activeFormTool === 'Checkbox' || activeFormTool === 'Radio' ? 10 : 11,
    });
  };

  const handleSaveSelectedProps = async () => {
    if (!selectedField) return;
    const opts = propOptionsText
      .split(',')
      .map((s) => s.trim())
      .filter((s) => s.length > 0);
    await updateFormField({
      widget_id: selectedField.widget_id,
      name: propName.trim() || selectedField.name,
      tooltip: propTooltip,
      rect: null,
      value: null,
      default_value: null,
      export_value:
        selectedField.kind === 'Checkbox' || selectedField.kind === 'Radio'
          ? propExportValue.trim() || 'Evet'
          : null,
      options:
        selectedField.kind === 'Dropdown' || selectedField.kind === 'ListBox'
          ? opts
          : null,
      required: propRequired,
      read_only: propReadOnly,
      multiline: selectedField.kind === 'Text' ? propMultiline : null,
      hidden: propHidden,
      align: propAlign,
      font_family: null,
      font_size: Math.max(6, Math.min(28, Number(propFontSize) || 11)),
      calculation: null,
      validation: null,
      visibility_rule: undefined,
    });
  };

  const validationFor = (field: FormFieldRecord, curVal: string) => {
    const serverVal = formValidations.find((v) => v.field_name === field.name);
    if (serverVal && !serverVal.valid) {
      return { valid: false, message: serverVal.message_tr ?? 'Geçersiz değer.' };
    }
    return validateFieldValuePreviewTr(curVal, field.validation, field.required);
  };

  const commitFillValue = (field: FormFieldRecord, val: string) => {
    if (val === field.value) return;
    void setFormFieldValue(field.name, val);
  };

  const alignClass = (align: FormTextAlign) =>
    align === 'Center' ? 'text-center' : align === 'Right' ? 'text-right' : 'text-left';

  if (!isFillMode && !(isPrimary && formDesignerMode)) {
    return null;
  }

  return (
    <div
      ref={overlayRef}
      onPointerDown={handleOverlayPointerDown}
      onPointerMove={handleOverlayPointerMove}
      onPointerUp={() => void handleOverlayPointerUp()}
      className={`absolute inset-0 z-20 ${
        canDrawNew ? 'pointer-events-auto cursor-crosshair' : 'pointer-events-none'
      }`}
    >
      {/* Tasarımcı Modu Üst Bilgi Şeridi */}
      {isPrimary && formDesignerMode && (
        <div
          data-form-ui="true"
          className="absolute top-1.5 left-1.5 right-1.5 flex flex-col gap-1.5 pointer-events-auto"
        >
          <div className="px-2.5 py-1 rounded bg-cyan-900/90 text-white text-[10px] font-medium shadow flex items-center justify-between gap-2">
            <span>{TR.formsDialogs.designerBanner}</span>
            {activeFormTool !== 'none' && (
              <span className="px-1.5 py-0.5 rounded bg-cyan-500/40 font-semibold">
                {formFieldKindLabelTr(activeFormTool)}
              </span>
            )}
          </div>

          {selectedField && (
            <div className="p-2 rounded-md bg-white/95 border border-cyan-400 shadow-lg flex flex-wrap items-end gap-2 text-[10px] text-slate-800">
              <label className="flex flex-col gap-0.5">
                <span className="font-semibold text-slate-600">{TR.formsDialogs.propName}</span>
                <input
                  type="text"
                  value={propName}
                  onChange={(e) => setPropName(e.target.value)}
                  className="px-1.5 py-0.5 border border-slate-300 rounded w-28"
                />
              </label>

              <label className="flex flex-col gap-0.5">
                <span className="font-semibold text-slate-600">{TR.formsDialogs.propTooltip}</span>
                <input
                  type="text"
                  value={propTooltip}
                  onChange={(e) => setPropTooltip(e.target.value)}
                  className="px-1.5 py-0.5 border border-slate-300 rounded w-28"
                />
              </label>

              <label className="flex flex-col gap-0.5">
                <span className="font-semibold text-slate-600">{TR.formsDialogs.propAlign}</span>
                <select
                  value={propAlign}
                  onChange={(e) => setPropAlign(e.target.value as FormTextAlign)}
                  className="px-1 py-0.5 border border-slate-300 rounded"
                >
                  <option value="Left">{TR.formsDialogs.alignLeft}</option>
                  <option value="Center">{TR.formsDialogs.alignCenter}</option>
                  <option value="Right">{TR.formsDialogs.alignRight}</option>
                </select>
              </label>

              <label className="flex flex-col gap-0.5">
                <span className="font-semibold text-slate-600">{TR.formsDialogs.propFontSize}</span>
                <input
                  type="number"
                  min={6}
                  max={28}
                  value={propFontSize}
                  onChange={(e) => setPropFontSize(Number(e.target.value))}
                  className="px-1 py-0.5 border border-slate-300 rounded w-12"
                />
              </label>

              {(selectedField.kind === 'Checkbox' || selectedField.kind === 'Radio') && (
                <label className="flex flex-col gap-0.5">
                  <span className="font-semibold text-slate-600">
                    {TR.formsDialogs.propExportValue}
                  </span>
                  <input
                    type="text"
                    value={propExportValue}
                    onChange={(e) => setPropExportValue(e.target.value)}
                    className="px-1.5 py-0.5 border border-slate-300 rounded w-20"
                  />
                </label>
              )}

              {(selectedField.kind === 'Dropdown' || selectedField.kind === 'ListBox') && (
                <label className="flex flex-col gap-0.5">
                  <span className="font-semibold text-slate-600">
                    {TR.formsDialogs.propOptions}
                  </span>
                  <input
                    type="text"
                    value={propOptionsText}
                    onChange={(e) => setPropOptionsText(e.target.value)}
                    className="px-1.5 py-0.5 border border-slate-300 rounded w-40"
                  />
                </label>
              )}

              <div className="flex items-center gap-2 pb-0.5">
                <label className="inline-flex items-center gap-1">
                  <input
                    type="checkbox"
                    checked={propRequired}
                    onChange={(e) => setPropRequired(e.target.checked)}
                  />
                  {TR.formsDialogs.propRequired}
                </label>
                <label className="inline-flex items-center gap-1">
                  <input
                    type="checkbox"
                    checked={propReadOnly}
                    onChange={(e) => setPropReadOnly(e.target.checked)}
                  />
                  {TR.formsDialogs.propReadOnly}
                </label>
                {selectedField.kind === 'Text' && (
                  <label className="inline-flex items-center gap-1">
                    <input
                      type="checkbox"
                      checked={propMultiline}
                      onChange={(e) => setPropMultiline(e.target.checked)}
                    />
                    {TR.formsDialogs.propMultiline}
                  </label>
                )}
                <label className="inline-flex items-center gap-1">
                  <input
                    type="checkbox"
                    checked={propHidden}
                    onChange={(e) => setPropHidden(e.target.checked)}
                  />
                  {TR.formsDialogs.propHidden}
                </label>
              </div>

              <div className="flex items-center gap-1 ml-auto">
                <button
                  type="button"
                  onClick={() => void handleSaveSelectedProps()}
                  className="inline-flex items-center gap-1 px-2 py-1 rounded bg-cyan-700 text-white hover:bg-cyan-800 font-semibold"
                >
                  <Check className="w-3 h-3" />
                  {TR.formsDialogs.propSaveBtn}
                </button>
                <button
                  type="button"
                  onClick={() => setFormCalcDialogOpen(true)}
                  className="inline-flex items-center gap-1 px-2 py-1 rounded bg-indigo-700 text-white hover:bg-indigo-800 font-semibold"
                >
                  <Calculator className="w-3 h-3" />
                  {TR.formsDialogs.propCalcValidateBtn}
                </button>
                <button
                  type="button"
                  onClick={() => void deleteFormField(selectedField.widget_id)}
                  className="inline-flex items-center gap-1 px-2 py-1 rounded bg-rose-600 text-white hover:bg-rose-700 font-semibold"
                >
                  <Trash2 className="w-3 h-3" />
                  {TR.formsDialogs.propDeleteBtn}
                </button>
              </div>
            </div>
          )}
        </div>
      )}

      {/* Çizim önizleme dikdörtgeni */}
      {drawRect && (
        <div
          style={{
            left: `${Math.min(drawRect.startX, drawRect.currX) * 100}%`,
            top: `${Math.min(drawRect.startY, drawRect.currY) * 100}%`,
            width: `${Math.abs(drawRect.currX - drawRect.startX) * 100}%`,
            height: `${Math.abs(drawRect.currY - drawRect.startY) * 100}%`,
          }}
          className="absolute border-2 border-dashed border-cyan-600 bg-cyan-300/20 pointer-events-none"
        />
      )}

      {/* TASARIMCI MODU: Tüm alan kutuları (gizli olanlar dahil) */}
      {isPrimary &&
        formDesignerMode &&
        pageFields.map((field) => {
          const box = pdfRectToViewportRect(field.rect, geom);
          const isSel =
            selectedFormWidgetId?.[0] === field.widget_id[0] &&
            selectedFormWidgetId?.[1] === field.widget_id[1];
          const draggingThis =
            widgetDrag &&
            widgetDrag.widgetId[0] === field.widget_id[0] &&
            widgetDrag.widgetId[1] === field.widget_id[1]
              ? widgetDrag
              : null;

          const leftPct = draggingThis
            ? (draggingThis.op === 'move'
                ? draggingThis.initVx0 + draggingThis.dvx
                : draggingThis.initVx0) * 100
            : box.leftPct;
          const topPct = draggingThis
            ? (draggingThis.op === 'move'
                ? draggingThis.initVy0 + draggingThis.dvy
                : draggingThis.initVy0) * 100
            : box.topPct;
          const widthPct = draggingThis
            ? Math.max(
                1.5,
                (draggingThis.op === 'resize'
                  ? draggingThis.initVx1 - draggingThis.initVx0 + draggingThis.dvx
                  : draggingThis.initVx1 - draggingThis.initVx0) * 100,
              )
            : box.widthPct;
          const heightPct = draggingThis
            ? Math.max(
                1.5,
                (draggingThis.op === 'resize'
                  ? draggingThis.initVy1 - draggingThis.initVy0 + draggingThis.dvy
                  : draggingThis.initVy1 - draggingThis.initVy0) * 100,
              )
            : box.heightPct;

          return (
            <div
              key={`design-${widgetKey(field.widget_id)}`}
              data-form-ui="true"
              style={{
                left: `${leftPct}%`,
                top: `${topPct}%`,
                width: `${widthPct}%`,
                height: `${heightPct}%`,
              }}
              onPointerDown={(e) => {
                if (e.button !== 0) return;
                e.stopPropagation();
                setSelectedFormWidgetId(field.widget_id);
                setWidgetDrag({
                  widgetId: field.widget_id,
                  op: 'move',
                  startClientX: e.clientX,
                  startClientY: e.clientY,
                  initVx0: box.leftPct / 100,
                  initVy0: box.topPct / 100,
                  initVx1: (box.leftPct + box.widthPct) / 100,
                  initVy1: (box.topPct + box.heightPct) / 100,
                  dvx: 0,
                  dvy: 0,
                });
              }}
              className={`absolute pointer-events-auto cursor-move select-none flex items-center justify-center rounded-[2px] ${
                isSel
                  ? 'border-2 border-cyan-600 bg-cyan-200/35 ring-2 ring-cyan-300/60'
                  : field.hidden
                    ? 'border-2 border-dashed border-amber-500 bg-amber-100/30'
                    : 'border border-cyan-700/80 bg-cyan-100/30 hover:bg-cyan-200/40'
              }`}
              title={`${field.name} (${formFieldKindLabelTr(field.kind)})${field.hidden ? ' — Gizli' : ''}`}
            >
              <span className="text-[9px] font-semibold text-cyan-950 truncate px-1 bg-white/75 rounded max-w-full">
                {field.name}
                {field.required ? ' *' : ''}
              </span>
              <div
                onPointerDown={(e) => {
                  if (e.button !== 0) return;
                  e.stopPropagation();
                  setSelectedFormWidgetId(field.widget_id);
                  setWidgetDrag({
                    widgetId: field.widget_id,
                    op: 'resize',
                    startClientX: e.clientX,
                    startClientY: e.clientY,
                    initVx0: box.leftPct / 100,
                    initVy0: box.topPct / 100,
                    initVx1: (box.leftPct + box.widthPct) / 100,
                    initVy1: (box.topPct + box.heightPct) / 100,
                    dvx: 0,
                    dvy: 0,
                  });
                }}
                className="w-2.5 h-2.5 bg-cyan-700 border border-white rounded-sm absolute -bottom-1 -right-1 cursor-nwse-resize"
              />
            </div>
          );
        })}

      {/* DOLDURMA MODU: Gerçek etkileşimli HTML kontrolleri */}
      {isFillMode &&
        pageFields
          .filter((f) => !f.hidden)
          .map((field) => {
            const k = widgetKey(field.widget_id);
            const curVal = draftValues[k] ?? field.value;
            const vRes = validationFor(field, curVal);
            const box = pdfRectToViewportRect(field.rect, geom);
            const borderCls = !vRes.valid
              ? 'border-rose-500 ring-1 ring-rose-400 bg-rose-50/70'
              : field.read_only
                ? 'border-slate-300/70 bg-slate-100/70 text-slate-700'
                : 'border-cyan-500/45 bg-blue-50/25 focus:bg-white focus:border-cyan-600 focus:ring-1 focus:ring-cyan-400';

            const tip = [
              field.tooltip || field.name,
              !vRes.valid ? `⚠ ${vRes.message}` : '',
            ]
              .filter(Boolean)
              .join(' — ');

            return (
              <div
                key={`fill-${k}`}
                style={{
                  left: `${box.leftPct}%`,
                  top: `${box.topPct}%`,
                  width: `${box.widthPct}%`,
                  height: `${box.heightPct}%`,
                }}
                className="absolute pointer-events-auto"
                title={tip}
              >
                {field.kind === 'Checkbox' && (
                  <label className="w-full h-full flex items-center justify-center cursor-pointer">
                    <input
                      type="checkbox"
                      disabled={field.read_only}
                      checked={curVal.trim() !== '' && curVal.toLowerCase() !== 'off'}
                      onChange={(e) => {
                        const nextVal = e.target.checked
                          ? field.export_value || 'Evet'
                          : 'Off';
                        setDraftValues((prev) => ({ ...prev, [k]: nextVal }));
                        void setFormFieldValue(field.name, nextVal);
                      }}
                      className="w-full h-full accent-blue-700 cursor-pointer"
                    />
                  </label>
                )}

                {field.kind === 'Radio' && (
                  <label className="w-full h-full flex items-center justify-center cursor-pointer">
                    <input
                      type="radio"
                      name={`odak-radio-${pageNumber}-${field.name}`}
                      disabled={field.read_only}
                      checked={
                        curVal.trim() !== '' &&
                        curVal.toLocaleLowerCase('tr-TR') ===
                          (field.export_value || 'Yes').toLocaleLowerCase('tr-TR')
                      }
                      onChange={() => {
                        const nextVal = field.export_value || 'Evet';
                        setDraftValues((prev) => ({ ...prev, [k]: nextVal }));
                        void setFormFieldValue(field.name, nextVal);
                      }}
                      className="w-full h-full accent-blue-700 cursor-pointer"
                    />
                  </label>
                )}

                {field.kind === 'Dropdown' && (
                  <select
                    disabled={field.read_only}
                    value={curVal}
                    onChange={(e) => {
                      const v = e.target.value;
                      setDraftValues((prev) => ({ ...prev, [k]: v }));
                      void setFormFieldValue(field.name, v);
                    }}
                    className={`w-full h-full px-1 text-[11px] rounded-[2px] border outline-none ${borderCls}`}
                  >
                    <option value="">Seçiniz...</option>
                    {field.options.map((opt) => (
                      <option key={opt} value={opt}>
                        {opt}
                      </option>
                    ))}
                  </select>
                )}

                {field.kind === 'ListBox' && (
                  <select
                    disabled={field.read_only}
                    size={Math.max(2, Math.min(6, field.options.length || 2))}
                    value={curVal}
                    onChange={(e) => {
                      const v = e.target.value;
                      setDraftValues((prev) => ({ ...prev, [k]: v }));
                      void setFormFieldValue(field.name, v);
                    }}
                    className={`w-full h-full px-1 text-[11px] rounded-[2px] border outline-none ${borderCls}`}
                  >
                    {field.options.map((opt) => (
                      <option key={opt} value={opt}>
                        {opt}
                      </option>
                    ))}
                  </select>
                )}

                {field.kind === 'Text' && field.multiline && (
                  <textarea
                    readOnly={field.read_only}
                    value={curVal}
                    onChange={(e) =>
                      setDraftValues((prev) => ({ ...prev, [k]: e.target.value }))
                    }
                    onBlur={(e) => commitFillValue(field, e.target.value)}
                    style={{ fontSize: `${Math.max(9, Math.min(18, field.font_size * 0.92))}px` }}
                    className={`w-full h-full px-1 py-0.5 leading-snug rounded-[2px] border outline-none resize-none ${alignClass(field.align)} ${borderCls}`}
                  />
                )}

                {field.kind === 'Text' && !field.multiline && (
                  <input
                    type="text"
                    readOnly={field.read_only}
                    value={curVal}
                    onChange={(e) =>
                      setDraftValues((prev) => ({ ...prev, [k]: e.target.value }))
                    }
                    onBlur={(e) => commitFillValue(field, e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') {
                        e.currentTarget.blur();
                      }
                    }}
                    style={{ fontSize: `${Math.max(9, Math.min(18, field.font_size * 0.92))}px` }}
                    className={`w-full h-full px-1 rounded-[2px] border outline-none ${alignClass(field.align)} ${borderCls}`}
                  />
                )}

                {!vRes.valid && vRes.message && (
                  <div className="absolute left-0 -bottom-4 z-30 whitespace-nowrap rounded bg-rose-700 text-white text-[9px] px-1.5 py-0.5 shadow pointer-events-none">
                    {vRes.message}
                  </div>
                )}
              </div>
            );
          })}
    </div>
  );
};
