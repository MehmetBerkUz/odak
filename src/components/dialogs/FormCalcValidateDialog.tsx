import React, { useEffect, useMemo, useState } from 'react';
import { Calculator, Eye, Play, Save, ShieldCheck, X } from 'lucide-react';
import { TR } from '../../i18n/tr';
import {
  calcOpLabelTr,
  formFieldKindLabelTr,
  formFormatKindLabelTr,
  visibilityOpLabelTr,
} from '../../lib/formHelpers';
import { useWorkspaceStore } from '../../state/workspaceStore';
import type {
  CalcOp,
  CalculationSpec,
  FieldFormatKind,
  JsPreviewResult,
  VisibilityAction,
  VisibilityOp,
  VisibilityRule,
} from '../../types/pdf';

type ModalTab = 'calc' | 'validation' | 'visibility';
type CalcMode = 'none' | 'preset' | 'custom';

const CALC_OPS: CalcOp[] = ['Sum', 'Product', 'Average', 'Min', 'Max'];
const FORMAT_KINDS: FieldFormatKind[] = [
  'None',
  'NumberTr',
  'NumberEn',
  'CurrencyTry',
  'Percent',
  'DateTr',
  'DateIso',
  'Email',
  'TurkishTcKimlik',
  'Regex',
];
const VIS_OPS: VisibilityOp[] = [
  'Equals',
  'NotEquals',
  'Contains',
  'NotEmpty',
  'IsEmpty',
  'GreaterThan',
  'LessThan',
  'Checked',
  'Unchecked',
];

