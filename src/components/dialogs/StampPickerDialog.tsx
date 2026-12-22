import React, { useEffect, useMemo, useState } from 'react';
import { ImagePlus, Stamp, X } from 'lucide-react';
import { TR } from '../../i18n/tr';
import { pickImagePath } from '../../lib/ipc';
import { useWorkspaceStore } from '../../state/workspaceStore';
import type { DynamicStampPreset } from '../../types/pdf';

const STAMP_PRESETS: {
  preset: DynamicStampPreset;
  uiLabel: string;
  defaultTitle: string;
  defaultHex: string;
  rgb: [number, number, number];
}[] = [
  { preset: 'Approved', uiLabel: TR.stamps.approved, defaultTitle: 'ONAYLANDI', defaultHex: '#127D3D', rgb: [0.07, 0.49, 0.24] },
  { preset: 'Draft', uiLabel: TR.stamps.draft, defaultTitle: 'TASLAK', defaultHex: '#1F5CB8', rgb: [0.12, 0.36, 0.72] },
  { preset: 'Reviewed', uiLabel: TR.stamps.reviewed, defaultTitle: 'İNCELENDİ', defaultHex: '#0D708A', rgb: [0.05, 0.44, 0.54] },
  { preset: 'Void', uiLabel: TR.stamps.void, defaultTitle: 'GEÇERSİZ', defaultHex: '#C2242E', rgb: [0.76, 0.14, 0.18] },
  { preset: 'Urgent', uiLabel: TR.stamps.urgent, defaultTitle: 'ACİL', defaultHex: [0.84, 0.12, 0.14].map((v) => Math.round(v * 255).toString(16).padStart(2, '0')).join('').replace(/^/, '#'), rgb: [0.84, 0.12, 0.14] },
  { preset: 'ForInfo', uiLabel: TR.stamps.forInfo, defaultTitle: 'BİLGİ İÇİN', defaultHex: '#B86E0F', rgb: [0.72, 0.43, 0.06] },
  { preset: 'Copy', uiLabel: TR.stamps.copy, defaultTitle: 'KOPYA', defaultHex: '#596B85', rgb: [0.35, 0.42, 0.52] },
  { preset: 'CustomText', uiLabel: 'Özel Metin', defaultTitle: 'ÖZEL DAMGA', defaultHex: '#4A3DA8', rgb: [0.29, 0.24, 0.66] },
];

function hexToRgb(hex: string): [number, number, number] {
  const c = hex.replace('#', '');
  if (c.length !== 6) return [0.07, 0.49, 0.24];
  return [
    Number.parseInt(c.slice(0, 2), 16) / 255,
    Number.parseInt(c.slice(2, 4), 16) / 255,
    Number.parseInt(c.slice(4, 6), 16) / 255,
  ];
}

function rgbToHex(rgb: [number, number, number]): string {
  return `#${rgb
    .map((v) => Math.max(0, Math.min(255, Math.round(v * 255))).toString(16).padStart(2, '0'))
    .join('')}`;
}

