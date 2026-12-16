window.close = () => {};

import ReactDOM from 'react-dom/client';
import { invoke } from '@tauri-apps/api/core';
import App from './App';
import { ErrorBoundary } from './components/ErrorBoundary';
import { initAudioBackend } from './audio/engine';
import { initCoverCache } from './utils/covers';
import { initFavoritesStore } from './utils/favorites';
import { initPrefsMirror } from './utils/prefsMirror';
import { initSpotifyToken } from './api/spotify';
import { remindTransfer } from './api/transfer';
import { pluginManager } from './plugins';
import { rescanLocalFolders } from './components/LocalFilesSetting';
import { applyPanelGap } from './components/PanelGapSetting';
import { setupAppearance } from './utils/appearance';
import { setupCustomCss } from './utils/customCss';
import './reducedMotion.css';
import { startLocalApiIfEnabled } from './components/LocalApiSetting';
import { currentLang, loadLanguage, systemLang } from './i18n';
import { isLegalAcked } from './utils/onboarding';

setupAppearance();
applyPanelGap();
rescanLocalFolders();
startLocalApiIfEnabled();
window.setTimeout(() => void remindTransfer(), 5000);

void initCoverCache();
void loadLanguage(currentLang());

const safeMode = invoke<boolean>('safe_mode').then((on) => {
  if (on) pluginManager.startSafe();
  else setupCustomCss();
}, setupCustomCss);

void Promise.allSettled([
  safeMode,
  initAudioBackend(),
  initPrefsMirror(),
  initFavoritesStore(),
  initSpotifyToken(),
]).finally(async () => {
  try {
    pluginManager.reloadFromStorage();
  } catch {
  }
  if (!localStorage.getItem('zenith_lang')) {
    localStorage.setItem('zenith_lang', isLegalAcked() ? 'en' : systemLang());
  }
  await loadLanguage(currentLang());
  ReactDOM.createRoot(document.getElementById('root') as HTMLElement).render(
    <ErrorBoundary>
      <App />
    </ErrorBoundary>
  );
});
