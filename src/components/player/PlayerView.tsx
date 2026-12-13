import type { CSSProperties } from 'react';
import { Heart, ListMusic, ListPlus, Maximize2, Minimize2 } from 'lucide-react';
import { listCollections } from '../../api/library';
import type { Track } from '../../api/youtube';
import type { CastState } from '../../app/useCastState';
import type { Dialogs } from '../../app/useDialogs';
import type { KaraokeState } from '../../app/useKaraoke';
import type { LyricsLoader } from '../../app/useLyricsLoader';
import type { LyricsState } from '../../app/useLyricsState';
import type { MusicVideo } from '../../app/useMusicVideo';
import type { Navigation } from '../../app/useNavigation';
import type { PlayerState } from '../../app/usePlayerState';
import type { PlayItems } from '../../app/usePlayItems';
import type { PlaylistTargets } from '../../app/usePlaylistTargets';
import type { PluginStatesBag } from '../../app/usePluginStates';
import type { QueueView } from '../../app/useQueueActions';
import type { RadioQueue } from '../../app/useRadio';
import type { Ratings } from '../../app/useRatings';
import type { SeekControls } from '../../app/useSeek';
import type { TrackPages } from '../../app/useTrackPages';
import type { VolumeControls } from '../../app/useVolume';
import { isNativeAudio } from '../../audio/engine';
import type { Language, Strings } from '../../i18n';
import { wantsFurigana } from '../../lyrics/romanize';
import { useLyricsScale } from '../../lyrics/scale';
import { saveVocalLevel } from '../../plugins/karaoke';
import { isYouTubeVideoId } from '../../utils/covers';
import { lastFirst, lastPlaylist } from '../../utils/lastPlaylist';
import { Watch } from '../../utils/live';
import { ctxTrackAttr, isVideoTrackId } from '../../utils/tracks';
import { coverAttrs } from '../FeedUI';
import { LyricsSearch } from '../LyricsSearch';
import { LyricsSourceBar } from '../LyricsSourceBar';
import { LyricsTools } from '../LyricsTools';
import { PlainLyrics } from '../PlainLyrics';
import { RadioChips } from '../queue/RadioChips';
import { ExplicitBadge } from '../ui/ExplicitBadge';
import { PopoverMenu } from '../ui/PopoverMenu';
import { CinemaClock } from './CinemaClock';
import { Comments } from './Comments';
import { CoverVideo } from './CoverVideo';
import { PlayerLyricsRail } from './PlayerLyricsRail';
import { UpNextItem } from './UpNextItem';
import { VideoSwitch } from './VideoSwitch';
import { VoteCounts } from './VoteCounts';

interface PlayerViewProps {
  currentTrack: Track;
  player: PlayerState;
  dialogs: Dialogs;
  castState: CastState;
  lyricsState: LyricsState;
  lang: Language;
  t: Strings;
  plugins: PluginStatesBag;
  isSaved: boolean;
  nav: Navigation;
  cinema: { on: boolean; idle: boolean; setCinema: (next: boolean) => void };
  toggleCinema: () => void;
  lyricsLoader: LyricsLoader;
  radioQueue: RadioQueue;
  playItems: PlayItems;
  ratings: Ratings;
  targets: PlaylistTargets;
  seek: SeekControls;
  volumeUi: VolumeControls;
  pages: TrackPages;
  karaoke: KaraokeState;
  video: MusicVideo;
  queueView: QueueView;
}

