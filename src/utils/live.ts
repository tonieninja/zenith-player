import { type ReactNode, useEffect, useState } from 'react';

/** Wartość poza stanem App: zmiana renderuje tylko komponenty, które ją czytają. */
export interface Live<T> {
  get: () => T;
  set: (next: T) => void;
  useValue: () => T;
}

export function live<T extends string | number | boolean>(initial: T): Live<T> {
  let value = initial;
  const readers = new Set<(next: T) => void>();
  return {
    get: () => value,
    set(next) {
      value = next;
      readers.forEach((read) => read(next));
    },
    // stan zamiast useSyncExternalStore, bo ten rysuje od razu, przed zmianą utworu z tego samego zdarzenia
    useValue() {
      const [shown, setShown] = useState(value);
      useEffect(() => {
        readers.add(setShown);
        setShown(value);
        return () => void readers.delete(setShown);
      }, []);
      return shown;
    },
  };
}

/** Odświeża tylko swoje dziecko, więc rodzic nie musi czytać wartości. */
export function Watch<T>(props: { live: Live<T>; children: (value: T) => ReactNode }) {
  return props.children(props.live.useValue());
}
