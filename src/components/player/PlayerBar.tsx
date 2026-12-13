import {
  Cast,
  Disc3,
  Heart,
  ListMusic,
  Loader2,
  Pause,
  PictureInPicture2,
  Play,
  Repeat,
  Repeat1,
  RotateCcw,
  RotateCw,
  Shuffle,
  SkipBack,
  SkipForward,
  Star,
  Volume1,
  Volume2,
  VolumeX,
} from 'lucide-react';
import type { CastState } from '../../app/useCastState';
import type { Dialogs } from '../../app/useDialogs';
import type { HistoryNav } from '../../app/useHistoryNav';
import type { Navigation } from '../../app/useNavigation';
import type { PlayerState } from '../../app/usePlayerState';
import type { PlayItems } from '../../app/usePlayItems';
import type { PluginStatesBag } from '../../app/usePluginStates';
import { type ProgressUi, useWave } from '../../app/useProgressPaint';
import type { QueueModes } from '../../app/useQueueModes';
import type { Ratings } from '../../app/useRatings';
import type { SeekControls } from '../../app/useSeek';
import type { TrackPages } from '../../app/useTrackPages';
import type { Transport } from '../../app/useTransport';
import type { VolumeControls } from '../../app/useVolume';
import type { CastDevice } from '../../hooks/useCast';
import { useSwipe } from '../../hooks/useSwipe';
import type { Strings } from '../../i18n';
import type { AbLoopState } from '../../plugins/abLoop';
import { isYouTubeVideoId } from '../../utils/covers';
import { isEpisode } from '../../utils/episodes';
import { Watch } from '../../utils/live';
import { coverAttrs } from '../FeedUI';
import { ExplicitBadge } from '../ui/ExplicitBadge';
import { sliderKeyValue } from '../ui/keyboard';
import { CastButton } from './CastButton';
import { EffectsButton } from './EffectsButton';
import { ProgressMarks } from './ProgressMarks';
import { SleepTimerButton } from './SleepTimerButton';

interface PlayerBarProps {
  player: PlayerState;
  dialogs: Dialogs;
  abLoop: AbLoopState;
  castState: CastState;
  t: Strings;
  plugins: PluginStatesBag;
  isSaved: boolean;
  nav: Navigation;
  pageHistory: HistoryNav;
  progressUi: ProgressUi;
  playItems: PlayItems;
  transport: Transport;
  startCast: (device: CastDevice) => Promise<void>;
  modes: QueueModes;
  ratings: Ratings;
  seek: SeekControls;
  volumeUi: VolumeControls;
  pages: TrackPages;
}

