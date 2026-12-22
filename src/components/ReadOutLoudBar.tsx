import React, { useEffect, useRef } from 'react';
import {
  Pause,
  Play,
  RefreshCw,
  SkipBack,
  SkipForward,
  Square,
  Volume2,
  X,
} from 'lucide-react';
import { TR } from '../i18n/tr';
import { formatTtsProgressTr, pickBestVoiceForLang } from '../lib/accessibilityHelpers';
import { isTauriRuntime, pdfApi } from '../lib/ipc';
import { useWorkspaceStore } from '../state/workspaceStore';

export const ReadOutLoudBar: React.FC = () => {
  const {
    activeDocId,
    tabs,
    ttsBarOpen,
    ttsVoices,
    ttsSelectedVoiceId,
    ttsAutoLang,
    ttsRate,
    ttsVolume,
    ttsScope,
    ttsSentences,
    ttsActiveIndex,
    ttsPlaying,
    ttsPaused,
    setTtsBarOpen,
    setTtsSelectedVoiceId,
    setTtsAutoLang,
    setTtsRate,
    setTtsVolume,
    setTtsScope,
    loadTtsSentences,
    setTtsPlaybackState,
    stopTtsPlayback,
    setPrimaryPage,
    showToast,
  } = useWorkspaceStore();

  const runTokenRef = useRef(0);
  const activeBackendRef = useRef<'native' | 'web' | null>(null);
  const activeTab = activeDocId ? tabs[activeDocId] : undefined;
  const primaryPage = activeTab?.primaryPage ?? 1;

  // Sayfa kapsamındayken aktif sayfa değiştiğinde cümleleri yenile (oynatma yokken)
  useEffect(() => {
    if (!ttsBarOpen || !activeDocId || ttsPlaying) return;
    if (ttsScope === 'page') {
      void loadTtsSentences(primaryPage);
    }
  }, [ttsBarOpen, activeDocId, primaryPage, ttsScope, ttsPlaying, loadTtsSentences]);

  useEffect(() => {
    return () => {
      runTokenRef.current += 1;
      activeBackendRef.current = null;
    };
  }, []);

  if (!ttsBarOpen) return null;

  const currentSentence =
    ttsActiveIndex >= 0 && ttsActiveIndex < ttsSentences.length
      ? ttsSentences[ttsActiveIndex]
      : null;

  const speakSingleSentence = async (idx: number, token: number): Promise<boolean> => {
    const state = useWorkspaceStore.getState();
    const sent = state.ttsSentences[idx];
    if (!sent) return false;

    if (sent.page_number !== state.tabs[state.activeDocId ?? '']?.primaryPage) {
      setPrimaryPage(sent.page_number);
    }
    setTtsPlaybackState({ activeIndex: idx, playing: true, paused: false });

    const chosenVoice = pickBestVoiceForLang(
      state.ttsVoices,
      sent.detected_lang,
      state.ttsSelectedVoiceId,
      state.ttsAutoLang,
    );

    // Önce yerel Rust/Windows TTS motoru (OneCore / SAPI5 / espeak-ng)
    if (isTauriRuntime() && (!chosenVoice || !chosenVoice.id.startsWith('web:'))) {
      activeBackendRef.current = 'native';
      try {
        await pdfApi.speakTtsText({
          text: sent.text,
          voice_id: chosenVoice ? chosenVoice.id : null,
          lang: sent.detected_lang,
          rate: state.ttsRate,
          volume: state.ttsVolume,
        });
        return runTokenRef.current === token;
      } catch (err) {
        activeBackendRef.current = null;
        // Native TTS yoksa WebView speechSynthesis yedeğine düş
        if (typeof window === 'undefined' || !('speechSynthesis' in window)) {
          showToast('error', String(err));
          return false;
        }
      }
    }

    if (typeof window !== 'undefined' && 'speechSynthesis' in window) {
      activeBackendRef.current = 'web';
      return await new Promise<boolean>((resolve) => {
        try {
          window.speechSynthesis.cancel();
          const utter = new SpeechSynthesisUtterance(sent.text);
          utter.lang = sent.detected_lang;
          utter.rate = state.ttsRate;
          utter.volume = state.ttsVolume / 100;
          if (chosenVoice && chosenVoice.id.startsWith('web:')) {
            const rawUri = chosenVoice.id.slice(4);
            const match = window.speechSynthesis
              .getVoices()
              .find((v) => v.voiceURI === rawUri);
            if (match) utter.voice = match;
          }
          utter.onend = () => resolve(runTokenRef.current === token);
          utter.onerror = () => resolve(false);
          window.speechSynthesis.speak(utter);
        } catch {
          resolve(false);
        }
      });
    }

    showToast('info', TR.tts.noVoicesNotice);
    return false;
  };

  const handlePlayFrom = async (startIdx: number) => {
    let list = ttsSentences;
    if (list.length === 0) {
      list = await loadTtsSentences();
    }
    if (list.length === 0) {
      showToast('info', TR.tts.noSentences);
      return;
    }

    runTokenRef.current += 1;
    const token = runTokenRef.current;
    const clampedStart = Math.max(0, Math.min(list.length - 1, startIdx));

    for (let i = clampedStart; i < list.length; i += 1) {
      if (runTokenRef.current !== token) break;
      const ok = await speakSingleSentence(i, token);
      if (!ok || runTokenRef.current !== token) break;
    }

    if (runTokenRef.current === token) {
      activeBackendRef.current = null;
      setTtsPlaybackState({ playing: false, paused: false });
    }
  };

  const handlePauseToggle = () => {
    if (!ttsPlaying) {
      void handlePlayFrom(ttsActiveIndex >= 0 ? ttsActiveIndex : 0);
      return;
    }
    if (ttsPaused) {
      if (
        activeBackendRef.current === 'web' &&
        typeof window !== 'undefined' &&
        'speechSynthesis' in window
      ) {
        window.speechSynthesis.resume();
        setTtsPlaybackState({ paused: false });
      } else {
        void handlePlayFrom(ttsActiveIndex >= 0 ? ttsActiveIndex : 0);
      }
      return;
    }
    if (
      activeBackendRef.current === 'web' &&
      typeof window !== 'undefined' &&
      'speechSynthesis' in window
    ) {
      window.speechSynthesis.pause();
      setTtsPlaybackState({ paused: true });
      return;
    }
    // Yerel Rust TTS sürecini geçerli cümlede duraklat (devam et aynı cümleden başlar)
    runTokenRef.current += 1;
    activeBackendRef.current = null;
    setTtsPlaybackState({ playing: true, paused: true });
    if (isTauriRuntime()) {
      void pdfApi.stopTts().catch(() => {});
    }
  };

  const handleStop = async () => {
    runTokenRef.current += 1;
    activeBackendRef.current = null;
    await stopTtsPlayback();
  };

  const handleJump = (delta: number) => {
    if (ttsSentences.length === 0) return;
    const nextIdx = Math.max(
      0,
      Math.min(ttsSentences.length - 1, (ttsActiveIndex < 0 ? 0 : ttsActiveIndex) + delta),
    );
    const nextSent = ttsSentences[nextIdx];
    if (nextSent && nextSent.page_number !== primaryPage) {
      setPrimaryPage(nextSent.page_number);
    }
    if (ttsPlaying) {
      void handlePlayFrom(nextIdx);
    } else {
      setTtsPlaybackState({ activeIndex: nextIdx });
    }
  };

  return (
    <div className="fixed bottom-10 left-1/2 -translate-x-1/2 z-40 w-[min(92vw,860px)] bg-white/95 backdrop-blur border border-slate-300 rounded-xl shadow-2xl px-3.5 py-2.5 flex flex-col gap-2 text-xs">
      <div className="flex items-center gap-2 flex-wrap">
        <div className="flex items-center gap-1.5 font-bold text-indigo-900 mr-1">
          <Volume2 className="w-4 h-4 text-indigo-700" />
          <span>{TR.tts.title}</span>
        </div>

        <button
          type="button"
          title={TR.tts.prevSentence}
          onClick={() => handleJump(-1)}
          disabled={ttsSentences.length === 0}
          className="p-1.5 rounded border border-slate-300 hover:bg-slate-100 disabled:opacity-40"
        >
          <SkipBack className="w-3.5 h-3.5" />
        </button>

        {!ttsPlaying || ttsPaused ? (
          <button
            type="button"
            onClick={() =>
              ttsPaused
                ? handlePauseToggle()
                : void handlePlayFrom(ttsActiveIndex >= 0 ? ttsActiveIndex : 0)
            }
            disabled={!activeDocId}
            className="inline-flex items-center gap-1 px-2.5 py-1 rounded bg-indigo-700 text-white font-semibold hover:bg-indigo-800 disabled:opacity-50"
          >
            <Play className="w-3.5 h-3.5" />
            <span>{ttsPaused ? TR.tts.resume : TR.tts.play}</span>
          </button>
        ) : (
          <button
            type="button"
            onClick={handlePauseToggle}
            className="inline-flex items-center gap-1 px-2.5 py-1 rounded bg-amber-600 text-white font-semibold hover:bg-amber-700"
          >
            <Pause className="w-3.5 h-3.5" />
            <span>{TR.tts.pause}</span>
          </button>
        )}

        <button
          type="button"
          onClick={() => void handleStop()}
          className="inline-flex items-center gap-1 px-2 py-1 rounded border border-slate-300 text-slate-700 hover:bg-slate-100"
        >
          <Square className="w-3.5 h-3.5" />
          <span>{TR.tts.stop}</span>
        </button>

        <button
          type="button"
          title={TR.tts.nextSentence}
          onClick={() => handleJump(1)}
          disabled={ttsSentences.length === 0}
          className="p-1.5 rounded border border-slate-300 hover:bg-slate-100 disabled:opacity-40"
        >
          <SkipForward className="w-3.5 h-3.5" />
        </button>

        <select
          value={ttsScope}
          onChange={(e) => setTtsScope(e.target.value as 'page' | 'document')}
          className="px-2 py-1 border border-slate-300 rounded bg-white text-[11px]"
        >
          <option value="page">{TR.tts.scopePage}</option>
          <option value="document">{TR.tts.scopeDocument}</option>
        </select>

        <select
          value={ttsSelectedVoiceId ?? ''}
          onChange={(e) => setTtsSelectedVoiceId(e.target.value || null)}
          className="px-2 py-1 border border-slate-300 rounded bg-white text-[11px] max-w-[180px]"
          title={TR.tts.voiceLabel}
        >
          <option value="">{TR.tts.voiceAuto}</option>
          {ttsVoices.map((v) => (
            <option key={v.id} value={v.id}>
              {v.name} ({v.lang})
            </option>
          ))}
        </select>

        <label className="inline-flex items-center gap-1 text-[11px] text-slate-700">
          <input
            type="checkbox"
            checked={ttsAutoLang}
            onChange={(e) => setTtsAutoLang(e.target.checked)}
          />
          {TR.tts.autoLangToggle}
        </label>

        <button
          type="button"
          title={TR.tts.refreshText}
          onClick={() => void loadTtsSentences()}
          className="p-1.5 rounded border border-slate-300 hover:bg-slate-100 text-slate-700 ml-auto"
        >
          <RefreshCw className="w-3.5 h-3.5" />
        </button>

        <button
          type="button"
          title={TR.tts.closeTip}
          onClick={() => setTtsBarOpen(false)}
          className="p-1.5 rounded hover:bg-slate-200 text-slate-600"
        >
          <X className="w-3.5 h-3.5" />
        </button>
      </div>

      <div className="flex items-center gap-3 text-[11px] text-slate-600">
        <label className="inline-flex items-center gap-1.5 shrink-0">
          <span>{TR.tts.rateLabel}:</span>
          <input
            type="range"
            min={0.5}
            max={2}
            step={0.1}
            value={ttsRate}
            onChange={(e) => setTtsRate(Number(e.target.value))}
            className="w-20 accent-indigo-700"
          />
          <span className="font-mono w-7">{ttsRate.toFixed(1)}x</span>
        </label>

        <label className="inline-flex items-center gap-1.5 shrink-0">
          <span>{TR.tts.volumeLabel}:</span>
          <input
            type="range"
            min={0}
            max={100}
            step={5}
            value={ttsVolume}
            onChange={(e) => setTtsVolume(Number(e.target.value))}
            className="w-20 accent-indigo-700"
          />
          <span className="font-mono w-8">%{ttsVolume}</span>
        </label>

        <div className="flex-1 truncate px-2 py-0.5 rounded bg-slate-50 border border-slate-200 text-slate-800">
          {currentSentence ? (
            <>
              <span className="font-semibold text-indigo-800 mr-1.5">
                [{currentSentence.detected_lang}]
              </span>
              {currentSentence.text}
            </>
          ) : (
            <span className="text-slate-400">
              {ttsSentences.length === 0 ? TR.tts.noSentences : TR.tts.noVoicesNotice}
            </span>
          )}
        </div>

        <span className="font-mono text-[10px] text-slate-500 shrink-0">
          {currentSentence
            ? formatTtsProgressTr(
                ttsActiveIndex,
                ttsSentences.length,
                currentSentence.page_number,
              )
            : '0 / 0'}
        </span>
      </div>
    </div>
  );
};
