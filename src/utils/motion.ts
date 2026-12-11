const query =
  typeof matchMedia === 'function' ? matchMedia('(prefers-reduced-motion: reduce)') : null;

/** Systemowe „ogranicz ruch” dla animacji i przewijania z JS; CSS ma własną regułę w reducedMotion.css. */
export const reducedMotion = () => query?.matches ?? false;

export const scrollBehavior = (): ScrollBehavior => (reducedMotion() ? 'auto' : 'smooth');
