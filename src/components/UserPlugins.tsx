import { useCallback, useEffect, useState } from 'react';
import { isNativeAudio } from '../audio/engine';
import { errorText, type Strings } from '../i18n';
import {
  installUserPlugin,
  listUserPlugins,
  pickPluginFolder,
  removeUserPlugin,
  setUserPluginEnabled,
  type UserPlugin,
} from '../api/userPlugins';
import { queryWords, searchText, textMatches } from '../utils/settingsSearch';
import { Switch } from './ui/OptionRow';

export type UserPluginsState = {
  list: UserPlugin[];
  error: string;
  run: (p: Promise<UserPlugin[]>) => Promise<void>;
  find: (query: string) => UserPlugin[];
};

/** Lista żyje nad stroną, bo wyszukiwarka ustawień przeszukuje też wtyczki użytkownika. */
export function useUserPlugins(t: Strings, wanted: boolean): UserPluginsState {
  const [list, setList] = useState<UserPlugin[]>([]);
  const [error, setError] = useState('');
  // komunikaty z Rusta (np. błędy manifest.json) są dla autora wtyczki, więc idą w całości po przetłumaczonym wstępie
  const run = useCallback(
    (p: Promise<UserPlugin[]>) =>
      p.then(
        (l) => {
          setList(l);
          setError('');
        },
        (e) => setError(t.userPluginError.replace('{detail}', () => errorText(t, e)))
      ),
    [t]
  );
  useEffect(() => {
    if (wanted && isNativeAudio()) void run(listUserPlugins());
  }, [wanted, run]);
  const find = (query: string) => {
    const q = queryWords(query);
    return list.filter((p) =>
      textMatches(searchText([p.name, p.author ?? '', p.description ?? '']), q)
    );
  };
  return { list, error, run, find };
}

/** Wtyczki dodane przez użytkownika z folderu; kod działa w piaskownicy po stronie silnika. */
export function UserPlugins({
  t,
  state,
  list,
}: {
  t: Strings;
  state: UserPluginsState;
  /** Część listy: wyniki szukania albo same włączone; bez tego wszystkie i przycisk dodawania. */
  list?: UserPlugin[];
}) {
  const { run, error } = state;
  const names: Record<string, string | undefined> = t;
  // usunięcie kasuje folder razem z danymi wtyczki bez cofnięcia, więc pierwszy klik tylko uzbraja przycisk na 3 s
  const [armed, setArmed] = useState<string | null>(null);
  useEffect(() => {
    if (armed === null) return;
    const id = window.setTimeout(() => setArmed(null), 3000);
    return () => window.clearTimeout(id);
  }, [armed]);

  const install = async () => {
    const dir = await pickPluginFolder().catch(() => null);
    if (dir) await run(installUserPlugin(dir));
  };
  const perms = (p: UserPlugin) =>
    p.permissions.length
      ? p.permissions.map((x) => names[`userPluginPerm_${x}`] ?? x).join(', ')
      : t.userPluginPermNone;
  const shown = list ?? state.list;
  if (list && !list.length) return null;

  return (
    <div className="user-plugins" data-setting="user-plugins">
      {!list && (
        <header className="settings-subhead">
          <div className="setting-text">
            <h3 className="setting-label">{t.userPlugins}</h3>
            <p className="plugin-desc">{t.userPluginsDesc}</p>
          </div>
          <button type="button" className="np-cancel-btn" onClick={() => void install()}>
            {t.userPluginInstall}
          </button>
        </header>
      )}
      {error && (
        <p className="plugin-desc user-plugin-error" role="alert">
          {error}
        </p>
      )}
      {shown.length > 0 && (
        <div className="settings-list">
          {shown.map((p) => (
            <div key={p.id} className="setting-entry">
              <div className="setting-row">
                <div className="setting-text">
                  <span className="setting-label">
                    {p.name}
                    <span className="setting-tag">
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
                <div className="setting-control">
                  <button
                    type="button"
                    className={`np-cancel-btn${armed === p.id ? ' is-armed' : ''}`}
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
                  <Switch
                    on={p.enabled}
                    label={p.name}
                    onChange={() => void run(setUserPluginEnabled(p.id, !p.enabled))}
                  />
                </div>
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
