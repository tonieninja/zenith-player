#!/usr/bin/env node
import { readFileSync, writeFileSync } from 'node:fs';

const file = process.argv[2];
const conf = JSON.parse(readFileSync(file, 'utf8'));
const [core, rc] = conf.version.split('-rc.');
if (rc) {
  conf.bundle.windows.wix.version = `${core}.${rc}`;
  writeFileSync(file, JSON.stringify(conf, null, 2) + '\n');
}
