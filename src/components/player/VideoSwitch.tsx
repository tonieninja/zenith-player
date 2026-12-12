import type { Strings } from '../../i18n';

type Props = {
  t: Strings;
  /** Obraz jest na ekranie albo właśnie się ładuje. */
  video: boolean;
  busy: boolean;
  onAudio: () => void;
  onVideo: () => void;
};

export function VideoSwitch({ t, video, busy, onAudio, onVideo }: Props) {
  return (
    <div className="panel-tabs video-switch" role="group" aria-label={t.audioOrVideo}>
      <button
        type="button"
        className={`panel-tab${video ? '' : ' active'}`}
        aria-pressed={!video}
        onClick={onAudio}
      >
        {t.modeAudio}
      </button>
      <button
        type="button"
        className={`panel-tab${video ? ' active' : ''}${busy ? ' is-busy' : ''}`}
        aria-pressed={video}
        aria-busy={busy}
        data-testid="video-btn"
        onClick={onVideo}
      >
        {t.modeVideo}
      </button>
    </div>
  );
}
