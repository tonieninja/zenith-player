import { expect, test } from 'vitest';
import html from '../../src-tauri/remote/index.html?raw';

type Sealer = { close: (t: string) => string; open: (m: string) => string | null };

// szyfr strony telefonu musi dać bajt w bajt to, co remote_seal.rs; wektory policzone niezależnie w Pythonie
function pageSeal(): (secret: string, n: string) => Sealer {
  const code = html.slice(html.indexOf('const H0='), html.indexOf('// /SEAL'));
  return new Function(`${code}; return Seal;`)() as (secret: string, n: string) => Sealer;
}

test('the phone page opens what Zenith sealed and seals what Zenith opens', () => {
  const Seal = pageSeal();
  const phone = Seal('abc', '7');
  expect(phone.open('AAAAAAAAAADV6deCMGcbxmm7feZgYqi1R5o5GsGK')).toBe('Zenith');
  const long =
    'AAAAAAAAAAGGswWinZA3GRbdGqUY09m38h+Cr4hrspMp0QMHJKS7ybPRHm0fUeBT3vrEllTYiigDESsppZPo6nd6PrvDEaiHcHQnICY2Ht4aNYp7QF5s8TT8UQXwwzAYdcphdW2vks8=';
  expect(phone.open(long)).toBe('ż'.repeat(40));
  // drugi raz ta sama wiadomość już nie przechodzi
  expect(phone.open(long)).toBeNull();
  expect(Seal('abc', '7').close('Zenith ąę')).toBe(
    'AAAAAAAAAACriNnLPe/nzLep/jWw0ojVjmR6DTR89FMSO6g='
  );
  expect(Seal('abd', '7').open('AAAAAAAAAADV6deCMGcbxmm7feZgYqi1R5o5GsGK')).toBeNull();
});