export const StampPickerDialog: React.FC = () => {
  const {
    stampDialogOpen,
    tabs,
    activeDocId,
    pendingStampConfig,
    setStampDialogOpen,
    setPendingStampConfig,
    setAnnotTool,
    placeConfiguredStamp,
  } = useWorkspaceStore();

  const [mode, setMode] = useState<'dynamic' | 'image'>(pendingStampConfig.mode);
  const [preset, setPreset] = useState<DynamicStampPreset>(pendingStampConfig.preset);
  const [titleOverride, setTitleOverride] = useState<string>(pendingStampConfig.titleOverride);
  const [reviewerName, setReviewerName] = useState<string>(pendingStampConfig.reviewerName);
  const [includeDatetime, setIncludeDatetime] = useState<boolean>(pendingStampConfig.includeDatetime);
  const [colorHex, setColorHex] = useState<string>(rgbToHex(pendingStampConfig.colorRgb));
  const [opacity, setOpacity] = useState<number>(pendingStampConfig.opacity);
  const [angleDeg, setAngleDeg] = useState<number>(pendingStampConfig.angleDeg);
  const [widthPt, setWidthPt] = useState<number>(pendingStampConfig.widthPt);
  const [heightPt, setHeightPt] = useState<number>(pendingStampConfig.heightPt);
  const [imagePath, setImagePath] = useState<string | null>(pendingStampConfig.imagePath);

  useEffect(() => {
    if (!stampDialogOpen) return;
    setMode(pendingStampConfig.mode);
    setPreset(pendingStampConfig.preset);
    setTitleOverride(pendingStampConfig.titleOverride);
    setReviewerName(pendingStampConfig.reviewerName);
    setIncludeDatetime(pendingStampConfig.includeDatetime);
    setColorHex(rgbToHex(pendingStampConfig.colorRgb));
    setOpacity(pendingStampConfig.opacity);
    setAngleDeg(pendingStampConfig.angleDeg);
    setWidthPt(pendingStampConfig.widthPt);
    setHeightPt(pendingStampConfig.heightPt);
    setImagePath(pendingStampConfig.imagePath);
  }, [stampDialogOpen, pendingStampConfig]);

  const previewTime = useMemo(() => {
    try {
      return new Intl.DateTimeFormat('tr-TR', {
        day: '2-digit',
        month: '2-digit',
        year: 'numeric',
        hour: '2-digit',
        minute: '2-digit',
      }).format(new Date());
    } catch {
      return '18.12.2026 12:00';
    }
  }, [stampDialogOpen]);

  if (!stampDialogOpen) return null;

  const currentPresetMeta =
    STAMP_PRESETS.find((p) => p.preset === preset) ?? STAMP_PRESETS[0];
  const displayTitle = titleOverride.trim() || currentPresetMeta.defaultTitle;
  const subParts = [reviewerName.trim(), includeDatetime ? previewTime : ''].filter(Boolean);

  const commitConfig = () => {
    setPendingStampConfig({
      mode,
      preset,
      titleOverride,
      reviewerName,
      includeDatetime,
      colorRgb: hexToRgb(colorHex),
      opacity,
      angleDeg,
      widthPt,
      heightPt,
      imagePath,
    });
  };

  const handlePlaceInteractive = () => {
    commitConfig();
    setStampDialogOpen(false);
    setAnnotTool('stamp');
  };

  const handlePlaceCenter = async () => {
    commitConfig();
    const tab = activeDocId ? tabs[activeDocId] : undefined;
    if (!tab) return;
    const geom = tab.summary.pages[tab.primaryPage - 1];
    const [cx0, cy0, cx1, cy1] = geom?.crop_box ?? [0, 0, 595.28, 841.89];
    const cx = (cx0 + cx1) * 0.5;
    const cy = (cy0 + cy1) * 0.5;
    setStampDialogOpen(false);
    await placeConfiguredStamp(tab.primaryPage, [
      cx - widthPt * 0.5,
      cy - heightPt * 0.5,
      cx + widthPt * 0.5,
      cy + heightPt * 0.5,
    ]);
  };

  return (
    <div className="fixed inset-0 z-50 bg-slate-900/50 flex items-center justify-center p-4">
      <div className="bg-white rounded-lg shadow-xl border border-slate-300 w-full max-w-lg overflow-hidden">
        <div className="flex items-center justify-between px-4 py-3 bg-slate-50 border-b border-slate-200">
          <div className="flex items-center gap-2 text-sm font-semibold text-slate-900">
            <Stamp className="w-4 h-4 text-blue-700" />
            <span>{TR.stampDialog.title}</span>
          </div>
          <button
            type="button"
            onClick={() => setStampDialogOpen(false)}
            className="p-1 rounded hover:bg-slate-200 text-slate-500"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 space-y-3 text-xs">
          <div className="grid grid-cols-2 gap-1 p-0.5 rounded bg-slate-100 border border-slate-200">
            <button
              type="button"
              onClick={() => setMode('dynamic')}
              className={`py-1.5 rounded font-medium ${
                mode === 'dynamic' ? 'bg-white text-blue-800 shadow-xs' : 'text-slate-600'
              }`}
            >
              {TR.stampDialog.tabDynamic}
            </button>
            <button
              type="button"
              onClick={() => setMode('image')}
              className={`py-1.5 rounded font-medium ${
                mode === 'image' ? 'bg-white text-blue-800 shadow-xs' : 'text-slate-600'
              }`}
            >
              {TR.stampDialog.tabImage}
            </button>
          </div>

          {mode === 'dynamic' ? (
            <>
              <div>
                <div className="font-medium text-slate-700 mb-1.5">
                  {TR.stampDialog.presetLabel}
                </div>
                <div className="grid grid-cols-4 gap-1.5">
                  {STAMP_PRESETS.map((p) => (
                    <button
                      key={p.preset}
                      type="button"
                      onClick={() => {
                        setPreset(p.preset);
                        setColorHex(p.defaultHex);
                        if (p.preset !== 'CustomText') {
                          setTitleOverride('');
                        }
                      }}
                      style={{
                        borderColor: preset === p.preset ? p.defaultHex : undefined,
                        color: preset === p.preset ? p.defaultHex : undefined,
                      }}
                      className={`px-2 py-1.5 rounded border text-[11px] font-semibold truncate ${
                        preset === p.preset
                          ? 'bg-slate-50 ring-1 ring-current'
                          : 'border-slate-200 text-slate-700 hover:bg-slate-50'
                      }`}
                    >
                      {p.uiLabel}
                    </button>
                  ))}
                </div>
              </div>

              <div className="grid grid-cols-2 gap-3">
                <div>
                  <label className="block text-slate-600 mb-1">
                    {TR.stampDialog.titleOverrideLabel}
                  </label>
                  <input
                    type="text"
                    value={titleOverride}
                    placeholder={currentPresetMeta.defaultTitle}
                    onChange={(e) => setTitleOverride(e.target.value)}
                    className="w-full px-2 py-1.5 border border-slate-300 rounded"
                  />
                </div>
                <div>
                  <label className="block text-slate-600 mb-1">
                    {TR.stampDialog.reviewerLabel}
                  </label>
                  <input
                    type="text"
                    value={reviewerName}
                    placeholder="Ör. Mehmet Berk"
                    onChange={(e) => setReviewerName(e.target.value)}
                    className="w-full px-2 py-1.5 border border-slate-300 rounded"
                  />
                </div>
              </div>

              <label className="flex items-center gap-2 text-slate-700">
                <input
                  type="checkbox"
                  checked={includeDatetime}
                  onChange={(e) => setIncludeDatetime(e.target.checked)}
                />
                <span>{TR.stampDialog.includeDatetime}</span>
              </label>
            </>
          ) : (
            <div className="space-y-2 p-3 rounded border border-dashed border-slate-300 bg-slate-50">
              <button
                type="button"
                onClick={async () => {
                  const p = await pickImagePath();
                  if (p) setImagePath(p);
                }}
                className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded bg-blue-700 text-white font-medium hover:bg-blue-800"
              >
                <ImagePlus className="w-3.5 h-3.5" />
                {TR.stampDialog.pickImageBtn}
              </button>
              <div className="text-[11px] text-slate-600 truncate">
                {imagePath ?? TR.stampDialog.noImageSelected}
              </div>
            </div>
          )}

          <div className="grid grid-cols-5 gap-2">
            {mode === 'dynamic' && (
              <div>
                <label className="block text-slate-600 mb-1">{TR.stampDialog.colorLabel}</label>
                <input
                  type="color"
                  value={colorHex}
                  onChange={(e) => setColorHex(e.target.value)}
                  className="w-full h-8 p-0.5 border border-slate-300 rounded cursor-pointer"
                />
              </div>
            )}
            <div>
              <label className="block text-slate-600 mb-1">{TR.stampDialog.opacityLabel}</label>
              <input
                type="number"
                min={0.1}
                max={1}
                step={0.05}
                value={opacity}
                onChange={(e) => setOpacity(Number(e.target.value) || 0.9)}
                className="w-full px-2 py-1.5 border border-slate-300 rounded"
              />
            </div>
            <div>
              <label className="block text-slate-600 mb-1">{TR.stampDialog.angleLabel}</label>
              <input
                type="number"
                min={-180}
                max={180}
                value={angleDeg}
                onChange={(e) => setAngleDeg(Number(e.target.value) || 0)}
                className="w-full px-2 py-1.5 border border-slate-300 rounded"
              />
            </div>
            <div>
              <label className="block text-slate-600 mb-1">{TR.stampDialog.widthLabel}</label>
              <input
                type="number"
                min={40}
                max={400}
                value={widthPt}
                onChange={(e) => setWidthPt(Number(e.target.value) || 180)}
                className="w-full px-2 py-1.5 border border-slate-300 rounded"
              />
            </div>
            <div>
              <label className="block text-slate-600 mb-1">{TR.stampDialog.heightLabel}</label>
              <input
                type="number"
                min={24}
                max={300}
                value={heightPt}
                onChange={(e) => setHeightPt(Number(e.target.value) || 56)}
                className="w-full px-2 py-1.5 border border-slate-300 rounded"
              />
            </div>
          </div>

          {mode === 'dynamic' && (
            <div className="p-4 rounded bg-slate-100 border border-slate-200 flex flex-col items-center">
              <div className="text-[10px] text-slate-500 mb-2 self-start">
                {TR.stampDialog.previewLabel}
              </div>
              <div
                style={{
                  borderColor: colorHex,
                  color: colorHex,
                  opacity,
                  transform: `rotate(${-angleDeg}deg)`,
                }}
                className="px-5 py-2 border-2 rounded-xs bg-white/80 text-center shadow-xs"
              >
                <div className="text-sm font-extrabold tracking-wide">{displayTitle}</div>
                {subParts.length > 0 && (
                  <div className="text-[10px] font-semibold mt-0.5">{subParts.join(' • ')}</div>
                )}
              </div>
            </div>
          )}
        </div>

        <div className="flex justify-end gap-2 px-4 py-3 bg-slate-50 border-t border-slate-200">
          <button
            type="button"
            onClick={() => setStampDialogOpen(false)}
            className="px-3 py-1.5 rounded border border-slate-300 bg-white text-xs text-slate-700 hover:bg-slate-100"
          >
            {TR.metadataDialog.cancel}
          </button>
          <button
            type="button"
            disabled={!activeDocId || (mode === 'image' && !imagePath)}
            onClick={() => void handlePlaceCenter()}
            className="px-3 py-1.5 rounded border border-blue-600 text-blue-700 bg-blue-50 text-xs font-semibold hover:bg-blue-100 disabled:opacity-50"
          >
            {TR.stampDialog.placeCenterBtn}
          </button>
          <button
            type="button"
            disabled={!activeDocId || (mode === 'image' && !imagePath)}
            onClick={handlePlaceInteractive}
            className="px-3 py-1.5 rounded bg-blue-700 text-white text-xs font-semibold hover:bg-blue-800 disabled:opacity-50"
          >
            {TR.stampDialog.placeOnPageBtn}
          </button>
        </div>
      </div>
    </div>
  );
};
