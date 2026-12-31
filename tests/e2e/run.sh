#!/bin/bash
# The end-to-end tests against the development server, in the container of Playwright:
#
#   tests/e2e/run.sh                       start with an empty shop and run the tests
#   tests/e2e/run.sh --keep --project=screens   keep the shop; the rest goes to `playwright test`
#
# Pictures and traces go to $OUT, by default tests/e2e/results.
set -e
here=$(cd "$(dirname "$0")" && (pwd -W 2> /dev/null || pwd))
out=${OUT:-$here/results}
mkdir -p "$out"
if [ "$1" = --keep ]; then
  shift
else
  "$here/../../dev/d" env "RUSTCART_BIN=${RUSTCART_BIN:-/t/debug/rustcart}" bash dev/ui-server.sh reset | grep -o 'http://.*/admin/link#.*' > "$out/owner-link"
fi
# Every name in the zone .dev, and `dev` itself, is on the browsers' built-in list of HTTPS-only sites. Browsers have
# a policy for exactly this case: local names of one word that happen to be on the list.
policy='{"HSTSPolicyBypassList":["dev"]}'
MSYS_NO_PATHCONV=1 exec docker run --rm --network rustcart-dev_default --ipc=host \
  -v "$here:/e2e" -v rustcart-dev_e2e:/e2e/node_modules -v rustcart-dev_target:/t:ro -v "$out:/out" -w /e2e \
  -e BASE_URL=http://dev:8080/ -e OWNER_LINK="$(cat "$out/owner-link")" -e MODULES=/t/wasm -e OUT=/out \
  mcr.microsoft.com/playwright:v1.66.1-noble bash -c "
    mkdir -p /etc/opt/chrome_for_testing/policies/managed && echo '$policy' > /etc/opt/chrome_for_testing/policies/managed/local.json
    npm ci --no-audit --no-fund --loglevel=error > /dev/null && exec npx playwright test \"\$@\"" -- "${@:---project=shop}"
