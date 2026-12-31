// Which crate may depend on which. A crate sees only what stands to the left of it:
// kernel ← domain ← db, infra ← app ← modules, theme ← web ← rustcart.
import { execFileSync } from 'node:child_process';
const layer = { 'rc-kernel': 0, 'rc-domain': 1, 'rc-db': 2, 'rc-infra': 2, 'rc-app': 3, 'rc-modules': 4, 'rc-theme': 4, 'rc-web': 5, rustcart: 6 };
const meta = JSON.parse(execFileSync('cargo', ['metadata', '--no-deps', '--format-version', '1'], { maxBuffer: 1 << 28 }));
let bad = 0;
for (const p of meta.packages) {
  if (!(p.name in layer)) { console.error(`${p.name} is not in tools/check-layers.mjs`); bad++; continue; }
  for (const d of p.dependencies) {
    if (d.kind === 'dev' || !(d.name in layer)) continue;
    if (layer[d.name] >= layer[p.name]) { console.error(`${p.name} must not depend on ${d.name}`); bad++; }
  }
}
// The kernel and the rules of commerce know nothing of the outside world.
for (const name of ['rc-kernel', 'rc-domain']) {
  const uses = meta.packages.find((p) => p.name === name).dependencies.map((d) => d.name);
  for (const d of ['tokio', 'sqlx', 'axum', 'reqwest']) if (uses.includes(d)) { console.error(`${name} must not depend on ${d}`); bad++; }
}
console.log(bad ? `${bad} violations` : 'layers are fine');
process.exit(bad ? 1 : 0);
