window.close = () => {};

import ReactDOM from 'react-dom/client';
import App from './App';
import { ErrorBoundary } from './components/ErrorBoundary';
import { initAudioBackend } from './audio/engine';
import { initCoverCache } from './utils/covers';
import { initFavoritesStore } from './utils/favorites';
import { initPrefsMirror } from './utils/prefsMirror';
import { initSpotifyToken } from './api/spotify';
import { pluginManager } from './plugins';
import { rescanLocalFolders } from './components/LocalFilesSetting';
import { applyPanelGap } from './components/PanelGapSetting';
import { setupCustomCss } from './utils/customCss';
import './reducedMotion.css';
import { startLocalApiIfEnabled } from './components/LocalApiSetting';

applyPanelGap();
setupCustomCss();
rescanLocalFolders();
startLocalApiIfEnabled();

void initCoverCache();

void Promise.all([
  initAudioBackend(),
  initPrefsMirror(),
  initFavoritesStore(),
  initSpotifyToken(),
]).finally(() => {
  try {
    pluginManager.reloadFromStorage();
  } catch {
  }
  ReactDOM.createRoot(document.getElementById('root') as HTMLElement).render(
    <ErrorBoundary>
      <App />
    </ErrorBoundary>
  );
});
