import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useLayoutEffect,
  useState,
  type ReactNode,
} from 'react';
import { createPortal } from 'react-dom';
import {
  Compass,
  Headphones,
  Library,
  ListMusic,
  LogIn,
  Play,
  SlidersHorizontal,
  Sparkles,
  X,
} from 'lucide-react';
import { LANGUAGES, translations, type Language } from '../i18n';
import { pluginText } from '../i18n/plugins';
import { pluginManager } from '../plugins';
import { pushToast } from './Toast';
import { isLegalAcked, markLegalAcked, markOnboardingDone } from '../utils/onboarding';
import { Toggle } from './AutostartSetting';
import { BrowserImport } from './BrowserImport';
import { RegionSetting } from './RegionSetting';
import { modalOpen } from './ui/ModalOverlay';
import { Select } from './ui/Select';

const TastePicker = lazy(() => import('./TastePicker').then((m) => ({ default: m.TastePicker })));
const PlaylistImport = lazy(() =>
  import('./playlists/PlaylistImport').then((m) => ({ default: m.PlaylistImport }))
);

// przełączniki, o których warto zdecydować od razu: co widać na Discordzie, co robi zamknięcie okna
const CHOICES = ['system-tray', 'discord-rpc', 'crossfade', 'restricted-mode'];

const TOUR_TARGETS = [
  { id: 'search', titleKey: 'tourSearchTitle', descKey: 'tourSearchDesc' },
  { id: 'home', titleKey: 'tourHomeTitle', descKey: 'tourHomeDesc' },
  { id: 'library', titleKey: 'tourLibraryTitle', descKey: 'tourLibraryDesc' },
  { id: 'plugins', titleKey: 'tourPluginsTitle', descKey: 'tourPluginsDesc' },
  { id: 'login', titleKey: 'tourLoginTitle', descKey: 'tourLoginDesc' },
] as const;

type TourTargetId = (typeof TOUR_TARGETS)[number]['id'];

type Rect = { top: number; left: number; width: number; height: number };

function measureTourTarget(id: TourTargetId): Rect | null {
  const el = document.querySelector(`[data-tour="${id}"]`);
  if (!el) return null;
  const r = el.getBoundingClientRect();
  if (r.width < 2 || r.height < 2) return null;
  const pad = 8;
  return {
    top: Math.max(8, r.top - pad),
    left: Math.max(8, r.left - pad),
    width: r.width + pad * 2,
    height: r.height + pad * 2,
  };
}

type OnboardingProps = {
  lang: Language;
  open: boolean;
  onClose: () => void;
  onSignIn: () => void;
  onImportSession: () => Promise<boolean>;
  onLanguage: (lang: Language) => void;
  onRegion: () => void;
  onPlaylists: () => void;
  pluginStates: Record<string, boolean>;
  togglePlugin: (id: string) => void;
  libAuthed: boolean | null;
};

