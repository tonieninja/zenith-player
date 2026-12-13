import type { Ruby } from '../lyrics/romanize';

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
