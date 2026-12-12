import { test, expect } from '@playwright/test';
import { build, type Rolldown } from 'vite';
import fixture from './equalizer.json' with { type: 'json' };

type Chain = {
  input: AudioNode;
  output: AudioNode;
  set(bands: number[], bass: number, at: number): void;
  setPeq(p: unknown): void;
};
type Setup = { bands: number[]; bass: number; peq: unknown };

const flat: Setup = { bands: [], bass: 0, peq: null };
let code = '';

test.beforeAll(async () => {
  const out = (await build({
    configFile: false,
    logLevel: 'error',
    build: {
      write: false,
      lib: { entry: 'src/audio/webFx.ts', formats: ['iife'], name: 'webFx' },
    },
  })) as Rolldown.RolldownOutput[];
  code = out[0].output[0].code;
});

test.beforeEach(async ({ page }) => {
  await page.goto('about:blank');
  await page.addScriptTag({ content: code });
});

// ton o znanej głośności wchodzi, zmierzone decybele wychodzą; pierwsza sekunda to dojeżdżanie filtrów
function measure([setup, hz, amp]: [Setup, number[], number]) {
  const { webFx } = window as unknown as { webFx: { fxChain(c: BaseAudioContext): Chain } };
  return Promise.all(
    hz.map(async (frequency) => {
      const ctx = new OfflineAudioContext(1, 96_000, 48_000);
      const chain = webFx.fxChain(ctx);
      chain.set(setup.bands, setup.bass, 0);
      chain.setPeq(setup.peq);
      const tone = new OscillatorNode(ctx, { frequency });
      tone.connect(new GainNode(ctx, { gain: amp })).connect(chain.input);
      chain.output.connect(ctx.destination);
      tone.start();
      const out = (await ctx.startRendering()).getChannelData(0).subarray(48_000);
      const rms = Math.sqrt(out.reduce((s, v) => s + v * v, 0) / out.length);
      return { db: 20 * Math.log10((rms * Math.SQRT2) / amp), peak: Math.max(...out) };
    })
  );
}

test('the web engine plays the same curve as the native one', async ({ page }) => {
  const got = await page.evaluate(measure, [fixture, fixture.hz, 0.02] as [
    Setup,
    number[],
    number,
  ]);
  fixture.hz.forEach((hz, i) =>
    expect(Math.abs(got[i].db - fixture.db[i]), `${hz} Hz: ${got[i].db}`).toBeLessThan(0.15)
  );
});

test('a flat equalizer changes nothing and the limiter holds the peaks', async ({ page }) => {
  for (const g of await page.evaluate(measure, [flat, [100, 1000, 10_000], 0.02] as [
    Setup,
    number[],
    number,
  ]))
    expect(Math.abs(g.db)).toBeLessThan(0.05);
  const loud = { ...flat, bands: [0, 0, 0, 0, 0, 0, 0, 0, 12] };
  const [g] = await page.evaluate(measure, [loud, [1000], 0.9] as [Setup, number[], number]);
  expect(g.peak).toBeLessThan(1);
  expect(g.peak).toBeGreaterThan(0.8);
});

test('a headphone profile alone reaches a playing song', async ({ page }) => {
  // przeglądarka nie włącza dźwięku przed pierwszym kliknięciem
  await page.mouse.click(10, 10);
  const [before, after] = await page.evaluate(async () => {
    type Fx = { configure(b: null, norm: boolean, bass: number, peq: unknown): void };
    const { webFx } = window as unknown as {
      webFx: { WebFx: new (els: HTMLAudioElement[], reload: () => void) => Fx };
    };
    let tap: AnalyserNode | undefined;
    const connect = AudioNode.prototype.connect as (n: AudioNode) => AudioNode;
    AudioNode.prototype.connect = function (this: AudioNode, to: AudioNode) {
      if (to === this.context.destination)
        connect.call(this, (tap = new AnalyserNode(this.context)));
      return connect.call(this, to);
    } as typeof AudioNode.prototype.connect;

    const rate = 48_000;
    const wav = new DataView(new ArrayBuffer(44 + rate * 2));
    const head = [0x46464952, 36 + rate * 2, 0x45564157, 0x20746d66, 16, 0x10001, rate, rate * 2];
    [...head, 0x100002, 0x61746164, rate * 2].forEach((v, i) => wav.setUint32(i * 4, v, true));
    for (let i = 0; i < rate; i += 1)
      wav.setInt16(44 + i * 2, 8000 * Math.sin((2 * Math.PI * 1000 * i) / rate), true);
    const el = new Audio(URL.createObjectURL(new Blob([wav], { type: 'audio/wav' })));
    el.loop = true;
    await el.play();

    const fx = new webFx.WebFx([el], () => undefined);
    const level = async () => {
      await new Promise((done) => setTimeout(done, 700));
      const buf = new Float32Array(tap!.fftSize);
      tap!.getFloatTimeDomainData(buf);
      return 10 * Math.log10(buf.reduce((s, v) => s + v * v, 0) / buf.length);
    };
    fx.configure(null, false, 0, { name: 'x', preamp: 0, bands: [] });
    const flat = await level();
    const dip = { kind: 'peak', freq: 1000, gain: -6, q: 1 };
    fx.configure(null, false, 0, { name: 'x', preamp: -6, bands: [dip] });
    return [flat, await level()];
  });
  expect(Math.abs(after - before + 12)).toBeLessThan(0.5);
});
