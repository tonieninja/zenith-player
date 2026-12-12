import { Component, type ErrorInfo, type ReactNode } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { reportProblem } from '../utils/report';

type Props = { children: ReactNode };

const TEXT = {
  en: {
    title: 'Zenith hit a UI error',
    body: 'Playback may still be running. Reload the window to recover.',
    reload: 'Reload',
    copy: 'Copy error details',
    report: 'Report a problem',
    copied: 'Copied',
  },
  pl: {
    title: 'W interfejsie Zenith wystąpił błąd',
    body: 'Muzyka może nadal grać. Przeładuj okno, żeby znów działało.',
    reload: 'Przeładuj',
    copy: 'Kopiuj szczegóły błędu',
    report: 'Zgłoś problem',
    copied: 'Skopiowano',
  },
  de: {
    title: 'In der Oberfläche von Zenith ist ein Fehler aufgetreten',
    body: 'Die Musik läuft vielleicht weiter. Lade das Fenster neu, damit es wieder funktioniert.',
    reload: 'Neu laden',
    copy: 'Fehlerdetails kopieren',
    report: 'Problem melden',
    copied: 'Kopiert',
  },
  es: {
    title: 'Zenith ha tenido un error en la interfaz',
    body: 'Puede que la música siga sonando. Recarga la ventana para recuperarla.',
    reload: 'Recargar',
    copy: 'Copiar detalles del error',
    report: 'Informar de un problema',
    copied: 'Copiado',
  },
  fr: {
    title: "Zenith a rencontré une erreur d'interface",
    body: 'La musique continue peut-être. Rechargez la fenêtre pour la rétablir.',
    reload: 'Recharger',
    copy: "Copier les détails de l'erreur",
    report: 'Signaler un problème',
    copied: 'Copié',
  },
  it: {
    title: "Zenith ha avuto un errore nell'interfaccia",
    body: 'La musica potrebbe continuare. Ricarica la finestra per ripristinarla.',
    reload: 'Ricarica',
    copy: "Copia i dettagli dell'errore",
    report: 'Segnala un problema',
    copied: 'Copiato',
  },
  'pt-BR': {
    title: 'O Zenith teve um erro na interface',
    body: 'A música pode continuar tocando. Recarregue a janela para voltar ao normal.',
    reload: 'Recarregar',
    copy: 'Copiar detalhes do erro',
    report: 'Relatar um problema',
    copied: 'Copiado',
  },
};

function uiText() {
  return TEXT[localStorage.getItem('zenith_lang') as keyof typeof TEXT] ?? TEXT.en;
}
type State = { error: Error | null; copied?: boolean };

// log z Rusta przetrwa restart i trafia do „Kopiuj logi”; małe okna też mogą w nim pisać
function recordCrash(error: Error, component?: string | null) {
  const text = `${location.pathname} ${error}\n${error?.stack ?? ''}\n${component ?? ''}`;
  void invoke('diag_ui_crash', { text }).catch(() => undefined);
}

export class ErrorBoundary extends Component<Props, State> {
  state: State = { error: null };

  static getDerivedStateFromError(error: Error): State {
    return { error };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error('[zenith] uncaught render error', error, info.componentStack);
    recordCrash(error, info.componentStack);
  }

  render() {
    if (!this.state.error) return this.props.children;
    const txt = uiText();
    return (
      <div
        style={{
          minHeight: '100vh',
          display: 'flex',
          flexDirection: 'column',
          alignItems: 'center',
          justifyContent: 'center',
          gap: 12,
          padding: 32,
          background: 'rgb(var(--bg, 23 26 34))',
          color: 'var(--text-primary, #f6f7ff)',
          fontFamily: 'Segoe UI, system-ui, sans-serif',
          textAlign: 'center',
        }}
      >
        <h1 style={{ fontSize: 22, margin: 0 }}>{txt.title}</h1>
        <p style={{ maxWidth: 420, opacity: 0.72, lineHeight: 1.45, margin: 0 }}>{txt.body}</p>
        <pre
          style={{
            maxWidth: 560,
            overflow: 'auto',
            padding: 12,
            borderRadius: 10,
            background: 'rgb(var(--ink, 255 255 255) / 0.06)',
            fontSize: 12,
            textAlign: 'left',
          }}
        >
          {this.state.error.message}
        </pre>
        <button
          type="button"
          onClick={() => window.location.reload()}
          style={{
            marginTop: 8,
            border: 0,
            borderRadius: 999,
            padding: '10px 18px',
            background: 'var(--primary, #fff)',
            color: 'var(--on-primary, #111)',
            fontWeight: 700,
            cursor: 'pointer',
          }}
        >
          {txt.reload}
        </button>
        <button
          type="button"
          onClick={() => {
            const e = this.state.error;
            const details = `${e?.message}\n${e?.stack || ''}\n${navigator.userAgent}`;
            navigator.clipboard?.writeText(details).then(
              () => this.setState({ copied: true }),
              () => this.setState({ copied: false })
            );
          }}
          style={{
            border: '1px solid rgb(var(--ink, 255 255 255) / 0.25)',
            borderRadius: 999,
            padding: '8px 16px',
            background: 'transparent',
            color: 'inherit',
            cursor: 'pointer',
          }}
        >
          {this.state.copied ? txt.copied : txt.copy}
        </button>
        {/* mini i tekst na ekranie nie mogą otwierać stron ani czytać logów */}
        {!/mini|overlay/.test(location.pathname) && (
          <button
            type="button"
            onClick={() => void reportProblem().catch(() => undefined)}
            style={{
              border: 0,
              padding: '4px 8px',
              background: 'transparent',
              color: 'inherit',
              textDecoration: 'underline',
              cursor: 'pointer',
            }}
          >
            {txt.report}
          </button>
        )}
      </div>
    );
  }
}
