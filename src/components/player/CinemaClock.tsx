import { useEffect, useState } from 'react';
import './cinema.css';

/** Godzina w zapisie systemu (12 albo 24 h), odświeżana na początku każdej minuty. */
export function CinemaClock() {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const id = window.setTimeout(() => setNow(new Date()), 60_000 - (Date.now() % 60_000));
    return () => window.clearTimeout(id);
  }, [now]);
  return (
    <time className="cinema-clock">
      {now.toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' })}
    </time>
  );
}