export const FormCalcValidateDialog: React.FC = () => {
  const {
    formCalcDialogOpen,
    formFields,
    selectedFormWidgetId,
    formBusy,
    setFormCalcDialogOpen,
    updateFormField,
    previewFormJs,
  } = useWorkspaceStore();

  const [activeWidgetKey, setActiveWidgetKey] = useState<string>('');
  const [tab, setTab] = useState<ModalTab>('calc');

  // Hesaplama durumu
  const [calcMode, setCalcMode] = useState<CalcMode>('none');
  const [calcOp, setCalcOp] = useState<CalcOp>('Sum');
  const [calcSources, setCalcSources] = useState<string[]>([]);
  const [calcDecimals, setCalcDecimals] = useState(2);
  const [calcTurkishFmt, setCalcTurkishFmt] = useState(true);
  const [calcJs, setCalcJs] = useState('');
  const [previewResult, setPreviewResult] = useState<JsPreviewResult | null>(null);

  // Doğrulama durumu
  const [valFormat, setValFormat] = useState<FieldFormatKind>('None');
  const [valMin, setValMin] = useState('');
  const [valMax, setValMax] = useState('');
  const [valRegex, setValRegex] = useState('');
  const [valCustomJs, setValCustomJs] = useState('');
  const [valCustomError, setValCustomError] = useState('');

  // Görünürlük durumu
  const [visEnabled, setVisEnabled] = useState(false);
  const [visTrigger, setVisTrigger] = useState('');
  const [visOp, setVisOp] = useState<VisibilityOp>('Equals');
  const [visTarget, setVisTarget] = useState('');
  const [visAction, setVisAction] = useState<VisibilityAction>('ShowWhenMatched');

  const uniqueFieldNames = useMemo(() => {
    const seen = new Set<string>();
    const out: string[] = [];
    for (const f of formFields) {
      if (!seen.has(f.name)) {
        seen.add(f.name);
        out.push(f.name);
      }
    }
    return out;
  }, [formFields]);

  useEffect(() => {
    if (!formCalcDialogOpen) return;
    if (formFields.length === 0) {
      setActiveWidgetKey('');
      return;
    }
    const preferred = selectedFormWidgetId
      ? formFields.find(
          (f) =>
            f.widget_id[0] === selectedFormWidgetId[0] &&
            f.widget_id[1] === selectedFormWidgetId[1],
        )
      : undefined;
    const chosen = preferred ?? formFields[0];
    setActiveWidgetKey(`${chosen.widget_id[0]}:${chosen.widget_id[1]}`);
    setPreviewResult(null);
  }, [formCalcDialogOpen, formFields, selectedFormWidgetId]);

  const activeField = useMemo(
    () =>
      formFields.find(
        (f) => `${f.widget_id[0]}:${f.widget_id[1]}` === activeWidgetKey,
      ) ?? null,
    [formFields, activeWidgetKey],
  );

  useEffect(() => {
    if (!activeField) return;
    setPreviewResult(null);
    if (activeField.calculation === 'None') {
      setCalcMode('none');
      setCalcOp('Sum');
      setCalcSources([]);
      setCalcDecimals(2);
      setCalcTurkishFmt(true);
      setCalcJs('');
    } else if ('Preset' in activeField.calculation) {
      setCalcMode('preset');
      setCalcOp(activeField.calculation.Preset.op);
      setCalcSources(activeField.calculation.Preset.source_fields);
      setCalcDecimals(activeField.calculation.Preset.decimal_places);
      setCalcTurkishFmt(activeField.calculation.Preset.turkish_format);
      setCalcJs('');
    } else {
      setCalcMode('custom');
      setCalcJs(activeField.calculation.CustomJs.script);
    }

    setValFormat(activeField.validation.format);
    setValMin(
      activeField.validation.min_number !== null
        ? String(activeField.validation.min_number)
        : '',
    );
    setValMax(
      activeField.validation.max_number !== null
        ? String(activeField.validation.max_number)
        : '',
    );
    setValRegex(activeField.validation.pattern ?? '');
    setValCustomJs(activeField.validation.custom_js ?? '');
    setValCustomError(activeField.validation.custom_error_tr ?? '');

    if (activeField.visibility_rule) {
      setVisEnabled(true);
      setVisTrigger(activeField.visibility_rule.trigger_field);
      setVisOp(activeField.visibility_rule.op);
      setVisTarget(activeField.visibility_rule.target_value);
      setVisAction(activeField.visibility_rule.action);
    } else {
      setVisEnabled(false);
      setVisTrigger(uniqueFieldNames.find((n) => n !== activeField.name) ?? '');
      setVisOp('Checked');
      setVisTarget('Evet');
      setVisAction('ShowWhenMatched');
    }
  }, [activeField, uniqueFieldNames]);

  if (!formCalcDialogOpen) return null;

  const handlePreview = async () => {
    if (!activeField) return;
    let script = '';
    if (tab === 'validation' && valCustomJs.trim()) {
      script = valCustomJs;
    } else if (calcMode === 'preset') {
      const code =
        calcOp === 'Sum'
          ? 'SUM'
          : calcOp === 'Product'
            ? 'PRD'
            : calcOp === 'Average'
              ? 'AVG'
              : calcOp === 'Min'
                ? 'MIN'
                : 'MAX';
      const args = calcSources.map((s) => `"${s.replace(/"/g, '\\"')}"`).join(', ');
      script = `AFSimple_Calculate("${code}", [${args}]);`;
    } else {
      script = calcJs;
    }
    const res = await previewFormJs(script, activeField.name, activeField.value);
    setPreviewResult(res);
  };

  const handleSave = async () => {
    if (!activeField) return;
    let calculation: CalculationSpec = 'None';
    if (calcMode === 'preset' && calcSources.length > 0) {
      calculation = {
        Preset: {
          op: calcOp,
          source_fields: calcSources,
          decimal_places: Math.max(0, Math.min(6, calcDecimals)),
          turkish_format: calcTurkishFmt,
        },
      };
    } else if (calcMode === 'custom' && calcJs.trim()) {
      calculation = { CustomJs: { script: calcJs } };
    }

    const parsedMin = valMin.trim() !== '' ? Number(valMin.replace(',', '.')) : null;
    const parsedMax = valMax.trim() !== '' ? Number(valMax.replace(',', '.')) : null;

    const visRule: VisibilityRule | null =
      visEnabled && visTrigger.trim()
        ? {
            trigger_field: visTrigger.trim(),
            op: visOp,
            target_value: visTarget,
            action: visAction,
          }
        : null;

    await updateFormField({
      widget_id: activeField.widget_id,
      name: null,
      tooltip: null,
      rect: null,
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
      calculation,
      validation: {
        format: valFormat,
        min_number: parsedMin !== null && Number.isFinite(parsedMin) ? parsedMin : null,
        max_number: parsedMax !== null && Number.isFinite(parsedMax) ? parsedMax : null,
        pattern: valRegex.trim() || null,
        custom_js: valCustomJs.trim() || null,
        custom_error_tr: valCustomError.trim() || null,
      },
      visibility_rule: visRule,
    });
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/45 p-4">
      <div className="bg-white border border-slate-300 rounded-xl shadow-2xl w-full max-w-4xl max-h-[88vh] flex flex-col overflow-hidden">
        <div className="flex items-center justify-between px-4 py-3 border-b border-slate-200 bg-slate-50">
          <div className="flex items-center gap-2">
            <Calculator className="w-4 h-4 text-indigo-700" />
            <h2 className="text-sm font-bold text-slate-900">{TR.formsDialogs.calcTitle}</h2>
          </div>
          <button
            type="button"
            onClick={() => setFormCalcDialogOpen(false)}
            className="p-1 rounded hover:bg-slate-200 text-slate-600"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 flex flex-col gap-3 flex-1 min-h-0 overflow-hidden text-xs">
          <p className="text-slate-600">{TR.formsDialogs.calcSubtitle}</p>

          {formFields.length === 0 ? (
            <div className="border border-dashed border-slate-300 rounded-lg p-8 text-center text-slate-500">
              {TR.formsDialogs.calcNoFields}
            </div>
          ) : (
            <div className="flex-1 min-h-0 grid grid-cols-12 gap-3 overflow-hidden">
              {/* Sol Alan Listesi */}
              <div className="col-span-4 border border-slate-200 rounded-lg overflow-y-auto bg-slate-50 p-1.5 space-y-1">
                {formFields.map((f) => {
                  const key = `${f.widget_id[0]}:${f.widget_id[1]}`;
                  const active = key === activeWidgetKey;
                  return (
                    <button
                      key={key}
                      type="button"
                      onClick={() => setActiveWidgetKey(key)}
                      className={`w-full text-left px-2.5 py-2 rounded-md border transition-colors ${
                        active
                          ? 'bg-indigo-50 border-indigo-500 text-indigo-950'
                          : 'bg-white border-transparent hover:bg-slate-100 text-slate-800'
                      }`}
                    >
                      <div className="font-semibold truncate">{f.name}</div>
                      <div className="text-[10px] text-slate-500">
                        {formFieldKindLabelTr(f.kind)} • Sayfa {f.page_number}
                      </div>
                    </button>
                  );
                })}
              </div>

              {/* Sağ Kural Editörü */}
              <div className="col-span-8 flex flex-col min-h-0 border border-slate-200 rounded-lg overflow-hidden">
                <div className="flex border-b border-slate-200 bg-slate-50">
                  <button
                    type="button"
                    onClick={() => setTab('calc')}
                    className={`flex-1 flex items-center justify-center gap-1.5 py-2 font-semibold border-b-2 ${
                      tab === 'calc'
                        ? 'border-indigo-600 text-indigo-900 bg-white'
                        : 'border-transparent text-slate-600 hover:bg-slate-100'
                    }`}
                  >
                    <Calculator className="w-3.5 h-3.5" />
                    {TR.formsDialogs.tabCalculation}
                  </button>
                  <button
                    type="button"
                    onClick={() => setTab('validation')}
                    className={`flex-1 flex items-center justify-center gap-1.5 py-2 font-semibold border-b-2 ${
                      tab === 'validation'
                        ? 'border-indigo-600 text-indigo-900 bg-white'
                        : 'border-transparent text-slate-600 hover:bg-slate-100'
                    }`}
                  >
                    <ShieldCheck className="w-3.5 h-3.5" />
                    {TR.formsDialogs.tabValidation}
                  </button>
                  <button
                    type="button"
                    onClick={() => setTab('visibility')}
                    className={`flex-1 flex items-center justify-center gap-1.5 py-2 font-semibold border-b-2 ${
                      tab === 'visibility'
                        ? 'border-indigo-600 text-indigo-900 bg-white'
                        : 'border-transparent text-slate-600 hover:bg-slate-100'
                    }`}
                  >
                    <Eye className="w-3.5 h-3.5" />
                    {TR.formsDialogs.tabVisibility}
                  </button>
                </div>

                <div className="p-3.5 overflow-y-auto flex-1 space-y-3 bg-white">
                  {tab === 'calc' && (
                    <>
                      <div className="flex flex-col gap-1.5">
                        <label className="inline-flex items-center gap-2">
                          <input
                            type="radio"
                            checked={calcMode === 'none'}
                            onChange={() => setCalcMode('none')}
                          />
                          {TR.formsDialogs.calcModeNone}
                        </label>
                        <label className="inline-flex items-center gap-2">
                          <input
                            type="radio"
                            checked={calcMode === 'preset'}
                            onChange={() => setCalcMode('preset')}
                          />
                          {TR.formsDialogs.calcModePreset}
                        </label>
                        <label className="inline-flex items-center gap-2">
                          <input
                            type="radio"
                            checked={calcMode === 'custom'}
                            onChange={() => setCalcMode('custom')}
                          />
                          {TR.formsDialogs.calcModeCustomJs}
                        </label>
                      </div>

                      {calcMode === 'preset' && (
                        <div className="space-y-2.5 p-2.5 rounded-lg bg-slate-50 border border-slate-200">
                          <div className="grid grid-cols-2 gap-2.5">
                            <label className="flex flex-col gap-1">
                              <span className="font-semibold text-slate-700">
                                {TR.formsDialogs.calcOpLabel}
                              </span>
                              <select
                                value={calcOp}
                                onChange={(e) => setCalcOp(e.target.value as CalcOp)}
                                className="px-2 py-1 border border-slate-300 rounded bg-white"
                              >
                                {CALC_OPS.map((op) => (
                                  <option key={op} value={op}>
                                    {calcOpLabelTr(op)}
                                  </option>
                                ))}
                              </select>
                            </label>
                            <label className="flex flex-col gap-1">
                              <span className="font-semibold text-slate-700">
                                {TR.formsDialogs.calcDecimalsLabel}
                              </span>
                              <input
                                type="number"
                                min={0}
                                max={6}
                                value={calcDecimals}
                                onChange={(e) => setCalcDecimals(Number(e.target.value) || 0)}
                                className="px-2 py-1 border border-slate-300 rounded bg-white"
                              />
                            </label>
                          </div>

                          <label className="inline-flex items-center gap-2">
                            <input
                              type="checkbox"
                              checked={calcTurkishFmt}
                              onChange={(e) => setCalcTurkishFmt(e.target.checked)}
                            />
                            {TR.formsDialogs.calcTurkishFormat}
                          </label>

                          <div>
                            <div className="font-semibold text-slate-700 mb-1">
                              {TR.formsDialogs.calcSourcesLabel}:
                            </div>
                            <div className="flex flex-wrap gap-2">
                              {uniqueFieldNames
                                .filter((n) => n !== activeField?.name)
                                .map((nm) => (
                                  <label
                                    key={nm}
                                    className="inline-flex items-center gap-1 px-2 py-1 rounded border border-slate-300 bg-white cursor-pointer"
                                  >
                                    <input
                                      type="checkbox"
                                      checked={calcSources.includes(nm)}
                                      onChange={(e) =>
                                        setCalcSources((prev) =>
                                          e.target.checked
                                            ? [...prev, nm]
                                            : prev.filter((item) => item !== nm),
                                        )
                                      }
                                    />
                                    <span className="font-mono text-[11px]">{nm}</span>
                                  </label>
                                ))}
                            </div>
                          </div>
                        </div>
                      )}

                      {calcMode === 'custom' && (
                        <div className="space-y-1.5">
                          <label className="font-semibold text-slate-700 block">
                            {TR.formsDialogs.calcJsScriptLabel}
                          </label>
                          <textarea
                            rows={5}
                            value={calcJs}
                            onChange={(e) => setCalcJs(e.target.value)}
                            placeholder={
                              'var a = this.getField("Adet").value;\nvar b = this.getField("BirimFiyat").value;\nevent.value = formatNumberTr(a * b, 2);'
                            }
                            className="w-full p-2 font-mono text-[11px] border border-slate-300 rounded bg-slate-50 focus:bg-white outline-none focus:border-indigo-500"
                          />
                        </div>
                      )}

                      {(calcMode === 'preset' || calcMode === 'custom') && (
                        <div className="space-y-2">
                          <button
                            type="button"
                            onClick={() => void handlePreview()}
                            className="inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded bg-slate-800 text-white font-semibold hover:bg-slate-900"
                          >
                            <Play className="w-3 h-3" />
                            {TR.formsDialogs.calcPreviewBtn}
                          </button>
                          {previewResult && (
                            <div
                              className={`p-2.5 rounded-lg border text-[11px] ${
                                previewResult.success
                                  ? 'bg-emerald-50 border-emerald-300 text-emerald-950'
                                  : 'bg-rose-50 border-rose-300 text-rose-950'
                              }`}
                            >
                              <div className="font-bold mb-1">
                                {TR.formsDialogs.calcPreviewResultTitle}
                              </div>
                              <div>
                                {TR.formsDialogs.calcPreviewValue}:{' '}
                                <span className="font-mono font-semibold">
                                  {previewResult.value_str}
                                </span>
                              </div>
                              <div>
                                {TR.formsDialogs.calcPreviewSteps}: {previewResult.steps_executed} •{' '}
                                {TR.formsDialogs.calcPreviewAccepted}:{' '}
                                {previewResult.accepted ? 'Evet' : 'Hayır'}
                              </div>
                              {previewResult.error_tr && (
                                <div className="mt-1 font-semibold text-rose-700">
                                  {previewResult.error_tr}
                                </div>
                              )}
                            </div>
                          )}
                        </div>
                      )}
                    </>
                  )}

                  {tab === 'validation' && (
                    <div className="space-y-2.5">
                      <label className="flex flex-col gap-1">
                        <span className="font-semibold text-slate-700">
                          {TR.formsDialogs.valFormatLabel}
                        </span>
                        <select
                          value={valFormat}
                          onChange={(e) => setValFormat(e.target.value as FieldFormatKind)}
                          className="px-2 py-1.5 border border-slate-300 rounded bg-white"
                        >
                          {FORMAT_KINDS.map((fk) => (
                            <option key={fk} value={fk}>
                              {formFormatKindLabelTr(fk)}
                            </option>
                          ))}
                        </select>
                      </label>

                      <div className="grid grid-cols-2 gap-2.5">
                        <label className="flex flex-col gap-1">
                          <span className="font-semibold text-slate-700">
                            {TR.formsDialogs.valMinLabel}
                          </span>
                          <input
                            type="text"
                            value={valMin}
                            onChange={(e) => setValMin(e.target.value)}
                            placeholder="Örn. 0"
                            className="px-2 py-1 border border-slate-300 rounded"
                          />
                        </label>
                        <label className="flex flex-col gap-1">
                          <span className="font-semibold text-slate-700">
                            {TR.formsDialogs.valMaxLabel}
                          </span>
                          <input
                            type="text"
                            value={valMax}
                            onChange={(e) => setValMax(e.target.value)}
                            placeholder="Örn. 10000"
                            className="px-2 py-1 border border-slate-300 rounded"
                          />
                        </label>
                      </div>

                      <label className="flex flex-col gap-1">
                        <span className="font-semibold text-slate-700">
                          {TR.formsDialogs.valRegexLabel}
                        </span>
                        <input
                          type="text"
                          value={valRegex}
                          onChange={(e) => setValRegex(e.target.value)}
                          placeholder="Örn. ^[A-Z0-9-]+$"
                          className="px-2 py-1 font-mono text-[11px] border border-slate-300 rounded"
                        />
                      </label>

                      <label className="flex flex-col gap-1">
                        <span className="font-semibold text-slate-700">
                          {TR.formsDialogs.valCustomJsLabel}
                        </span>
                        <textarea
                          rows={3}
                          value={valCustomJs}
                          onChange={(e) => setValCustomJs(e.target.value)}
                          placeholder='if (event.value < 0) { event.rc = false; }'
                          className="p-2 font-mono text-[11px] border border-slate-300 rounded bg-slate-50"
                        />
                      </label>

                      <label className="flex flex-col gap-1">
                        <span className="font-semibold text-slate-700">
                          {TR.formsDialogs.valCustomErrorLabel}
                        </span>
                        <input
                          type="text"
                          value={valCustomError}
                          onChange={(e) => setValCustomError(e.target.value)}
                          placeholder="Örn. Lütfen geçerli bir değer girin."
                          className="px-2 py-1 border border-slate-300 rounded"
                        />
                      </label>
                    </div>
                  )}

                  {tab === 'visibility' && (
                    <div className="space-y-3">
                      <label className="inline-flex items-center gap-2 font-semibold text-slate-800">
                        <input
                          type="checkbox"
                          checked={visEnabled}
                          onChange={(e) => setVisEnabled(e.target.checked)}
                        />
                        {TR.formsDialogs.visEnableLabel}
                      </label>

                      {visEnabled && (
                        <div className="space-y-2.5 p-3 rounded-lg bg-slate-50 border border-slate-200">
                          <label className="flex flex-col gap-1">
                            <span className="font-semibold text-slate-700">
                              {TR.formsDialogs.visTriggerLabel}
                            </span>
                            <select
                              value={visTrigger}
                              onChange={(e) => setVisTrigger(e.target.value)}
                              className="px-2 py-1.5 border border-slate-300 rounded bg-white"
                            >
                              <option value="">Seçiniz...</option>
                              {uniqueFieldNames
                                .filter((n) => n !== activeField?.name)
                                .map((nm) => (
                                  <option key={nm} value={nm}>
                                    {nm}
                                  </option>
                                ))}
                            </select>
                          </label>

                          <div className="grid grid-cols-2 gap-2.5">
                            <label className="flex flex-col gap-1">
                              <span className="font-semibold text-slate-700">
                                {TR.formsDialogs.visOpLabel}
                              </span>
                              <select
                                value={visOp}
                                onChange={(e) => setVisOp(e.target.value as VisibilityOp)}
                                className="px-2 py-1.5 border border-slate-300 rounded bg-white"
                              >
                                {VIS_OPS.map((op) => (
                                  <option key={op} value={op}>
                                    {visibilityOpLabelTr(op)}
                                  </option>
                                ))}
                              </select>
                            </label>
                            <label className="flex flex-col gap-1">
                              <span className="font-semibold text-slate-700">
                                {TR.formsDialogs.visTargetLabel}
                              </span>
                              <input
                                type="text"
                                value={visTarget}
                                onChange={(e) => setVisTarget(e.target.value)}
                                className="px-2 py-1 border border-slate-300 rounded bg-white"
                              />
                            </label>
                          </div>

                          <label className="flex flex-col gap-1">
                            <span className="font-semibold text-slate-700">
                              {TR.formsDialogs.visActionLabel}
                            </span>
                            <select
                              value={visAction}
                              onChange={(e) =>
                                setVisAction(e.target.value as VisibilityAction)
                              }
                              className="px-2 py-1.5 border border-slate-300 rounded bg-white"
                            >
                              <option value="ShowWhenMatched">
                                {TR.formsDialogs.visShowWhenMatched}
                              </option>
                              <option value="HideWhenMatched">
                                {TR.formsDialogs.visHideWhenMatched}
                              </option>
                            </select>
                          </label>
                        </div>
                      )}
                    </div>
                  )}
                </div>
              </div>
            </div>
          )}
        </div>

        <div className="flex items-center justify-end gap-2 px-4 py-3 border-t border-slate-200 bg-slate-50">
          <button
            type="button"
            onClick={() => setFormCalcDialogOpen(false)}
            className="px-3 py-1.5 rounded-md border border-slate-300 bg-white text-slate-700 text-xs font-medium hover:bg-slate-100"
          >
            {TR.pagesDialogs.common.close}
          </button>
          <button
            type="button"
            disabled={formBusy || !activeField}
            onClick={() => void handleSave()}
            className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md bg-indigo-700 text-white text-xs font-semibold hover:bg-indigo-800 disabled:opacity-50"
          >
            <Save className="w-3.5 h-3.5" />
            {TR.formsDialogs.saveRulesBtn}
          </button>
        </div>
      </div>
    </div>
  );
};
