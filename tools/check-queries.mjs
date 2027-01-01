// Whether descriptions of queries in .sqlx are up to date. Run right after `cargo sqlx prepare`:
// compares what it has written with what is committed.
//
// `cargo sqlx prepare --check` does almost the same, but it also compares whether columns may be null. sqlx guesses
// that from the plan of the query, and the plan depends on statistics, so two databases with one schema disagree.
import { execFileSync } from 'node:child_process';
import { readdirSync, readFileSync } from 'node:fs';
const git = (...args) => execFileSync('git', args, { encoding: 'utf8', maxBuffer: 1 << 28 });
const lasting = (text) => {
  const q = JSON.parse(text);
  delete q.describe.nullable;
  return JSON.stringify(q);
};
const now = new Set(readdirSync('.sqlx'));
const committed = new Set(git('ls-tree', '--name-only', 'HEAD', '.sqlx/').split('\n').filter(Boolean).map((f) => f.slice(6)));
const bad = [
  ...[...now].filter((f) => !committed.has(f)).map((f) => `${f}: not committed`),
  ...[...committed].filter((f) => !now.has(f)).map((f) => `${f}: no such query any more`),
  ...[...now].filter((f) => committed.has(f) && lasting(readFileSync(`.sqlx/${f}`, 'utf8')) !== lasting(git('show', `HEAD:.sqlx/${f}`))).map((f) => `${f}: differs`),
];
// sqlx reads columns by their numbers. The next version adds a column, and this one, if somebody goes back to it, reads
// the wrong ones.
const star = [...now].filter((f) => /^\s*(with\b[^]*\)\s*)?select\s+([\w."]+\s*,\s*)*\w+\.\*/i.test(JSON.parse(readFileSync(`.sqlx/${f}`, 'utf8')).query));
for (const f of star) bad.push(`${f}: name the columns instead of \`x.*\``);
for (const b of bad) console.error(b);
console.log(bad.length ? 'run `cargo sqlx prepare --workspace -- --all-targets --all-features` and commit .sqlx' : `${now.size} queries are up to date`);
process.exit(bad.length ? 1 : 0);
