import { type ReactNode, useEffect, useState } from 'react';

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

export function Watch<T>(props: { live: Live<T>; children: (value: T) => ReactNode }) {
  return props.children(props.live.useValue());
}
