#!/bin/bash
# The shop as an owner gets it: a clean installation with one command, the browser, a backup that comes
# back to life on another server, and a module that cannot take the database down.
#
# Needs Docker. Uses its own Compose projects and removes them at the end.
#   SKIP_BUILD=1     take the images as they are
#   SKIP_BROWSER=1   without the admin UI
set -euo pipefail
export MSYS_NO_PATHCONV=1
cd "$(dirname "$0")/../.."
here=$PWD; command -v cygpath > /dev/null && here=$(cygpath -m "$here")
A=rustcart-acceptance B=rustcart-acceptance-restored
work=$(mktemp -d); command -v cygpath > /dev/null && work=$(cygpath -m "$work")
# The browser runs in the same network. Not http://app: browsers know the whole zone .app as HTTPS-only.
export PUBLIC_URL=http://shop.test:8080/ LISTEN=127.0.0.1:0
one() { docker compose -p "$A" "$@"; }
two() { docker compose -p "$B" "$@"; }
finish() {
  code=$?
  [ $code = 0 ] || one logs --tail 60 app db || true
  one down -v --timeout 5 > /dev/null 2>&1 || true
  two down -v --timeout 5 > /dev/null 2>&1 || true
  rm -rf "$work"
  exit $code
}
trap finish EXIT
ok() { echo "ok   $1"; }
fail() { echo "FAIL $1"; exit 1; }

echo "== clean installation"
one down -v > /dev/null 2>&1 || true
[ -n "${SKIP_BUILD:-}" ] || one build
one up -d --wait 2>&1 | tail -3
link=$(one logs app | grep -o 'http://shop.test:8080/admin/link#[A-Za-z0-9_-]*' | tail -1)
[ -n "$link" ] && ok "one command, and the link for the owner is in the log" || fail "no link in the log"
one exec -T app rustcart doctor > "$work/doctor" 2>&1 || true
grep -q '^ok   modules may have their own tables$' "$work/doctor" && ok "the database is protected from modules" || { cat "$work/doctor"; fail "protection"; }
[ "$(one exec -T db psql -U postgres -d rustcart -Xtc "select rolsuper from pg_roles where rolname = 'rustcart'" | tr -d ' \r\n')" = f ] && ok "the shop is not a superuser" || fail "superuser"
[ "$(one exec -T app id -u | tr -d '\r')" = 10001 ] && ok "the program does not run as root" || fail "root"

echo "== modules for the browser tests"
mkdir -p "$work/modules"
docker build -q -t rustcart-test-modules -f tests/acceptance/modules.Dockerfile . > /dev/null
docker run --rm --user "$(id -u):$(id -g)" -v "$work/modules:/out" rustcart-test-modules sh -c 'cp -r /modules/. /out/'
for m in flat-rate nova-post faq stripe liqpay bank hostile; do
  one cp "$work/modules/$m" app:/tmp/"$m" > /dev/null 2>&1
  one exec -T app rustcart module pack "/tmp/$m" --out "/tmp/$m.rcm" > /dev/null
  one cp "app:/tmp/$m.rcm" "$work/modules/$m.rcm" > /dev/null 2>&1
