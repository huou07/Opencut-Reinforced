#!/usr/bin/env node
// Runs a list of OR CLI argument arrays sequentially against the open project,
// one at a time (project mutations advance the revision and must not race).
//
//   node tools/batch.mjs --plan plan.json [--attach POINTER] [--json]
//
// `plan.json` is a JSON array of argument arrays, e.g.
//   [["timeline","add-track","--kind","video"],
//    ["timeline","insert-clip","--track",T,"--media",M,"--at","0/1",
//     "--source-start","0/1","--duration","5/1"]]
// Stops at the first failing command and reports its index and error.

import { readFileSync } from 'node:fs';
import { resolvePointer, runOr, fail } from './lib/or-run.mjs';

const argv = process.argv.slice(2);
const asJson = argv.includes('--json');
const planIndex = argv.indexOf('--plan');
const planPath = planIndex !== -1 ? argv[planIndex + 1] : null;
if (!planPath) fail('usage: node tools/batch.mjs --plan plan.json [--attach POINTER] [--json]', 2);
const pointer = resolvePointer(argv);
if (!pointer) fail('no session pointer: open a project in OR, or pass --attach PATH', 2);

let plan;
try {
  plan = JSON.parse(readFileSync(planPath, 'utf8'));
} catch (error) {
  fail(`cannot read plan: ${error.message}`, 2);
}
if (!Array.isArray(plan) || plan.some((item) => !Array.isArray(item))) {
  fail('the plan must be a JSON array of argument arrays', 2);
}

const results = [];
for (let index = 0; index < plan.length; index += 1) {
  const args = plan[index].map(String);
  const outcome = runOr(args, pointer);
  const changed = outcome.body?.changed ?? outcome.body?.command?.changed ?? null;
  results.push({ index, args, status: outcome.status, changed, body: outcome.body });
  if (outcome.status !== 0) {
    if (asJson) {
      process.stdout.write(`${JSON.stringify({ ok: false, failed_at: index, results }, null, 2)}\n`);
    } else {
      process.stderr.write(`command ${index} failed: ${args.join(' ')}\n${outcome.stderr || outcome.stdout}\n`);
    }
    process.exit(outcome.status);
  }
}

if (asJson) {
  process.stdout.write(`${JSON.stringify({ ok: true, results }, null, 2)}\n`);
} else {
  process.stdout.write(`applied ${results.length} command(s) successfully\n`);
}
