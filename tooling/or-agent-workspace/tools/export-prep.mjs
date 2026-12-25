#!/usr/bin/env node
// Export readiness check before running `or export start`:
// validates the project, lists missing media and canonical problems, and
// reports the machine's export formats (ffmpeg profile availability).
//
//   node tools/export-prep.mjs [--attach POINTER] [--json]

import { resolvePointer, runOr, fail } from './lib/or-run.mjs';

const argv = process.argv.slice(2);
const asJson = argv.includes('--json');
const pointer = resolvePointer(argv);
if (!pointer) fail('no session pointer: open a project in OR, or pass --attach PATH', 2);

const validate = runOr(['project', 'validate'], pointer);
const problems = runOr(['timeline', 'problems'], pointer);
const formats = runOr(['export', 'formats'], null);

const validation = validate.body?.project_validate ?? {};
const checks = {
  ready: validation.ok === true,
  errors: validation.errors ?? problems.body?.timeline_problems?.errors ?? [],
  warnings: validation.warnings ?? problems.body?.timeline_problems?.warnings ?? [],
  missing_media: validation.missing_media ?? [],
  duration: validation.duration ?? null,
  formats: formats.body ?? null,
};

if (asJson) {
  process.stdout.write(`${JSON.stringify(checks, null, 2)}\n`);
} else {
  process.stdout.write(
    `ready: ${checks.ready ? 'yes' : 'no'} — ${checks.errors.length} error(s), ${checks.warnings.length} warning(s), ` +
      `${checks.missing_media.length} missing media\n`,
  );
  for (const error of checks.errors) process.stdout.write(`ERROR ${error.code}: ${error.message}\n`);
}
process.exit(checks.ready ? 0 : 1);
