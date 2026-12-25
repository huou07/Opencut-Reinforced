#!/usr/bin/env node
// Shared helpers for the OR workspace agent scripts.
//
// Every script talks to the project only through `tools/or` (the CLI wrapper
// next to this file) and the session pointer in the workspace root. No script
// opens the .orproj directly.

import { spawnSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

export const WORKSPACE_ROOT = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  '..',
);

export function orBinary() {
  const wrapper = path.join(WORKSPACE_ROOT, 'tools', process.platform === 'win32' ? 'or.cmd' : 'or');
  if (existsSync(wrapper)) return wrapper;
  throw new Error(`the OR CLI wrapper is missing at ${wrapper}`);
}

/// The session pointer: `--attach` value, else project.web.json / project.json.
export function resolvePointer(argv) {
  const attachFlag = argv.indexOf('--attach');
  if (attachFlag !== -1 && argv[attachFlag + 1]) return argv[attachFlag + 1];
  for (const name of ['project.web.json', 'project.json']) {
    const candidate = path.join(WORKSPACE_ROOT, name);
    if (existsSync(candidate)) return candidate;
  }
  return null;
}

/// Runs `tools/or` with `--attach POINTER --json`, returning parsed JSON.
export function runOr(args, pointer) {
  const full = [
    ...args,
    ...(pointer ? ['--attach', pointer] : []),
    '--json',
  ];
  const result = spawnSync(orBinary(), full, {
    encoding: 'utf8',
    cwd: WORKSPACE_ROOT,
  });
  const stdout = (result.stdout ?? '').trim();
  let parsed = null;
  try {
    parsed = stdout ? JSON.parse(stdout) : null;
  } catch {
    parsed = null;
  }
  return { status: result.status ?? 1, body: parsed, stdout, stderr: result.stderr ?? '' };
}

export function pointerFromFile(file) {
  try {
    const value = JSON.parse(readFileSync(file, 'utf8'));
    return value;
  } catch {
    return null;
  }
}

export function fail(message, code = 2) {
  process.stderr.write(`${message}\n`);
  process.exit(code);
}
