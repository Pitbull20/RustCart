#!/bin/bash
# Upgrades a running server without Docker: a good version, a broken one, and back.
#
#   tests/upgrade.sh <program> <the same program built with a newer RUSTCART_BUILD_VERSION>
#
# The database comes from RUSTCART_TEST_DB (file with a password) and RUSTCART_TEST_DB_HOST.
set -euo pipefail
old=$(realpath "$1"); new=$(realpath "$2")
work=$(mktemp -d); port=18080; url="http://127.0.0.1:$port"
export PGPASSWORD=$(cat "$RUSTCART_TEST_DB") PGHOST=${RUSTCART_TEST_DB_HOST:-db} PGUSER=rustcart
db="t_upgrade_$$"
psql -d rustcart -Xqc "create database $db"
export RUSTCART__DATABASE__HOST=$PGHOST RUSTCART__DATABASE__NAME=$db RUSTCART__DATABASE__PASSWORD_FILE=$RUSTCART_TEST_DB
export RUSTCART__PUBLIC_URL=$url/ RUSTCART__LISTEN=127.0.0.1:$port RUSTCART__DATA_DIR=$work/data RUST_LOG=warn

# What systemd does in real life.
cat > "$work/restart" <<S
#!/bin/bash
[ -f $work/pid ] && kill \$(cat $work/pid) 2>/dev/null && while kill -0 \$(cat $work/pid) 2>/dev/null; do sleep 0.1; done
nohup $work/rustcart serve >> $work/log 2>&1 & echo \$! > $work/pid
S
chmod +x "$work/restart"
finish() { kill "$(cat "$work/pid")" 2>/dev/null || true; sleep 0.5; psql -d rustcart -Xqc "drop database if exists $db" || true; rm -rf "$work"; }
trap finish EXIT
wait_ready() { for _ in $(seq 100); do curl -fs "$url/health/ready" > /dev/null && return; sleep 0.2; done; cat "$work/log"; echo "the server does not start"; exit 1; }
version() { "$work/rustcart" --version | cut -d' ' -f2; }
expect() { [ "$2" = "$3" ] && echo "ok   $1" || { echo "FAIL $1: expected $3, got $2"; exit 1; }; }

cp "$old" "$work/rustcart"; "$work/restart"; wait_ready
first=$(version)
upgrade() { "$work/rustcart" upgrade "$@" --restart "$work/restart" --check "$url/health/ready" --check-seconds 10; }

! upgrade "$new" > "$work/out" 2>&1; grep -q "not signed" "$work/out"; expect "an unsigned program is refused" "$(version)" "$first"
! upgrade "$old" --allow-unsigned > "$work/out" 2>&1; grep -q "not newer" "$work/out"; expect "the same version is refused" "$(version)" "$first"

upgrade "$new" --allow-unsigned; wait_ready
second=$(version)
[ "$first" != "$second" ]; expect "the new version answers" "$(curl -fs "$url/health/ready")" ok
# One more is made if the new version has migrations of its own.
[ "$(ls "$work/data/backups" | wc -l)" -ge 1 ]; expect "a backup was made first" yes yes

# Starts, introduces itself, migrates, but cannot serve.
cat > "$work/broken" <<S
#!/bin/bash
case "\$*" in *version-json*) echo '{"version":"99.0.0","module_api":"0.2"}';; *migrate*) exit 0;; *) sleep 1; exit 1;; esac
S
chmod +x "$work/broken"
! upgrade "$work/broken" --allow-unsigned > "$work/out" 2>&1; cat "$work/out"; wait_ready
expect "a broken version is replaced by the working one" "$(version)" "$second"

# Modules that do not know the new contract stop the upgrade before anything is touched.
psql -d "$db" -Xqc "insert into module_package (module_id, version, sha256, storage_key, manifest) values ('a.b','1.0.0','','x','{}');
  insert into module (id, version, api_version, state, manifest) values ('a.b','1.0.0','0.1','active','{}')"
sed 's/99.0.0/98.0.0/' "$work/broken" > "$work/other"; chmod +x "$work/other"
! upgrade "$work/other" --allow-unsigned > "$work/out" 2>&1; grep -q "a.b (0.1)" "$work/out"; expect "an incompatible module stops the upgrade" "$(version)" "$second"
psql -d "$db" -Xqc "delete from module; delete from module_package"

# The previous version works on a schema that has moved one step further.
psql -d "$db" -Xqc "insert into _sqlx_migrations (version, description, success, checksum, execution_time) values (9999, 'from the future', true, '', 0)"
"$work/rustcart" upgrade --rollback --restart "$work/restart"; wait_ready
expect "rollback" "$(version)" "$first"
psql -d "$db" -Xqc "update schema_compat set min_version = '{100,0,0}'"
! "$work/rustcart" doctor > "$work/out" 2>&1; grep -q "100.0.0" "$work/out"; expect "too old for the schema is explained" yes yes
