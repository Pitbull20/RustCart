// Which crate may depend on which. A crate sees only what stands to the left of it:
// kernel ← db, infra ← app ← modules ← web ← rustcart.
import { execFileSync } from 'node:child_process';
const layer = { 'rc-kernel': 0, 'rc-db': 1, 'rc-infra': 1, 'rc-app': 2, 'rc-modules': 3, 'rc-web': 4, rustcart: 5 };
const meta = JSON.parse(execFileSync('cargo', ['metadata', '--no-deps', '--format-version', '1'], { maxBuffer: 1 << 28 }));
let bad = 0;
for (const p of meta.packages) {
  if (!(p.name in layer)) { console.error(`${p.name} is not in tools/check-layers.mjs`); bad++; continue; }
  for (const d of p.dependencies) {
    if (d.kind === 'dev' || !(d.name in layer)) continue;
    if (layer[d.name] >= layer[p.name]) { console.error(`${p.name} must not depend on ${d.name}`); bad++; }
  }
}
// The kernel knows nothing of the outside world.
const kernel = meta.packages.find((p) => p.name === 'rc-kernel').dependencies.map((d) => d.name);
for (const d of ['tokio', 'sqlx', 'axum', 'reqwest']) if (kernel.includes(d)) { console.error(`rc-kernel must not depend on ${d}`); bad++; }
console.log(bad ? `${bad} violations` : 'layers are fine');
process.exit(bad ? 1 : 0);