done
ls "$work/modules"/*.rcm > /dev/null && ok "packages are built" || fail "packages"

echo "== browser"
ip=$(docker inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' "$(one ps -q app)")
[ -n "${SKIP_BROWSER:-}" ] || docker run --rm --ipc=host --network "${A}_default" --add-host "shop.test:$ip" -v "$here/tests/e2e:/src:ro" -v "$work/modules:/modules:ro" \
  -e BASE_URL=http://shop.test:8080/ -e "OWNER_LINK=$link" -e MODULES=/modules -e CI=1 \
  mcr.microsoft.com/playwright:v1.66.1-noble bash -c 'cp -r /src /e2e && cd /e2e && npm ci --no-audit --no-fund --silent && npx playwright test --project=shop'
[ -n "${SKIP_BROWSER:-}" ] && echo "skipped" || ok "browser tests"

echo "== a module against the database"
one exec -T app rustcart module install /tmp/hostile.rcm --allow-unsigned
started() { one exec -T db psql -U postgres -d rustcart -Xtc 'select pg_postmaster_start_time()'; }
before=$(started)
pw=$(one exec -T app cat /secrets/db_password | tr -d '\r')
for i in 1 2 3; do
  one exec -T -e PGPASSWORD="$pw" db psql -h 127.0.0.1 -U rustcart -d rustcart -Xtc "select length(string_agg(repeat('x', 1000000), '')) from generate_series(1, 900)" > "$work/bomb$i" 2>&1 &
done; wait
grep -q 'out of memory' "$work"/bomb* && [ "$before" = "$(started)" ] && ok "a heavy query is refused, PostgreSQL keeps running" || { cat "$work"/bomb*; fail "PostgreSQL"; }

echo "== sudden death"
one kill -s KILL app > /dev/null 2>&1; one up -d --wait > /dev/null 2>&1
one exec -T app curl -fsS http://127.0.0.1:8080/health/ready > /dev/null && ok "comes back after SIGKILL" || fail "the shop is dead"

echo "== numbers for Prometheus"
# A worker has no pages, and its numbers are needed as much.
one exec -T -e RUSTCART__TELEMETRY__METRICS=127.0.0.1:9464 app sh -c \
  'timeout 6 rustcart worker > /dev/null 2>&1 & sleep 3; curl -fsS http://127.0.0.1:9464/metrics; wait' > "$work/metrics" 2>&1 || true
grep -q '^rustcart_database_up 1' "$work/metrics" && grep -q '^rustcart_jobs_waiting ' "$work/metrics" && ok "a worker tells its numbers" || { head -5 "$work/metrics"; fail "metrics"; }
[ "$(one exec -T app curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:8080/metrics)" != 200 ] && ok "strangers do not see them" || fail "metrics are on the shop itself"

echo "== backup on another server"
sql() { "$1" exec -T db psql -U postgres -d rustcart -Xtc "$2" | tr -d ' \r\n'; }
sql one "insert into mod_evil__hostile.note values (1, 'kept')" > /dev/null
one exec -T app rustcart backup create > "$work/created" 2>&1 || { cat "$work/created"; fail "backup"; }
# A copy without tables of modules is still a copy, so the program only warns. Here it must be complete.
grep -q 'warning' "$work/created" && { cat "$work/created"; fail "the backup is not complete"; } || ok "the backup is complete, with tables of modules"
one exec -T app rustcart backup verify 2>&1 | grep -q ': ok, ' && ok "the backup is verified" || fail "verify"
file=$(one exec -T app rustcart backup list | tail -1 | tr -d '\r')
one cp "app:$file" "$work/copy.rcbackup" > /dev/null 2>&1; one cp app:/data/master.key "$work/master.key" > /dev/null 2>&1
staff() { sql "$1" "select (select count(*) from staff_user), (select string_agg(id || state, ',' order by id) from module)"; }
two up -d --wait db > /dev/null 2>&1
two run --rm -T --no-deps --user root --entrypoint sh -v "$work:/in:ro" app -c \
  'install -o rustcart -m 600 /in/master.key /data/master.key && install -o rustcart -m 600 /in/copy.rcbackup /data/copy.rcbackup && chown rustcart /data' > /dev/null 2>&1
two run --rm -T app backup restore /data/copy.rcbackup 2> /dev/null | grep -q '^restored' && ok "restored from two files: the backup and the key" || fail "restore"
two up -d --wait > /dev/null 2>&1
[ "$(staff one)" = "$(staff two)" ] && ok "the same people and modules" || fail "data differ"
[ "$(sql two "select body from mod_evil__hostile.note")" = kept ] && ok "tables of modules are there too" || fail "tables of modules"
two exec -T app rustcart module list | grep -q 'evil.hostile .* active' && ok "modules work there" || fail "modules"
! two run --rm -T app backup restore /data/copy.rcbackup > "$work/again" 2>&1 && grep -q 'not empty' "$work/again" && ok "a living shop is not overwritten" || fail "overwritten"

echo; echo "everything works"
