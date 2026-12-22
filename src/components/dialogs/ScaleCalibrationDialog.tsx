import React, { useEffect, useState } from 'react';
import { Ruler, X } from 'lucide-react';
import { TR } from '../../i18n/tr';
import { defaultUnitsPerPt, measureUnitLabel } from '../../lib/annotHelpers';
import { isTauriRuntime, pdfApi } from '../../lib/ipc';
import { useWorkspaceStore } from '../../state/workspaceStore';
import type { MeasureUnit, PageScaleCalibration } from '../../types/pdf';

const SCALE_PRESETS: { label: string; unit: MeasureUnit; ratio: number }[] = [
  { label: '1:1 (Gerçek Boyut — mm)', unit: 'Mm', ratio: 1 },
  { label: '1:1 (Gerçek Boyut — cm)', unit: 'Cm', ratio: 1 },
  { label: '1:10 (Detay — cm)', unit: 'Cm', ratio: 10 },
  { label: '1:50 (Mimari — m)', unit: 'M', ratio: 50 },
  { label: '1:100 (Mimari — m)', unit: 'M', ratio: 100 },
  { label: '1:200 (Vaziyet Planı — m)', unit: 'M', ratio: 200 },
  { label: '1 cm = 1 m (1:100)', unit: 'M', ratio: 100 },
];

const UNITS: MeasureUnit[] = ['Mm', 'Cm', 'M', 'Km', 'In', 'Ft', 'Pt'];

