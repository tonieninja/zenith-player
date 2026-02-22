try {
  window.close = () => {};
} catch (err) {
  console.debug('main', err);
}

import ReactDOM from 'react-dom/client';
import App from './App';

void initCoverCache();

void Promise.all([initAudioBackend(), initPrefsMirror(), initFavoritesStore()]).finally(() => {
  pluginManager.reloadFromStorage();
  ReactDOM.createRoot(document.getElementById('root') as HTMLElement).render(
    <ErrorBoundary>
      <App />
    </ErrorBoundary>
  );
});