export function Onboarding({
  lang,
  open,
  onClose,
  onSignIn,
  onImportSession,
  onLanguage,
  onRegion,
  onPlaylists,
  pluginStates,
  togglePlugin,
  libAuthed,
}: OnboardingProps) {
  const t = translations[lang];
  const [phase, setPhase] = useState<'start' | 'setup' | 'tour'>(
    isLegalAcked() ? 'setup' : 'start'
  );
  const [step, setStep] = useState(0);
  const [tourRect, setTourRect] = useState<Rect | null>(null);
  const [leaving, setLeaving] = useState(false);
  const [importing, setImporting] = useState(false);

  const finish = useCallback(() => {
    markLegalAcked();
    markOnboardingDone();
    setLeaving(true);
    window.setTimeout(() => onClose(), 280);
  }, [onClose]);

  const enter = (next: 'setup' | 'tour') => {
    markLegalAcked();
    markOnboardingDone();
    setPhase(next);
    setStep(0);
  };

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      // bez zgody nie ma wyjścia, a okno importu nad powitaniem zamyka się samo
      if (e.key !== 'Escape' || phase === 'start' || importing || modalOpen()) return;
      e.preventDefault();
      e.stopPropagation();
      finish();
    };
    window.addEventListener('keydown', onKey, true);
    return () => window.removeEventListener('keydown', onKey, true);
  }, [open, phase, importing, finish]);

  const blocking = open && phase !== 'tour';
  // powitanie blokuje aplikację pod spodem; bez inert Tab i Enter trafiały np. w „Zaloguj się”
  useEffect(() => {
    if (!blocking) return;
    const app = document.querySelector('.zenith-app');
    app?.setAttribute('inert', '');
    return () => app?.removeAttribute('inert');
  }, [blocking]);

  useLayoutEffect(() => {
    if (!open || phase !== 'tour') return;
    const target = TOUR_TARGETS[step]?.id;
    if (!target) return;

    const update = () => setTourRect(measureTourTarget(target));
    update();
    const iv = window.setInterval(update, 400);
    window.addEventListener('resize', update);
    return () => {
      window.clearInterval(iv);
      window.removeEventListener('resize', update);
    };
  }, [open, phase, step]);

  if (!open) return null;

  const card = (icon: ReactNode, title: string, body: ReactNode, over?: ReactNode) =>
    createPortal(
      <div
        className={`onboarding-root ${leaving ? 'leaving' : ''}`}
        role="dialog"
        aria-modal="true"
        aria-labelledby="onb-title"
        aria-describedby="onb-desc"
      >
        <div className="onboarding-backdrop" />
        <div className="onboarding-card">
          {icon && (
            <div className="onboarding-hero-icon" aria-hidden>
              {icon}
            </div>
          )}
          <h2 className="onboarding-title" id="onb-title">
            {title}
          </h2>
          {body}
        </div>
        {over}
      </div>,
      document.body
    );
  const play = (
    <button type="button" className="onboarding-btn primary" autoFocus onClick={finish}>
      <Play size={18} fill="currentColor" />
      {t.onbExploreCta}
    </button>
  );

  if (phase === 'start') {
    return card(
      <Sparkles size={42} strokeWidth={1.4} />,
      t.onbWelcomeTitle,
      <>
        <p className="onboarding-desc" id="onb-desc">
          {t.onbLegalDesc}
        </p>
        <p className="onboarding-consent">{t.onbConsent}</p>
        <div className="onboarding-actions">
          {play}
          <button type="button" className="onboarding-btn ghost" onClick={() => enter('setup')}>
            <SlidersHorizontal size={18} />
            {t.onbSetupCta}
          </button>
        </div>
        <Select
          className="onboarding-lang"
          value={lang}
          ariaLabel={t.language}
          options={LANGUAGES.map((l) => ({ value: l.code, label: l.name }))}
          onChange={onLanguage}
        />
      </>
    );
  }

  if (phase === 'setup') {
    // gust i import zapisują na koncie, więc bez logowania te kroki nie miałyby co zrobić
    const steps = libAuthed ? ['account', 'taste', 'import', 'choices'] : ['account', 'choices'];
    const current = steps[Math.min(step, steps.length - 1)];
    const last = current === 'choices';
    const next = (label: string, style = 'primary') => (
      <button
        type="button"
        className={`onboarding-btn ${style}`}
        onClick={() => setStep((s) => s + 1)}
      >
        {label}
      </button>
    );
    const nav = (actions: ReactNode) => (
      <>
        <div className="onboarding-dots">
          {steps.map((s) => (
            <span key={s} className={`onboarding-dot ${s === current ? 'active' : ''}`} />
          ))}
        </div>
        <div className="onboarding-actions">
          {step > 0 && (
            <button
              type="button"
              className="onboarding-btn ghost"
              onClick={() => setStep((s) => Math.min(s, steps.length - 1) - 1)}
            >
              {t.onbBack}
            </button>
          )}
          {actions}
        </div>
        {!last && (
          <button type="button" className="onboarding-skip" onClick={finish}>
            {t.onbSkip}
          </button>
        )}
      </>
    );
    if (current === 'account') {
      return card(
        <Library size={42} strokeWidth={1.4} />,
        t.onbLibraryTitle,
        <>
          <p className="onboarding-desc" id="onb-desc">
            {libAuthed ? t.onbSignedIn : t.onbLibraryDesc}
          </p>
          {nav(
            libAuthed ? (
              next(t.onbNext)
            ) : (
              <>
                <button type="button" className="onboarding-btn primary" onClick={onSignIn}>
                  <LogIn size={18} />
                  {t.onbSignInCta}
                </button>
                <BrowserImport
                  lang={lang}
                  className="onboarding-btn secondary"
                  onImported={onImportSession}
                />
                {next(t.onbNoAccount, 'ghost')}
              </>
            )
          )}
        </>
      );
    }
    if (current === 'taste') {
      return card(
        null,
        t.tasteTitle,
        <>
          <p className="onboarding-desc short" id="onb-desc">
            {t.tasteDesc}
          </p>
          <Suspense fallback={null}>
            <TastePicker lang={lang} onSaved={() => setStep((s) => s + 1)} />
          </Suspense>
          {nav(next(t.onbNext, 'ghost'))}
        </>
      );
    }
    if (current === 'import') {
      return card(
        <ListMusic size={42} strokeWidth={1.4} />,
        t.onbImportTitle,
        <>
          <p className="onboarding-desc" id="onb-desc">
            {t.onbImportDesc}
          </p>
          {nav(
            <>
              <button
                type="button"
                className="onboarding-btn secondary"
                onClick={() => setImporting(true)}
              >
                <ListMusic size={18} />
                {t.pmImportTitle}
              </button>
              {next(t.onbNext)}
            </>
          )}
        </>,
        importing && (
          <Suspense fallback={null}>
            <PlaylistImport
              lang={lang}
              onClose={() => setImporting(false)}
              onImported={(name) => {
                pushToast(
                  t.pmSpotifyImported.replace('{name}', () => name),
                  'success'
                );
                onPlaylists();
              }}
            />
          </Suspense>
        )
      );
    }
    return card(
      null,
      t.onbChoicesTitle,
      <>
        <p className="onboarding-desc short" id="onb-desc">
          {t.onbChoicesDesc}
        </p>
        <div className="onboarding-choices">
          <RegionSetting lang={lang} onChanged={onRegion} />
          {pluginManager.plugins
            .filter((p) => CHOICES.includes(p.id))
            .map((p) => {
              const { name, desc } = pluginText(lang, p.id, {
                name: p.name,
                desc: p.description,
              });
              return (
                <Toggle
                  key={p.id}
                  label={name}
                  desc={desc}
                  on={!!pluginStates[p.id]}
                  onChange={() => togglePlugin(p.id)}
                />
              );
            })}
        </div>
        {nav(
          <>
            <button
              type="button"
              className="onboarding-btn secondary"
              onClick={() => enter('tour')}
            >
              <Compass size={18} />
              {t.onbTourCta}
            </button>
            {play}
          </>
        )}
      </>
    );
  }

  const tourStep = TOUR_TARGETS[step];
  const tourLast = step >= TOUR_TARGETS.length - 1;
  const cardClass = 'onboarding-tour-card docked';

  return (
    <div className={`onboarding-root tour-mode ${leaving ? 'leaving' : ''}`} role="dialog">
      <div
        className="onboarding-spotlight-hole"
        style={
          tourRect
            ? {
                top: tourRect.top,
                left: tourRect.left,
                width: tourRect.width,
                height: tourRect.height,
              }
            : undefined
        }
      />
      <div className={cardClass}>
        <div className="onboarding-tour-header">
          <Headphones size={20} />
          <span>{t.onbTourLabel}</span>
          <button
            type="button"
            className="onboarding-tour-close"
            onClick={finish}
            aria-label={t.onbSkip}
          >
            <X size={18} />
          </button>
        </div>
        <h3 className="onboarding-tour-title">{t[tourStep.titleKey as keyof typeof t]}</h3>
        <p className="onboarding-tour-desc">{t[tourStep.descKey as keyof typeof t]}</p>
        <div className="onboarding-dots compact">
          {TOUR_TARGETS.map((_, i) => (
            <span key={i} className={`onboarding-dot ${i === step ? 'active' : ''}`} />
          ))}
        </div>
        <div className="onboarding-actions">
          <button
            type="button"
            className={`onboarding-btn ghost${step > 0 ? '' : ' is-placeholder'}`}
            onClick={() => setStep((s) => Math.max(0, s - 1))}
            disabled={step === 0}
            aria-hidden={step === 0}
            tabIndex={step === 0 ? -1 : 0}
          >
            {t.onbBack}
          </button>
          {!tourLast ? (
            <button
              type="button"
              className="onboarding-btn primary"
              onClick={() => setStep((s) => s + 1)}
            >
              {t.onbNext}
            </button>
          ) : (
            <button type="button" className="onboarding-btn primary" onClick={finish}>
              {t.onbDone}
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
