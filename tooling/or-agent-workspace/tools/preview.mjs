#!/usr/bin/env node
// Renders one preview frame without inserting a clip or touching the project:
// a MotionScene frame (`motion render --at`) or a 3D scene frame (`3d preview`).
//
//   node tools/preview.mjs --scene PATH.ormotion.json --at NUM/DEN --out PATH.png
//   node tools/preview.mjs --scene PATH.or3d --time-ms N --out PATH.png

import { runOr, fail } from './lib/or-run.mjs';

const argv = process.argv.slice(2);
const value = (flag) => {
  const index = argv.indexOf(flag);
  return index !== -1 ? argv[index + 1] : null;
};
const scene = value('--scene');
const out = value('--out');
if (!scene || !out) fail('usage: node tools/preview.mjs --scene PATH --out PATH.png [--at NUM/DEN | --time-ms N]', 2);

const args = scene.endsWith('.or3d')
  ? ['3d', 'preview', '--file', scene, '--out', out]
  : ['motion', 'render', '--file', scene, '--at', value('--at') ?? '0/1', '--output', out];
const timeMs = value('--time-ms');
if (scene.endsWith('.or3d') && timeMs) args.push('--time-ms', timeMs);

const result = runOr(args, null);
if (result.status !== 0) {
  process.stderr.write(result.stderr || result.stdout || 'preview failed\n');
  process.exit(result.status);
}
process.stdout.write(`${JSON.stringify(result.body ?? { out })}\n`);
