import { useEffect, useState } from 'react';
import { Puzzle } from 'lucide-react';
import { errorText, type Strings } from '../i18n';
import {
  installUserPlugin,
  listUserPlugins,
  pickPluginFolder,
  removeUserPlugin,
  setUserPluginEnabled,
  type UserPlugin,
} from '../api/userPlugins';

/** Wtyczki dodane przez użytkownika z folderu; kod działa w piaskownicy po stronie silnika. */
export function UserPlugins({ t }: { t: Record<string, string> }) {
  const [list, setList] = useState<UserPlugin[]>([]);
  const [error, setError] = useState('');
  // usunięcie kasuje folder razem z danymi wtyczki bez cofnięcia, więc pierwszy klik tylko uzbraja przycisk na 3 s
  const [armed, setArmed] = useState<string | null>(null);
  useEffect(() => {
    if (armed === null) return;
    const id = window.setTimeout(() => setArmed(null), 3000);
    return () => window.clearTimeout(id);
  }, [armed]);

  // komunikaty z Rusta (np. błędy manifest.json) są dla autora wtyczki, więc idą w całości po przetłumaczonym wstępie
  const fail = (e: unknown) =>
    setError(t.userPluginError.replace('{detail}', () => errorText(t as Strings, e)));

  useEffect(() => {
    listUserPlugins().then(setList).catch(fail);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- lista raz przy otwarciu
  }, []);

  const run = (p: Promise<UserPlugin[]>) =>
    p
      .then((l) => {
        setList(l);
        setError('');
      })
      .catch(fail);

  const install = async () => {
    const dir = await pickPluginFolder().catch(() => null);
    if (dir) await run(installUserPlugin(dir));
  };

  const perms = (p: UserPlugin) =>
    p.permissions.length
      ? p.permissions.map((x) => t[`userPluginPerm_${x}`] ?? x).join(', ')
      : t.userPluginPermNone;

  return (
    <section className="plugin-category-block user-plugins" data-category="user">
      <header className="plugin-category-head">
        <span className="plugin-category-icon">
          <Puzzle size={15} aria-hidden />
        </span>
        <h3 className="plugin-category-label">{t.userPlugins}</h3>
        <button type="button" className="queue-clear-btn" onClick={() => void install()}>
          {t.userPluginInstall}
        </button>
      </header>
      <p className="plugin-desc">{t.userPluginsDesc}</p>
      {error && (
        <p className="plugin-desc user-plugin-error" role="alert">
          {error}
        </p>
      )}
      <div className="plugin-category-list">
        {list.map((p) => (
          <div key={p.id} className={`plugin-card ${p.enabled ? 'enabled' : ''}`}>
            <div className="plugin-card-header">
              <div className="plugin-info">
                <span className="setting-label">
                  {p.name}{' '}
                  <span className="plugin-desc">
                    {p.version}
                    {p.author ? ` · ${p.author}` : ''}
                  </span>
                </span>
                {p.description && <span className="plugin-desc">{p.description}</span>}
                <span className="plugin-desc">
                  {t.userPluginPerms}: {perms(p)}
                </span>
                {p.error && <span className="plugin-desc user-plugin-error">{p.error}</span>}
              </div>
              <button
                type="button"
                className={'queue-clear-btn' + (armed === p.id ? ' is-armed' : '')}
                aria-label={`${armed === p.id ? t.userPluginRemoveConfirm : t.userPluginRemove}: ${p.name}`}
                title={armed === p.id ? t.userPluginRemoveConfirm : undefined}
                onClick={() => {
                  if (armed !== p.id) return setArmed(p.id);
                  setArmed(null);
                  void run(removeUserPlugin(p.id));
                }}
              >
                {armed === p.id ? t.userPluginRemoveArmed : t.userPluginRemove}
              </button>
              <button
                type="button"
                role="switch"
                aria-checked={p.enabled}
                aria-label={p.name}
                className={`plugin-toggle ${p.enabled ? 'on' : ''}`}
                onClick={() => void run(setUserPluginEnabled(p.id, !p.enabled))}
              >
                <span className="plugin-toggle-knob" />
              </button>
            </div>
          </div>
        ))}
      </div>
    </section>
  );
}