export const ScaleCalibrationDialog: React.FC = () => {
  const {
    scaleCalibrationDialogOpen,
    calibrationSegment,
    pageScale,
    closeScaleCalibrationDialog,
    setPageScaleActive,
    setAnnotTool,
    showToast,
  } = useWorkspaceStore();

  const [unit, setUnit] = useState<MeasureUnit>(pageScale.unit);
  const [precision, setPrecision] = useState<number>(pageScale.precision);
  const [scaleLabel, setScaleLabel] = useState<string>(pageScale.scale_label);
  const [unitsPerPt, setUnitsPerPt] = useState<number>(pageScale.units_per_pt);
  const [knownLength, setKnownLength] = useState<string>('10');
  const [applyAllPages, setApplyAllPages] = useState<boolean>(true);

  useEffect(() => {
    if (scaleCalibrationDialogOpen) {
      setUnit(pageScale.unit);
      setPrecision(pageScale.precision);
      setScaleLabel(pageScale.scale_label);
      setUnitsPerPt(pageScale.units_per_pt);
    }
  }, [scaleCalibrationDialogOpen, pageScale]);

  if (!scaleCalibrationDialogOpen) return null;

  const segmentLengthPt = calibrationSegment
    ? Math.hypot(
        calibrationSegment[1][0] - calibrationSegment[0][0],
        calibrationSegment[1][1] - calibrationSegment[0][1],
      )
    : 0;

  const handleSelectPreset = (p: (typeof SCALE_PRESETS)[number]) => {
    const upp = defaultUnitsPerPt(p.unit) * p.ratio;
    setUnit(p.unit);
    setUnitsPerPt(upp);
    setScaleLabel(p.label);
  };

  const handleApply = async () => {
    let finalCal: PageScaleCalibration = {
      scale_label: scaleLabel.trim() || 'Özel Ölçek',
      unit,
      units_per_pt: unitsPerPt,
      precision: Math.max(0, Math.min(4, precision)),
    };

    if (calibrationSegment && segmentLengthPt >= 0.5) {
      const parsedKnown = Number.parseFloat(knownLength.replace(',', '.'));
      if (!Number.isFinite(parsedKnown) || parsedKnown <= 0) {
        showToast('error', 'Geçerli bir bilinen gerçek uzunluk değeri girin.');
        return;
      }
      if (isTauriRuntime()) {
        try {
          finalCal = await pdfApi.calibrateScaleFromSegment(
            calibrationSegment[0],
            calibrationSegment[1],
            parsedKnown,
            unit,
            precision,
          );
        } catch (err) {
          showToast('error', String(err));
          return;
        }
      } else {
        finalCal = {
          scale_label: `Özel (${knownLength} ${measureUnitLabel(unit, false)})`,
          unit,
          units_per_pt: parsedKnown / segmentLengthPt,
          precision,
        };
      }
    }

    await setPageScaleActive(finalCal, applyAllPages);
  };

  return (
    <div className="fixed inset-0 z-50 bg-slate-900/50 flex items-center justify-center p-4">
      <div className="bg-white rounded-lg shadow-xl border border-slate-300 w-full max-w-md overflow-hidden">
        <div className="flex items-center justify-between px-4 py-3 bg-slate-50 border-b border-slate-200">
          <div className="flex items-center gap-2 text-sm font-semibold text-slate-900">
            <Ruler className="w-4 h-4 text-blue-700" />
            <span>{TR.scaleDialog.title}</span>
          </div>
          <button
            type="button"
            onClick={closeScaleCalibrationDialog}
            className="p-1 rounded hover:bg-slate-200 text-slate-500"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 space-y-3 text-xs">
          {calibrationSegment ? (
            <div className="p-2.5 rounded border border-blue-200 bg-blue-50 space-y-2">
              <p className="text-blue-900 font-medium">{TR.scaleDialog.measuredSegmentHint}</p>
              <div className="flex items-center gap-2">
                <label className="text-slate-700 shrink-0">{TR.scaleDialog.knownLengthLabel}:</label>
                <input
                  type="text"
                  value={knownLength}
                  onChange={(e) => setKnownLength(e.target.value)}
                  className="flex-1 px-2 py-1 border border-blue-300 rounded bg-white"
                />
                <span className="font-semibold text-blue-800">{measureUnitLabel(unit, false)}</span>
              </div>
              <div className="text-[11px] text-blue-700">
                Çizilen referans: {segmentLengthPt.toFixed(1)} pt
              </div>
            </div>
          ) : (
            <div className="space-y-1.5">
              <div className="flex items-center justify-between">
                <span className="font-medium text-slate-700">{TR.scaleDialog.presetsLabel}</span>
                <button
                  type="button"
                  onClick={() => {
                    closeScaleCalibrationDialog();
                    setAnnotTool('calibrateScale');
                  }}
                  className="text-[11px] px-2 py-1 rounded bg-blue-50 text-blue-700 border border-blue-200 hover:bg-blue-100"
                >
                  {TR.scaleDialog.drawSegmentBtn}
                </button>
              </div>
              <div className="grid grid-cols-2 gap-1.5">
                {SCALE_PRESETS.map((p) => (
                  <button
                    key={p.label}
                    type="button"
                    onClick={() => handleSelectPreset(p)}
                    className={`px-2 py-1.5 rounded border text-left text-[11px] ${
                      scaleLabel === p.label
                        ? 'border-blue-600 bg-blue-50 text-blue-900 font-semibold'
                        : 'border-slate-200 hover:bg-slate-50 text-slate-700'
                    }`}
                  >
                    {p.label}
                  </button>
                ))}
              </div>
            </div>
          )}

          <div className="grid grid-cols-2 gap-3 pt-1">
            <div>
              <label className="block text-slate-600 mb-1">{TR.scaleDialog.unitLabel}</label>
              <select
                value={unit}
                onChange={(e) => {
                  const nextU = e.target.value as MeasureUnit;
                  setUnit(nextU);
                  if (!calibrationSegment) {
                    setUnitsPerPt(defaultUnitsPerPt(nextU));
                  }
                }}
                className="w-full px-2 py-1.5 border border-slate-300 rounded bg-white"
              >
                {UNITS.map((u) => (
                  <option key={u} value={u}>
                    {measureUnitLabel(u, false)}
                  </option>
                ))}
              </select>
            </div>
            <div>
              <label className="block text-slate-600 mb-1">{TR.scaleDialog.precisionLabel}</label>
              <input
                type="number"
                min={0}
                max={4}
                value={precision}
                onChange={(e) => setPrecision(Number(e.target.value) || 0)}
                className="w-full px-2 py-1.5 border border-slate-300 rounded"
              />
            </div>
          </div>

          {!calibrationSegment && (
            <div>
              <label className="block text-slate-600 mb-1">{TR.scaleDialog.scaleLabelField}</label>
              <input
                type="text"
                value={scaleLabel}
                onChange={(e) => setScaleLabel(e.target.value)}
                className="w-full px-2 py-1.5 border border-slate-300 rounded"
              />
            </div>
          )}

          <label className="flex items-center gap-2 text-slate-700 pt-1">
            <input
              type="checkbox"
              checked={applyAllPages}
              onChange={(e) => setApplyAllPages(e.target.checked)}
            />
            <span>{TR.scaleDialog.applyAllPages}</span>
          </label>
        </div>

        <div className="flex justify-end gap-2 px-4 py-3 bg-slate-50 border-t border-slate-200">
          <button
            type="button"
            onClick={closeScaleCalibrationDialog}
            className="px-3 py-1.5 rounded border border-slate-300 bg-white text-xs text-slate-700 hover:bg-slate-100"
          >
            {TR.metadataDialog.cancel}
          </button>
          <button
            type="button"
            onClick={() => void handleApply()}
            className="px-3 py-1.5 rounded bg-blue-700 text-white text-xs font-semibold hover:bg-blue-800"
          >
            {TR.scaleDialog.applyBtn}
          </button>
        </div>
      </div>
    </div>
  );
};
