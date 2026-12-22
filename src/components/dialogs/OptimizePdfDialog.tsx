import React, { useEffect, useState } from 'react';
import { Archive, CheckCircle2, Loader2, Save, X } from 'lucide-react';
import { TR } from '../../i18n/tr';
import { pickSavePdfPath } from '../../lib/ipc';
import {
  formatBytesTr,
  formatReductionTr,
  OPTIMIZE_PRESETS,
  type OptimizePresetId,
} from '../../lib/optimizeHelpers';
import { useWorkspaceStore } from '../../state/workspaceStore';
import type { ImageRecompressionMode, OptimizeOptions, OptimizeRunOutcome } from '../../types/pdf';

export const OptimizePdfDialog: React.FC = () => {
  const {
    optimizeDialogOpen,
    setOptimizeDialogOpen,
    activeDocId,
    tabs,
    optimizeBusy,
    runOptimizeOnActiveDocument,
  } = useWorkspaceStore();

  const tab = activeDocId ? tabs[activeDocId] : undefined;
  const displayName = tab?.summary.display_name ?? 'belge.pdf';

  const [preset, setPreset] = useState<OptimizePresetId>('balanced');
  const [opts, setOpts] = useState<OptimizeOptions>({ ...OPTIMIZE_PRESETS.balanced });
  const [outcome, setOutcome] = useState<OptimizeRunOutcome | null>(null);

  useEffect(() => {
    if (optimizeDialogOpen) {
      setOutcome(null);
    }
  }, [optimizeDialogOpen]);

  if (!optimizeDialogOpen || !tab) return null;

  const applyPreset = (id: OptimizePresetId) => {
    setPreset(id);
    setOpts({ ...OPTIMIZE_PRESETS[id] });
  };

  const handleRun = async (saveCopy: boolean) => {
    let outPath: string | null = null;
    if (saveCopy) {
      const stem = displayName.replace(/\.pdf$/i, '') || 'belge';
      outPath = await pickSavePdfPath(`${stem}_sikistirilmis.pdf`);
      if (!outPath) return;
    }
    setOutcome(null);
    const res = await runOptimizeOnActiveDocument(opts, outPath);
    if (res) setOutcome(res);
  };

  return (
    <div className="fixed inset-0 z-50 bg-slate-900/45 flex items-center justify-center p-4">
      <div className="w-full max-w-2xl bg-white rounded-lg border border-slate-300 shadow-xl overflow-hidden text-xs">
        <div className="flex items-center justify-between px-4 py-3 bg-slate-50 border-b border-slate-200">
          <div className="flex items-center gap-2 font-bold text-slate-900 text-sm">
            <Archive className="w-4 h-4 text-emerald-700" />
            <span>{TR.optimizeDialogs.optimizeTitle}</span>
          </div>
          <button
            type="button"
            onClick={() => setOptimizeDialogOpen(false)}
            className="p-1 rounded hover:bg-slate-200 text-slate-600"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 space-y-3 max-h-[75vh] overflow-y-auto">
          <p className="text-slate-600">{TR.optimizeDialogs.optimizeSubtitle}</p>

          <div>
            <div className="font-semibold text-slate-800 mb-1.5">
              {TR.optimizeDialogs.presetLabel}
            </div>
            <div className="grid grid-cols-3 gap-2">
              {(
                [
                  ['web', TR.optimizeDialogs.presetWeb],
                  ['balanced', TR.optimizeDialogs.presetBalanced],
                  ['print', TR.optimizeDialogs.presetPrint],
                ] as [OptimizePresetId, string][]
              ).map(([id, label]) => (
                <button
                  key={id}
                  type="button"
                  onClick={() => applyPreset(id)}
                  className={`px-2.5 py-2 rounded border text-left font-medium transition ${
                    preset === id
                      ? 'border-emerald-600 bg-emerald-50 text-emerald-900'
                      : 'border-slate-300 bg-white text-slate-700 hover:bg-slate-50'
                  }`}
                >
                  {label}
                </button>
              ))}
            </div>
          </div>

          <div className="p-3 rounded border border-slate-200 bg-slate-50/70 space-y-2.5">
            <label className="flex items-center gap-2 font-semibold text-slate-800">
              <input
                type="checkbox"
                checked={opts.downsample_images}
                onChange={(e) => setOpts({ ...opts, downsample_images: e.target.checked })}
              />
              <span>{TR.optimizeDialogs.downsampleImages}</span>
            </label>

            {opts.downsample_images && (
              <div className="grid grid-cols-3 gap-2.5 pl-5">
                <div>
                  <label className="block text-slate-600 mb-0.5">
                    {TR.optimizeDialogs.colorTargetDpi}
                  </label>
                  <input
                    type="number"
                    min={72}
                    max={600}
                    value={opts.color_target_dpi}
                    onChange={(e) =>
                      setOpts({
                        ...opts,
                        color_target_dpi: Math.max(72, Math.min(600, Number(e.target.value) || 150)),
                      })
                    }
                    className="w-full px-2 py-1 rounded border border-slate-300 bg-white"
                  />
                </div>
                <div>
                  <label className="block text-slate-600 mb-0.5">
                    {TR.optimizeDialogs.grayTargetDpi}
                  </label>
                  <input
                    type="number"
                    min={72}
                    max={600}
                    value={opts.grayscale_target_dpi}
                    onChange={(e) =>
                      setOpts({
                        ...opts,
                        grayscale_target_dpi: Math.max(
                          72,
                          Math.min(600, Number(e.target.value) || 150),
                        ),
                      })
                    }
                    className="w-full px-2 py-1 rounded border border-slate-300 bg-white"
                  />
                </div>
                <div>
                  <label className="block text-slate-600 mb-0.5">
                    {TR.optimizeDialogs.thresholdDpi}
                  </label>
                  <input
                    type="number"
                    min={100}
                    max={1200}
                    value={opts.downsample_above_dpi}
                    onChange={(e) =>
                      setOpts({
                        ...opts,
                        downsample_above_dpi: Math.max(
                          100,
                          Math.min(1200, Number(e.target.value) || 225),
                        ),
                      })
                    }
                    className="w-full px-2 py-1 rounded border border-slate-300 bg-white"
                  />
                </div>
              </div>
            )}

            <div className="grid grid-cols-2 gap-3 pt-1">
              <div>
                <label className="block font-semibold text-slate-800 mb-1">
                  {TR.optimizeDialogs.imageRecompressLabel}
                </label>
                <select
                  value={opts.image_compression}
                  onChange={(e) =>
                    setOpts({
                      ...opts,
                      image_compression: e.target.value as ImageRecompressionMode,
                    })
                  }
                  className="w-full px-2 py-1.5 rounded border border-slate-300 bg-white"
                >
                  <option value="KeepExisting">{TR.optimizeDialogs.recompKeep}</option>
                  <option value="Jpeg">{TR.optimizeDialogs.recompJpeg}</option>
                  <option value="FlateLossless">{TR.optimizeDialogs.recompFlate}</option>
                </select>
              </div>
              {opts.image_compression === 'Jpeg' && (
                <div>
                  <label className="block font-semibold text-slate-800 mb-1">
                    {TR.optimizeDialogs.jpegQuality}: %{opts.jpeg_quality}
                  </label>
                  <input
                    type="range"
                    min={35}
                    max={100}
                    value={opts.jpeg_quality}
                    onChange={(e) =>
                      setOpts({ ...opts, jpeg_quality: Number(e.target.value) || 82 })
                    }
                    className="w-full accent-emerald-700"
                  />
                </div>
              )}
            </div>
          </div>

          <div className="p-3 rounded border border-slate-200 bg-slate-50/70 space-y-1.5">
            <div className="font-semibold text-slate-800 mb-1">
              {TR.optimizeDialogs.cleanupLabel}
            </div>
            {(
              [
                ['remove_unused_fonts', TR.optimizeDialogs.removeUnusedFonts],
                ['deduplicate_streams', TR.optimizeDialogs.dedupStreams],
                ['compress_streams', TR.optimizeDialogs.compressStreams],
                ['remove_unused_objects', TR.optimizeDialogs.removeUnusedObjects],
                ['remove_thumbnails', TR.optimizeDialogs.removeThumbnails],
                ['use_object_streams', TR.optimizeDialogs.useObjectStreams],
                ['remove_metadata', TR.optimizeDialogs.removeMetadata],
              ] as [keyof OptimizeOptions, string][]
            ).map(([field, label]) => (
              <label key={field} className="flex items-center gap-2 text-slate-700">
                <input
                  type="checkbox"
                  checked={Boolean(opts[field])}
                  onChange={(e) => setOpts({ ...opts, [field]: e.target.checked })}
                />
                <span>{label}</span>
              </label>
            ))}
          </div>

          {outcome && (
            <div className="p-3 rounded border border-emerald-300 bg-emerald-50 text-emerald-950 space-y-2">
              <div className="flex items-center gap-1.5 font-bold">
                <CheckCircle2 className="w-4 h-4 text-emerald-700" />
                <span>
                  {TR.optimizeDialogs.savingsLabel}:{' '}
                  {formatReductionTr(
                    outcome.report.saved_bytes,
                    outcome.report.reduction_percent,
                  )}
                </span>
              </div>
              <div className="grid grid-cols-4 gap-2 text-[11px]">
                <div>
                  <span className="text-slate-600">{TR.optimizeDialogs.originalSize}: </span>
                  <strong>{formatBytesTr(outcome.report.original_size_bytes)}</strong>
                </div>
                <div>
                  <span className="text-slate-600">{TR.optimizeDialogs.optimizedSize}: </span>
                  <strong>{formatBytesTr(outcome.report.optimized_size_bytes)}</strong>
                </div>
                <div>
                  <span className="text-slate-600">{TR.optimizeDialogs.imagesDownsampled}: </span>
                  <strong>{outcome.report.images_downsampled}</strong>
                </div>
                <div>
                  <span className="text-slate-600">{TR.optimizeDialogs.fontsRemoved}: </span>
                  <strong>{outcome.report.unused_fonts_removed}</strong>
                </div>
                <div>
                  <span className="text-slate-600">{TR.optimizeDialogs.streamsDeduped}: </span>
                  <strong>{outcome.report.duplicate_streams_merged}</strong>
                </div>
                <div>
                  <span className="text-slate-600">{TR.optimizeDialogs.objectsPruned}: </span>
                  <strong>{outcome.report.unused_objects_pruned}</strong>
                </div>
              </div>
            </div>
          )}
        </div>

        <div className="flex items-center justify-end gap-2 px-4 py-3 bg-slate-50 border-t border-slate-200">
          <button
            type="button"
            onClick={() => setOptimizeDialogOpen(false)}
            className="px-3 py-1.5 rounded border border-slate-300 bg-white hover:bg-slate-100 text-slate-700 font-medium"
          >
            {TR.pagesDialogs.common.close}
          </button>
          <button
            type="button"
            disabled={optimizeBusy}
            onClick={() => void handleRun(false)}
            className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded bg-slate-800 hover:bg-slate-900 disabled:opacity-50 text-white font-semibold"
          >
            {optimizeBusy ? (
              <Loader2 className="w-3.5 h-3.5 animate-spin" />
            ) : (
              <Archive className="w-3.5 h-3.5" />
            )}
            <span>
              {optimizeBusy ? TR.optimizeDialogs.optimizeRunningBtn : TR.optimizeDialogs.optimizeRunBtn}
            </span>
          </button>
          <button
            type="button"
            disabled={optimizeBusy}
            onClick={() => void handleRun(true)}
            className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded bg-emerald-700 hover:bg-emerald-800 disabled:opacity-50 text-white font-semibold"
          >
            <Save className="w-3.5 h-3.5" />
            <span>{TR.optimizeDialogs.optimizeSaveBtn}</span>
          </button>
        </div>
      </div>
    </div>
  );
};