export function PlayerView({
  currentTrack,
  player,
  dialogs,
  castState,
  lyricsState,
  lang,
  t,
  plugins,
  isSaved,
  nav,
  cinema,
  toggleCinema,
  lyricsLoader,
  radioQueue,
  playItems,
  ratings,
  targets,
  seek,
  volumeUi,
  pages,
  karaoke,
  video,
  queueView,
}: PlayerViewProps) {
  const {
    lyricsLoading,
    lyrics,
    panelTab,
    setPanelTab,
    relatedLoading,
    relatedFailed,
    related,
    lyricProviders,
    lyricsProvider,
    lyricsPrefs,
    setLyricsProvider,
    setLyricsSearchFor,
    lyricsSearchFor,
  } = lyricsState;
  const {
    coverVideoShown,
    musicVideoOn,
    videoWanted,
    setCoverVideoShown,
    onNoPicture,
    videoMode,
    videoBusy,
    chooseAudio,
    chooseVideo,
  } = video;
  const { playing, volume, audioRef, buffering, playingFrom, playingFromIdRef, duration } = player;
  const { coverWheelRef, coverVolHint } = volumeUi;
  const { refsTrackId, currentRefs, openTrackArtist, openTrackAlbum } = pages;
  const { openPlayingFrom, handleItemClick } = playItems;
  const { pluginStates, togglePlugin } = plugins;
  const { toggleSave } = ratings;
  const { setPlAdded, setPlLast, listTargets, plAdded, pickPlaylist, plLast } = targets;
  const { setLibCollections } = dialogs;
  const { cast } = castState;
  const { seekTo, onLyricLineClick } = seek;
  const { radio, tuneRadio } = radioQueue;
  const { upNextTracks, playUpNext } = queueView;
  const { fetchRelatedForTrack, searchLyrics, getLyricProgress } = lyricsLoader;
  const { openSettings } = nav;
  const { casting, vocalsOff, karaokeJob, toggleVocals, vocalLevel, setVocalLevel } = karaoke;
  const lyricsScale = useLyricsScale();
  const synced = lyrics?.synced;
  return (
    <div
      className={`content-scrollable player-view${lyricsLoading || lyrics?.synced?.length || lyrics?.text ? '' : ' no-lyrics'}${cinema.on && coverVideoShown && musicVideoOn ? ' with-video on-dark' : ''}`}
    >
      {cinema.on && <CinemaClock />}
      <div className="player-view-inner">
        <div className="player-col-cover">
          <Watch live={playing}>
            {(on) => (
              <div
                className={`player-view-art${on ? '' : ' is-paused'}${coverVideoShown && musicVideoOn ? ' has-video' : ''}`}
              >
                {/* światło pod okładką to rozmyta ona sama, więc ma jej kolory bez liczenia palety */}
                <img
                  aria-hidden="true"
                  alt=""
                  className="player-view-cover-glow"
                  decoding="async"
                  {...coverAttrs(currentTrack, 'large')}
                />
                <div
                  className={`player-view-cover-wrap${coverVideoShown && musicVideoOn ? ' has-video' : ''}`}
                  ref={coverWheelRef}
                  title={`${Math.round(volume * 100)}%`}
                >
                  <img
                    loading="eager"
                    decoding="async"
                    alt=""
                    className="player-view-cover"
                    fetchPriority="high"
                    {...coverAttrs(currentTrack, 'large')}
                  />
                  {musicVideoOn && isYouTubeVideoId(currentTrack.id) && (
                    <Watch live={buffering}>
                      {(busy) => (
                        <CoverVideo
                          key={currentTrack.id}
                          audio={audioRef.current}
                          trackId={currentTrack.id}
                          buffering={busy}
                          full={cinema.on}
                          wanted={videoWanted === currentTrack.id}
                          onShown={setCoverVideoShown}
                          onNone={onNoPicture}
                        />
                      )}
                    </Watch>
                  )}
                  <div className={`cover-vol-badge ${coverVolHint !== null ? 'show' : ''}`}>
                    {coverVolHint !== null ? `${coverVolHint}%` : `${Math.round(volume * 100)}%`}
                  </div>
                </div>
              </div>
            )}
          </Watch>
          <div className="player-view-meta">
            <div key={currentTrack.id} className="player-view-heading">
              <h1 className="player-view-title" title={currentTrack.title}>
                {currentTrack.title}
              </h1>
              {refsTrackId || currentRefs?.artistId ? (
                <button
                  type="button"
                  className="player-view-artist link-btn"
                  title={currentTrack.artist}
                  onClick={() => void openTrackArtist()}
                >
                  <span>
                    <ExplicitBadge on={currentTrack.explicit} />
                    {currentTrack.artist}
                  </span>
                </button>
              ) : (
                <div className="player-view-artist" title={currentTrack.artist}>
                  <span>
                    <ExplicitBadge on={currentTrack.explicit} />
                    {currentTrack.artist}
                  </span>
                </div>
              )}
              {currentRefs?.albumId && currentRefs.album && (
                <button
                  type="button"
                  className="player-view-album link-btn"
                  onClick={() => void openTrackAlbum()}
                >
                  {currentRefs.album}
                </button>
              )}
            </div>
            {playingFrom && (
              <div className="player-view-from">
                <ListMusic size={14} aria-hidden="true" />
                {t.playingFrom}{' '}
                {playingFromIdRef.current ? (
                  <button type="button" className="link-btn" onClick={openPlayingFrom}>
                    <strong>{playingFrom}</strong>
                  </button>
                ) : (
                  <strong>{playingFrom}</strong>
                )}
              </div>
            )}
            {pluginStates['dislike-count'] && <VoteCounts id={currentTrack.id} lang={lang} />}
            <div className="player-view-actions">
              <button
                type="button"
                className={`primary-action-btn is-icon${isSaved ? ' is-saved' : ''}`}
                aria-pressed={isSaved}
                aria-label={t.save}
                title={isSaved ? t.saved : t.save}
                onClick={toggleSave}
              >
                <Heart size={17} fill={isSaved ? 'currentColor' : 'none'} aria-hidden="true" />
              </button>
              {isVideoTrackId(currentTrack.id) && (
                <PopoverMenu
                  align="left"
                  ariaLabel={t.addToPlaylist}
                  triggerClassName="primary-action-btn is-icon"
                  onOpen={() => {
                    setPlAdded([]);
                    setPlLast(lastPlaylist());
                    void listCollections().then(setLibCollections);
                  }}
                  trigger={<ListPlus size={17} aria-hidden="true" />}
                  items={lastFirst(
                    listTargets
                      .filter((x) => !x.online || isYouTubeVideoId(currentTrack.id))
                      .map((x) => ({
                        key: x.key,
                        section: x.section,
                        label: x.label,
                        keepOpen: x.key !== 'collection:new',
                        mark: plAdded.includes(x.key) ? t.addedMark : undefined,
                        onSelect: () => pickPlaylist(x.key, () => x.add([currentTrack])),
                      })),
                    plLast,
                    (i) => i.key,
                    (i) => i.section
                  )}
                />
              )}
              {isYouTubeVideoId(currentTrack.id) && !cast.status && (
                <VideoSwitch
                  t={t}
                  video={videoMode}
                  busy={videoBusy}
                  onAudio={chooseAudio}
                  onVideo={chooseVideo}
                />
              )}
              <button
                type="button"
                className="primary-action-btn is-icon"
                aria-label={cinema.on ? t.exitFullScreen : t.fullScreen}
                title={`${cinema.on ? t.exitFullScreen : t.fullScreen} (F11)`}
                data-testid="cinema-btn"
                onClick={toggleCinema}
              >
                {cinema.on ? (
                  <Minimize2 size={17} aria-hidden="true" />
                ) : (
                  <Maximize2 size={17} aria-hidden="true" />
                )}
              </button>
            </div>
          </div>
        </div>

        <div className="player-col-upnext">
          <div className="player-view-section h-full">
            <div className="panel-tabs">
              <button
                className={`panel-tab ${panelTab === 'upnext' ? 'active' : ''}`}
                onClick={() => setPanelTab('upnext')}
              >
                {t.upNext}
              </button>
              <button
                className={`panel-tab ${panelTab === 'related' ? 'active' : ''}`}
                onClick={() => setPanelTab('related')}
              >
                {t.relatedTab}
              </button>
              <button
                className={`panel-tab ${panelTab === 'comments' ? 'active' : ''}`}
                onClick={() => setPanelTab('comments')}
              >
                {t.commentsTab}
              </button>
            </div>
            {panelTab === 'comments' ? (
              <Watch live={duration}>
                {(length) => (
                  <Comments
                    key={currentTrack.id}
                    id={currentTrack.id}
                    lang={lang}
                    duration={length}
                    onSeek={seekTo}
                  />
                )}
              </Watch>
            ) : panelTab === 'upnext' ? (
              <>
                <RadioChips radio={radio} label={t.radioTune} onTune={tuneRadio} />
                <div className="up-next-list-full">
                  {upNextTracks.length === 0 ? (
                    <div className="up-next-empty">{t.upNextEmpty}</div>
                  ) : (
                    upNextTracks.map((track, i) => (
                      <UpNextItem
                        key={`${track.id}-${i}`}
                        track={track}
                        index={i}
                        onPlay={playUpNext}
                      />
                    ))
                  )}
                </div>
              </>
            ) : (
              <div className="related-panel">
                {relatedLoading ? (
                  <div className="up-next-empty">{t.loadingRelated}</div>
                ) : relatedFailed ? (
                  <div className="up-next-empty">
                    <p>{t.loadFailed}</p>
                    <button
                      type="button"
                      className="primary-action-btn"
                      onClick={() => currentTrack && fetchRelatedForTrack(currentTrack)}
                    >
                      {t.retry}
                    </button>
                  </div>
                ) : !related || (related.sections.length === 0 && !related.about) ? (
                  <div className="up-next-empty">{t.relatedEmpty}</div>
                ) : (
                  <>
                    {related.sections.map((section, sIdx) => (
                      <div key={`${section.title}-${sIdx}`} className="related-section">
                        <h5 className="related-section-title">{section.title}</h5>
                        <div className="related-section-items">
                          {section.items.slice(0, 8).map((item) => (
                            <button
                              key={item.id}
                              data-ctx-track={ctxTrackAttr(item)}
                              className={`up-next-item related-item-${item.type}`}
                              onClick={() => handleItemClick(item, section.title, section.items)}
                            >
                              <img
                                loading="lazy"
                                decoding="async"
                                alt=""
                                className="up-next-cover"
                                {...coverAttrs(item, 'thumb')}
                              />
                              <div className="up-next-meta">
                                <span className="up-next-title">{item.title}</span>
                                <span className="up-next-artist">
                                  <ExplicitBadge on={item.explicit} />
                                  {item.artist}
                                </span>
                              </div>
                            </button>
                          ))}
                        </div>
                      </div>
                    ))}
                    {related.about && (
                      <div className="related-section">
                        <h5 className="related-section-title">{t.aboutArtist}</h5>
                        <p className="related-about-text">{related.about}</p>
                      </div>
                    )}
                  </>
                )}
              </div>
            )}
          </div>
        </div>

        <div className="player-col-lyrics">
          <div className="player-view-section h-full">
            <div
              className="lyrics-panel-full"
              style={{ '--lyrics-scale': lyricsScale / 100 } as CSSProperties}
            >
              <LyricsSourceBar
                providers={lyricProviders}
                selected={lyricsProvider}
                lyrics={lyrics}
                loading={lyricsLoading}
                top={lyricsPrefs.order[0]}
                lang={lang}
                onSelect={setLyricsProvider}
                onSearch={() => setLyricsSearchFor(currentTrack?.id ?? null)}
                onManage={() => openSettings('lyrics', 'lyrics-sources')}
              />
              {currentTrack && (
                <LyricsTools
                  key={currentTrack.id}
                  trackId={currentTrack.id}
                  overlay={pluginStates['lyrics-overlay']}
                  secondScreen={pluginStates['second-screen-lyrics']}
                  lang={lang}
                  onToggle={togglePlugin}
                  kanji={wantsFurigana(
                    lyrics?.synced?.map((l) => l.text).join('\n') ?? lyrics?.text ?? ''
                  )}
                  karaoke={
                    isNativeAudio() && !casting
                      ? {
                          off: vocalsOff,
                          job: karaokeJob,
                          toggle: () => void toggleVocals(),
                          level: vocalLevel,
                          setLevel: (v) => {
                            saveVocalLevel(v);
                            setVocalLevel(v);
                          },
                        }
                      : undefined
                  }
                />
              )}
              <div className="lyrics-text-content">
                {lyricsLoading ? (
                  t.loadingLyrics
                ) : currentTrack &&
                  (lyricsSearchFor === currentTrack.id ||
                    !(lyrics?.synced?.length || lyrics?.text)) ? (
                  <LyricsSearch
                    key={currentTrack.id}
                    track={currentTrack}
                    lyrics={lyrics}
                    lang={lang}
                    onSearch={searchLyrics}
                    onCancel={
                      lyrics?.synced?.length || lyrics?.text
                        ? () => setLyricsSearchFor(null)
                        : undefined
                    }
                  />
                ) : synced && synced.length > 0 ? (
                  <Watch live={playing}>
                    {(on) => (
                      <PlayerLyricsRail
                        synced={synced}
                        resetKey={currentTrack?.id}
                        onLineClick={onLyricLineClick}
                        getProgress={getLyricProgress}
                        playing={on}
                        translateTo={lang}
                      />
                    )}
                  </Watch>
                ) : lyrics?.text ? (
                  <PlainLyrics text={lyrics.text} translateTo={lang} className="lyrics-plain" />
                ) : null}
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
