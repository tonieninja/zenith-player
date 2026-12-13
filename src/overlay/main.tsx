import { loadAuxTexts, markOpaqueAuxWindow } from '../utils/auxWindow';
import { applyFont } from '../utils/appearance';
import { setupCustomCss } from '../utils/customCss';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { ErrorBoundary } from '../components/ErrorBoundary';
import OverlayApp from './OverlayApp';

markOpaqueAuxWindow();
setupCustomCss();
applyFont();
void loadAuxTexts().then(() =>
  createRoot(document.getElementById('root')!).render(
    <StrictMode>
      <ErrorBoundary>
        <OverlayApp />
      </ErrorBoundary>
    </StrictMode>
  )
);