export function PlayerBar({
  player,
  dialogs,
  abLoop,
  castState,
  t,
  plugins,
  isSaved,
  nav,
  pageHistory,
  progressUi,
  playItems,
  transport,
  startCast,
  modes,
  ratings,
  seek,
  volumeUi,
  pages,
}: PlayerBarProps) {
  const {
    currentTrack,
    playingFrom,
    playingFromIdRef,
    shuffleOn,
    mixOn,
    setMixOn,
    playing,
    buffering,
    loopMode,
    progressRef,
    audio,
  } = player;
  const duration = player.duration.useValue();
  const wave = useWave(player, duration);
  const { openPlayer, activeTab, openSettings } = nav;
  const { refsTrackId, currentRefs, openTrackArtist } = pages;
  const { cast, shownMuted, shownVolume } = castState;
  const { openPlayingFrom } = playItems;
  const { toggleShuffle, cycleLoop, toggleMute } = modes;
  const { playPrev, togglePlay, playNext } = transport;
  const {
    progressScrubbing,
    progressTrackRef,
    seekTo,
    onProgressPointerDown,
    onProgressPointerMove,
    onProgressPointerUp,
    onProgressPointerCancel,
    onProgressPointerLeave,
    progressTipRef,
    marks,
  } = seek;
  const {
    progressTimeElRef,
    progressFillRef,
    progressHandleRef,
    showRemaining,
    setShowRemaining,
    durationTimeElRef,
  } = progressUi;
  const { toggleSave } = ratings;
  const { leavePlayer } = pageHistory;
  const { volumeBlockRef, handleVolumeClick, setVolumeTo } = volumeUi;
  const { queueOpen, setQueueOpen } = dialogs;
  const { pluginStates, togglePlugin } = plugins;

  // przy odcinku losowanie i powtarzanie ustępują miejsca skokom, a ich skróty działają dalej
  const episode = isEpisode(currentTrack);
  const jump = (by: number, label: string) => (
    <button
      type="button"
      className="control-icon-btn pb-jump"
      aria-label={label}
      title={label}
      onClick={() => seekTo(Math.min(Math.max(0, progressRef.current + by), duration || Infinity))}
    >
      {by < 0 ? <RotateCcw size={26} /> : <RotateCw size={26} />}
      <span aria-hidden="true">{Math.abs(by)}</span>
    </button>
  );
  const swipe = useSwipe({
    left: () => playNext(),
    right: playPrev,
    up: () => currentTrack && openPlayer(),
    down: () => activeTab === 'player' && leavePlayer(),
  });

  return (
    <footer className="player-bar">
      <div
        {...swipe}
        className={`player-now-playing-block ${currentTrack ? 'clickable' : ''}`}
        onClick={() => currentTrack && openPlayer()}
      >
        {currentTrack && (
          <>
            <img
              loading="lazy"
              decoding="async"
              alt=""
              className="player-mini-cover"
              {...coverAttrs(currentTrack, 'thumb')}
            />
            <div className="player-mini-info">
              <span className="player-title" title={currentTrack.title}>
                {currentTrack.title}
              </span>
              {refsTrackId || currentRefs?.artistId ? (
                <button
                  type="button"
                  className="player-artist link-btn"
                  title={currentTrack.artist}
                  onClick={(e) => {
                    e.stopPropagation();
                    void openTrackArtist();
                  }}
                >
                  <ExplicitBadge on={currentTrack.explicit} />
                  {currentTrack.artist}
                </button>
              ) : (
                <span className="player-artist" title={currentTrack.artist}>
                  <ExplicitBadge on={currentTrack.explicit} />
                  {currentTrack.artist}
                </span>
              )}
              {playingFrom &&
                !cast.status &&
                (playingFromIdRef.current ? (
                  <button
                    type="button"
                    className="player-from-line link-btn"
                    title={`${t.playingFrom} ${playingFrom}`}
                    onClick={(e) => {
                      e.stopPropagation();
                      openPlayingFrom();
                    }}
                  >
                    <ListMusic size={12} aria-hidden />
                    <span>{playingFrom}</span>
                  </button>
                ) : (
                  <span className="player-from-line" title={`${t.playingFrom} ${playingFrom}`}>
                    <ListMusic size={12} aria-hidden />
                    <span>{playingFrom}</span>
                  </span>
                ))}
              {cast.status && (
                <span className="player-cast-line">
                  <Cast size={12} aria-hidden />
                  <span>{t.castingTo.replace('{device}', () => cast.status?.device ?? '')}</span>
                </span>
              )}
            </div>
          </>
        )}
      </div>

      <div className="player-core-controls">
        <div className="playback-buttons-group">
          {!episode && (
            <button
              type="button"
              className={`control-icon-btn pb-mode-btn ${shuffleOn ? 'active' : ''}`}
              aria-label={mixOn ? t.shuffleMix : t.shuffle}
              aria-pressed={mixOn ? 'mixed' : shuffleOn}
              title={mixOn ? t.shuffleMix : t.shuffle}
              onClick={() => (shuffleOn && !mixOn ? setMixOn(true) : toggleShuffle())}
            >
              <Shuffle size={18} />
              {mixOn && <Star size={9} className="pb-mix-star" fill="currentColor" />}
            </button>
          )}
          <button
            type="button"
            className="control-icon-btn"
            aria-label={t.previousTrack}
            title={t.previousTrack}
            onClick={playPrev}
          >
            <SkipBack size={22} />
          </button>
          {episode && jump(-15, t.seekBack15)}
          <Watch live={playing}>
            {(on) => (
              <button
                type="button"
                className="main-play-pause-circle"
                onClick={togglePlay}
                aria-label={on ? t.pause : t.play}
                title={on ? t.pause : t.play}
              >
                <Watch live={buffering}>
                  {(busy) =>
                    busy ? (
                      <Loader2 size={24} className="spin-icon" />
                    ) : on ? (
                      <Pause size={24} fill="currentColor" strokeWidth={0} />
                    ) : (
                      <Play size={24} fill="currentColor" />
                    )
                  }
                </Watch>
              </button>
            )}
          </Watch>
          {episode && jump(30, t.seekForward30)}
          <button
            type="button"
            className="control-icon-btn"
            aria-label={t.nextTrack}
            title={t.nextTrack}
            onClick={() => playNext()}
          >
            <SkipForward size={22} />
          </button>
          {!episode && (
            <button
              type="button"
              className={`control-icon-btn pb-mode-btn ${loopMode === 'off' ? '' : 'active'}`}
              aria-label={loopMode === 'one' ? t.loopOne : loopMode === 'all' ? t.loopAll : t.loop}
              aria-pressed={loopMode !== 'off'}
              title={loopMode === 'one' ? t.loopOne : loopMode === 'all' ? t.loopAll : t.loop}
              onClick={cycleLoop}
            >
              {loopMode === 'one' ? <Repeat1 size={18} /> : <Repeat size={18} />}
            </button>
          )}
        </div>
        <div className={`progress-bar-wrapper${progressScrubbing ? ' scrubbing' : ''}`}>
          <span ref={progressTimeElRef} className="progress-time-text" />
          <div
            ref={progressTrackRef}
            className={`progress-bar-track${wave ? ' has-wave' : ''}`}
            role="slider"
            tabIndex={duration > 0 ? 0 : -1}
            aria-label={t.seekLabel}
            aria-valuemin={0}
            aria-valuemax={Math.round(duration)}
            aria-valuenow={0}
            onKeyDown={(e) => {
              const max = Math.max(0, duration - 0.5);
              const next = sliderKeyValue(e.key, progressRef.current, 5, max);
              if (next === null || !duration) return;
              e.preventDefault();
              seekTo(next);
            }}
            onPointerDown={onProgressPointerDown}
            onPointerMove={onProgressPointerMove}
            onPointerUp={onProgressPointerUp}
            onPointerCancel={onProgressPointerCancel}
            onPointerLeave={onProgressPointerLeave}
          >
            <div ref={progressTipRef} className="progress-tip" hidden aria-hidden />
            {marks && duration > 0 && <ProgressMarks marks={marks} duration={duration} />}
            <div ref={progressFillRef} className="progress-bar-fill" />
            {wave && (
              <div className="progress-wave" style={{ maskImage: wave, WebkitMaskImage: wave }} />
            )}
            {abLoop.a !== null && duration > 0 && (
              <div
                className="ab-marker ab-a"
                style={{ left: `${(abLoop.a / duration) * 100}%` }}
                title="A"
              />
            )}
            {abLoop.b !== null && duration > 0 && (
              <div
                className="ab-marker ab-b"
                style={{ left: `${(abLoop.b / duration) * 100}%` }}
                title="B"
              />
            )}
            {abLoop.active && abLoop.a !== null && abLoop.b !== null && duration > 0 && (
              <div
                className="ab-loop-region"
                style={{
                  left: `${(abLoop.a! / duration) * 100}%`,
                  width: `${((abLoop.b! - abLoop.a!) / duration) * 100}%`,
                }}
              />
            )}
            <div
              ref={progressHandleRef}
              className={`progress-bar-handle${progressScrubbing ? ' dragging' : ''}`}
            />
          </div>
          <button
            type="button"
            className="progress-time-text remaining-toggle"
            title={showRemaining ? t.remainingLabel : t.durationLabel}
            onClick={() => setShowRemaining((v) => !v)}
          >
            <span ref={durationTimeElRef} />
          </button>
        </div>
      </div>

      <div className="player-extra-controls-group">
        {currentTrack && isYouTubeVideoId(currentTrack.id) && (
          <button
            type="button"
            className={`ytm-rating-btn${isSaved ? ' active' : ''}`}
            aria-pressed={isSaved}
            aria-label={isSaved ? t.saved : t.save}
            title={isSaved ? t.saved : t.save}
            data-testid="bar-fav"
            onClick={toggleSave}
          >
            <Heart size={18} fill={isSaved ? 'currentColor' : 'none'} />
          </button>
        )}
        <button
          type="button"
          className={`extra-icon-btn lyrics-toggle-btn ${activeTab === 'player' ? 'active' : ''}`}
          aria-label={t.nowPlaying}
          title={t.nowPlaying}
          aria-pressed={activeTab === 'player'}
          disabled={!currentTrack}
          data-testid="lyrics-toggle"
          onClick={() => {
            if (activeTab === 'player') leavePlayer();
            else if (currentTrack) openPlayer();
          }}
        >
          <Disc3 size={20} />
        </button>
        <EffectsButton
          t={t}
          canLoop={!!currentTrack}
          getTime={() => audio.currentTime || progressRef.current}
          onEqualizer={() => openSettings('sound', 'equalizer')}
        />
        <SleepTimerButton t={t} />
        <CastButton
          status={cast.status}
          devices={cast.devices}
          scanning={cast.scanning}
          onScan={() => void cast.scan()}
          onPick={(d) => void startCast(d)}
          onStop={cast.disconnect}
          onPhone={() => openSettings('devices', 'remote-control')}
          t={t}
        />
        <div className="volume-control-block" ref={volumeBlockRef} data-testid="volume-block">
          <button
            type="button"
            className={`extra-icon-btn${shownMuted || shownVolume === 0 ? ' volume-muted-icon' : ''}`}
            aria-label={shownMuted || shownVolume === 0 ? t.unmute : t.mute}
            title={shownMuted || shownVolume === 0 ? t.unmute : t.mute}
            onClick={toggleMute}
          >
            {shownMuted || shownVolume === 0 ? (
              <VolumeX size={20} />
            ) : shownVolume < 0.5 ? (
              <Volume1 size={20} />
            ) : (
              <Volume2 size={20} />
            )}
          </button>
          <div
            className="volume-bar-track"
            role="slider"
            tabIndex={0}
            aria-label={t.volume}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={shownMuted ? 0 : Math.round(shownVolume * 100)}
            aria-valuetext={`${shownMuted ? 0 : Math.round(shownVolume * 100)}%`}
            onPointerDown={(e) => {
              if (e.button !== 0) return;
              e.currentTarget.setPointerCapture(e.pointerId);
              handleVolumeClick(e);
            }}
            onPointerMove={(e) => {
              if (e.currentTarget.hasPointerCapture(e.pointerId)) handleVolumeClick(e);
            }}
            onKeyDown={(e) => {
              const next = sliderKeyValue(e.key, shownMuted ? 0 : shownVolume, 0.05, 1);
              if (next === null) return;
              e.preventDefault();
              setVolumeTo(Math.round(next * 100) / 100);
            }}
          >
            <div
              className={`volume-bar-fill ${shownMuted ? 'muted' : ''}`}
              style={{ width: `${shownMuted ? 0 : shownVolume * 100}%` }}
            ></div>
          </div>
          <span className="volume-pct">
            {shownMuted ? '0%' : `${Math.round(shownVolume * 100)}%`}
          </span>
        </div>
        <button
          type="button"
          className={`extra-icon-btn queue-toggle-btn ${queueOpen ? 'active' : ''}`}
          aria-label={t.openQueue}
          aria-expanded={queueOpen}
          onClick={() => setQueueOpen((o) => !o)}
        >
          <ListMusic size={20} />
        </button>
        <button
          type="button"
          className={`extra-icon-btn mini-toggle-btn ${pluginStates['mini-player'] ? 'active' : ''}`}
          aria-label={t['pluginName_mini-player']}
          title={t['pluginName_mini-player']}
          aria-pressed={!!pluginStates['mini-player']}
          data-testid="mini-toggle"
          onClick={() => togglePlugin('mini-player')}
        >
          <PictureInPicture2 size={20} />
        </button>
      </div>
    </footer>
  );
}
