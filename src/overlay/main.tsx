import { loadAuxTexts, markOpaqueAuxWindow } from '../utils/auxWindow';
import { setupCustomCss } from '../utils/customCss';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { ErrorBoundary } from '../components/ErrorBoundary';
import OverlayApp from './OverlayApp';

markOpaqueAuxWindow();
setupCustomCss();
void loadAuxTexts().then(() =>
  createRoot(document.getElementById('root')!).render(
    <StrictMode>
      <ErrorBoundary>
        <OverlayApp />
      </ErrorBoundary>
    </StrictMode>
  )
);
