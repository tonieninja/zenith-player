import { useEffect, useState } from 'react';
import { isRestoredUi } from '../audio/engine';
import { shouldShowOnboarding } from '../utils/onboarding';
import type { Dialogs } from './useDialogs';

interface SplashDeps {
  dialogs: Dialogs;
}

export function useSplash({ dialogs }: SplashDeps) {
  const { setShowOnboarding } = dialogs;
  const [showSplash, setShowSplash] = useState(() => !isRestoredUi());
  const [splashLeaving, setSplashLeaving] = useState(false);

  // splash zasłania tylko pierwsze rysowanie, bez czekania na sieć; 270 ms plus ~20 ms do efektu daje ≤300 ms
  useEffect(() => {
    performance.mark('zenith:first-commit');
    const leave = window.setTimeout(() => setSplashLeaving(true), 120);
    const hide = window.setTimeout(() => {
      setShowSplash(false);
      performance.mark('zenith:usable');
    }, 270);
    return () => {
      window.clearTimeout(leave);
      window.clearTimeout(hide);
    };
  }, []);

  useEffect(() => {
    if (showSplash) return;
    if (shouldShowOnboarding()) setShowOnboarding(true);
  }, [setShowOnboarding, showSplash]);

  return { showSplash, splashLeaving };
}
