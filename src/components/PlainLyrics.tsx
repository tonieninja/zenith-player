import { useLyricsExtras } from '../lyrics/extras';
import { lyricsLang } from '../lyrics/lang';
import { RubyText } from './RubyText';

export function PlainLyrics({
  text,
  translateTo,
  className,
}: {
  text: string;
  translateTo: string;
  className: string;
}) {
  const lines = text.split('\n');
  const extras = useLyricsExtras(lines, translateTo);
  const songLang = lyricsLang(text);
  if (!extras.length)
    return (
      <div className={className} lang={songLang}>
        {text}
      </div>
    );
  return (
    <div className={className} lang={songLang}>
      {lines.map((line, i) => {
        const { roman, trans, ruby } = extras[i] ?? {};
        return (
          <div key={i} className="plain-lyrics-line">
            {ruby ? <RubyText ruby={ruby} /> : line || ' '}
            {roman && (
              <span className="plain-lyrics-sub plain-lyrics-roman" lang={`${songLang}-Latn`}>
                {roman}
              </span>
            )}
            {trans && (
              <span className="plain-lyrics-sub plain-lyrics-trans" lang={translateTo}>
                {trans}
              </span>
            )}
          </div>
        );
      })}
    </div>
  );
}
