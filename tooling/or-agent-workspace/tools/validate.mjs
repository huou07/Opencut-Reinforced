#!/usr/bin/env node
// Read-only pre-delivery check: `project validate` and `timeline problems`.
// Exits 0 when there are no errors, 1 when errors exist, 2 on usage failure.
//
//   node tools/validate.mjs [--attach POINTER] [--json]

import { resolvePointer, runOr, fail } from './lib/or-run.mjs';

const argv = process.argv.slice(2);
const asJson = argv.includes('--json');
const pointer = resolvePointer(argv);
if (!pointer) {
  fail('no session pointer: open a project in OR, or pass --attach PATH', 2);
}

const validate = runOr(['project', 'validate'], pointer);
if (validate.status !== 0) {
  process.stderr.write(validate.stderr || validate.stdout || 'project validate failed\n');
  process.exit(2);
}
const result = validate.body?.project_validate ?? {};
const problems = runOr(['timeline', 'problems'], pointer).body?.timeline_problems ?? {};
const errors = result.errors ?? problems.errors ?? [];
const warnings = result.warnings ?? problems.warnings ?? [];

if (asJson) {
  process.stdout.write(
    `${JSON.stringify({ ok: result.ok === true, errors, warnings, missing_media: result.missing_media ?? [] }, null, 2)}\n`,
  );
} else {
  for (const error of errors) process.stdout.write(`ERROR ${error.code}: ${error.message}\n`);
  for (const warning of warnings) process.stdout.write(`WARNING ${warning.code}: ${warning.message}\n`);
  process.stdout.write(`validate: ${errors.length === 0 ? 'ok' : `${errors.length} error(s)`}\n`);
}
process.exit(errors.length === 0 ? 0 : 1);
