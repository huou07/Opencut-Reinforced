#!/usr/bin/env node
// Project inspection in one command: summary (+ dirty), timeline overview,
// problems and validation. Read-only; prints a compact JSON report (or text).
//
//   node tools/inspect.mjs [--attach POINTER] [--json]

import { resolvePointer, runOr, fail } from './lib/or-run.mjs';

const argv = process.argv.slice(2);
const asJson = argv.includes('--json');
const pointer = resolvePointer(argv);
if (!pointer) {
  fail('no session pointer: open a project in OR, or pass --attach PATH', 2);
}

const summary = runOr(['project', 'summary'], pointer);
if (summary.status !== 0) {
  process.stderr.write(summary.stderr || summary.stdout || 'project summary failed\n');
  process.exit(summary.status);
}
const overview = runOr(['timeline', 'overview'], pointer);
const problems = runOr(['timeline', 'problems'], pointer);
const validate = runOr(['project', 'validate'], pointer);

const report = {
  summary: summary.body,
  overview: overview.body?.timeline_overview ?? null,
  problems: problems.body?.timeline_problems ?? null,
  validate: validate.body?.project_validate ?? null,
};

if (asJson) {
  process.stdout.write(`${JSON.stringify(report, null, 2)}\n`);
  process.exit(0);
}
const s = report.summary ?? {};
const o = report.overview ?? {};
const p = report.problems ?? { errors: [], warnings: [], info: [] };
const v = report.validate ?? {};
process.stdout.write(
  `${s.name ?? 'project'} @ rev ${s.summary?.project_revision ?? '?'}` +
    `${s.dirty === undefined ? '' : ` dirty=${s.dirty}`}` +
    `${s.saved_revision === undefined ? '' : ` saved=${s.saved_revision}`}\n` +
    `tracks=${(o.tracks ?? []).length} clips=${(o.tracks ?? []).reduce((n, t) => n + (t.clips?.length ?? 0), 0)} markers=${(o.markers ?? []).length}\n` +
    `problems: ${p.errors?.length ?? 0} error(s), ${p.warnings?.length ?? 0} warning(s), ${p.info?.length ?? 0} info\n` +
    `validate: ${v.ok === true ? 'ok' : 'NOT READY'}\n`,
);
