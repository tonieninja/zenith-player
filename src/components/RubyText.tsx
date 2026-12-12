import type { Ruby } from '../lyrics/romanize';

/** Linia z małą kaną nad kanji. */
export const RubyText = ({ ruby }: { ruby: Ruby }) =>
  ruby.map(([text, reading], i) =>
    reading ? (
      <ruby key={i}>
        {text}
        <rt>{reading}</rt>
      </ruby>
    ) : (
      text
    )
  );
