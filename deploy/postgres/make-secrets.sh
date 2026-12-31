#!/bin/bash
# Creates the database passwords on first run. Running it again changes nothing.
# The application sees only its own password; the superuser password stays in the database volume.
set -euo pipefail
umask 077
new() { [ -s "$1" ] || { head -c 32 /dev/urandom | base64 | tr -d '/+=\n' > "$1.tmp" && mv "$1.tmp" "$1"; }; }
new /secrets/db/postgres
new /secrets/db/rustcart
cp /secrets/db/rustcart /secrets/app/db_password
chown -R postgres:postgres /secrets/db
chown -R "${APP_UID:-10001}:${APP_UID:-10001}" /secrets/app
chmod 700 /secrets/db /secrets/app
