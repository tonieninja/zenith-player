// @vitest-environment node
import ts from 'typescript';
import { expect, it } from 'vitest';

const web = import.meta.glob<string>(['../**/*.{ts,tsx}', '!../__tests__/**', '!../**/*.test.*'], {
  query: '?raw',
  import: 'default',
  eager: true,
});
const rust = import.meta.glob<string>('../../src-tauri/src/**/*.rs', {
  query: '?raw',
  import: 'default',
  eager: true,
});

type Call = { cmd: string; keys: string[] | null; open: boolean; at: string };

const camel = (s: string) => s.replace(/_([a-z0-9])/g, (_, c: string) => c.toUpperCase());
// dostaje je od Tauri, nie z okna
const INJECTED = /\b(AppHandle|WebviewWindow|Webview|Window|State|Request)\b/;

function splitArgs(list: string): string[] {
  const out = [''];
  let depth = 0;
  for (const c of list) {
    if ('<([{'.includes(c)) depth++;
    if ('>)]}'.includes(c)) depth--;
    if (c === ',' && depth === 0) out.push('');
    else out[out.length - 1] += c;
  }
  return out.map((a) => a.trim()).filter(Boolean);
}

/** Argumenty każdej komendy z `#[tauri::command]`; `true` przy tych, bez których wywołanie pada. */
function commands(): Map<string, Map<string, boolean>> {
  const found = new Map<string, Map<string, boolean>>();
  const head =
    /#\[(?:tauri::)?command[^\]]*\]\s*(?:#\[[^\]]*\]\s*|\/\/[^\n]*\n\s*)*[^;{]*?\bfn (\w+)/g;
  for (const src of Object.values(rust)) {
    for (const m of src.matchAll(head)) {
      let from = src.indexOf('(', m.index + m[0].length);
      const start = ++from;
      for (let depth = 1; depth; from++) depth += { '(': 1, ')': -1 }[src[from]] ?? 0;
      // komenda bywa napisana osobno dla każdego systemu, a okno wysyła wszystkim to samo
      const args = found.get(m[1]) ?? new Map<string, boolean>();
      for (const arg of splitArgs(src.slice(start, from - 1).replace(/\/\/[^\n]*/g, ''))) {
        const [, name, type] = /^(?:mut )?(\w+)\s*:\s*([\s\S]+)$/.exec(arg) ?? [];
        if (name && !INJECTED.test(type)) args.set(camel(name), !/^Option</.test(type));
      }
      found.set(m[1], args);
    }
  }
  return found;
}

function registered(): string[] {
  const lib = rust['../../src-tauri/src/lib.rs'];
  const list = /generate_handler!\[([^\]]+)\]/.exec(lib)![1];
  return splitArgs(list).map((p) => p.split('::').at(-1)!);
}

// testy zbudowanej aplikacji wołają komendy przez własną funkcję
const qa = Object.values(
  import.meta.glob<string>('../../scripts/qa/*.ts', {
    query: '?raw',
    import: 'default',
    eager: true,
  })
).join();

const files = Object.entries(web).map(([name, text]) =>
  ts.createSourceFile(name, text, ts.ScriptTarget.Latest, true)
);

function eachCall(fn: (call: ts.CallExpression, name: string) => void) {
  const visit = (n: ts.Node) => {
    if (ts.isCallExpression(n) && ts.isIdentifier(n.expression)) fn(n, n.expression.text);
    n.forEachChild(visit);
  };
  files.forEach(visit);
}

/** Nazwa funkcji, która podaje swój parametr do `invoke`, np. `invokeWithTimeout(cmd, args)`. */
function wrapperOf(arg: ts.Identifier): string | null {
  for (let n: ts.Node = arg; n; n = n.parent) {
    if (!ts.isFunctionLike(n)) continue;
    if (!n.parameters.some((p) => p.name.getText() === arg.text)) continue;
    if (n.name) return n.name.getText();
    return ts.isVariableDeclaration(n.parent) ? n.parent.name.getText() : null;
  }
  return null;
}

function literals(arg: ts.Expression): string[] {
  if (ts.isStringLiteralLike(arg)) return [arg.text];
  if (ts.isConditionalExpression(arg))
    return [...literals(arg.whenTrue), ...literals(arg.whenFalse)];
  if (!ts.isIdentifier(arg)) return [];
  for (let n: ts.Node = arg; n; n = n.parent) {
    if (ts.isForOfStatement(n) && ts.isArrayLiteralExpression(n.expression))
      return n.expression.elements.flatMap(literals);
  }
  return [];
}

function calls(): { calls: Call[]; unclear: string[] } {
  const entry = new Set(['invoke']);
  const unclear: string[] = [];
  const where = (n: ts.Node) => {
    const f = n.getSourceFile();
    return `${f.fileName}:${f.getLineAndCharacterOfPosition(n.getStart()).line + 1}`;
  };
  eachCall((c, name) => {
    const arg = c.arguments[0];
    if (name !== 'invoke' || !arg || literals(arg).length) return;
    const wrapper = ts.isIdentifier(arg) ? wrapperOf(arg) : null;
    if (wrapper) entry.add(wrapper);
    else unclear.push(where(c));
  });
  const list: Call[] = [];
  eachCall((c, name) => {
    if (!entry.has(name) || !c.arguments.length) return;
    const args = c.arguments[1];
    const object = args && ts.isObjectLiteralExpression(args) ? args.properties : null;
    const keys = !args ? [] : (object?.flatMap((p) => p.name?.getText() ?? []) ?? null);
    const open = !!object?.some(ts.isSpreadAssignment);
    for (const cmd of literals(c.arguments[0])) list.push({ cmd, keys, open, at: where(c) });
  });
  return { calls: list, unclear };
}

const known = commands();
const names = registered();
const found = calls();

it('registers every command once and only real ones', () => {
  expect(names.filter((n, i) => names.indexOf(n) !== i)).toEqual([]);
  expect(names.filter((n) => !known.has(n))).toEqual([]);
  expect(names.length).toBeGreaterThan(200);
});

it('knows the command name of every invoke', () => {
  expect(found.unclear).toEqual([]);
  expect(found.calls.filter((c) => !names.includes(c.cmd))).toEqual([]);
});

it('passes the arguments the command takes', () => {
  const wrong = found.calls.flatMap(({ cmd, keys, open, at }) => {
    const args = known.get(cmd);
    if (!args || !keys) return [];
    const extra = keys.filter((k) => !args.has(k));
    const missing = open ? [] : [...args].filter(([k, need]) => need && !keys.includes(k));
    return extra.length || missing.length
      ? [`${at} ${cmd}: zbędne [${extra}], brak [${missing.map(([k]) => k)}]`]
      : [];
  });
  expect(wrong).toEqual([]);
});

it('has no command that nothing calls', () => {
  const used = new Set(found.calls.map((c) => c.cmd));
  expect(names.filter((n) => !used.has(n) && !qa.includes(`'${n}'`))).toEqual([]);
});
