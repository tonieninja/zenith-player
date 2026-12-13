import { useEffect, useState } from 'react';
import { errorText, type Strings } from '../../i18n';
import {
  createRoom,
  getRoomCode,
  joinRoom,
  leaveRoom,
  refreshRoomPeerCount,
  roomPeerCount,
} from '../../plugins/listeningRoom';

export function RoomOptions({ t }: { t: Strings }) {
  const [code, setCode] = useState(getRoomCode);
  const [input, setInput] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [peers, setPeers] = useState(0);

  useEffect(() => {
    if (!code) return;
    const tick = () => void refreshRoomPeerCount().then(setPeers);
    tick();
    const iv = window.setInterval(tick, 8000);
    return () => window.clearInterval(iv);
  }, [code]);

  const enter = (opened: Promise<string | null>, failed: string) => {
    setBusy(true);
    setError('');
    opened
      .then(
        (c) => {
          if (!c) return setError(failed);
          setCode(c);
          setPeers(roomPeerCount());
        },
        () => setError(failed)
      )
      .finally(() => setBusy(false));
  };
  const join = () => {
    const c = input.trim().toUpperCase();
    if (c)
      enter(
        joinRoom(c).then((ok) => (ok ? c : null)),
        t.roomJoinFailed
      );
  };

  return (
    <>
      <p className="plugin-desc">{t.roomWebRtcHint}</p>
      {code ? (
        <>
          <div className="room-code-display">
            {t.roomCode}: <strong>{code}</strong>
          </div>
          <p className="plugin-desc">
            {t.roomPeers}: {peers}
          </p>
          <div className="option-actions">
            <button
              className="np-cancel-btn"
              type="button"
              onClick={() =>
                leaveRoom().then(
                  () => {
                    setCode('');
                    setPeers(0);
                    setError('');
                  },
                  (e) => setError(errorText(t, e))
                )
              }
            >
              {t.roomLeave}
            </button>
          </div>
        </>
      ) : (
        <div className="option-actions">
          <button
            className="np-create-btn"
            type="button"
            disabled={busy}
            onClick={() => enter(createRoom(), t.roomCreateFailed)}
          >
            {t.roomCreate}
          </button>
          <input
            className="settings-text-input is-short"
            placeholder={t.roomJoinPlaceholder}
            aria-label={t.roomJoinPlaceholder}
            value={input}
            onChange={(e) => setInput(e.target.value.toUpperCase())}
            onKeyDown={(e) => e.key === 'Enter' && join()}
            maxLength={6}
          />
          <button className="np-cancel-btn" type="button" disabled={busy} onClick={join}>
            {t.roomJoin}
          </button>
        </div>
      )}
      {error && <p className="plugin-desc">{error}</p>}
    </>
  );
}
