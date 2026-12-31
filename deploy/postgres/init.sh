#!/bin/bash
# One-time setup of a new cluster. The official PostgreSQL image runs it as the superuser.
#
# Afterwards RustCart works as the ordinary user `rustcart`. It may create roles for modules and temporary
# databases for checking backups, but it is not a superuser. Every hardening line appeared after a specific attack during stage E0.
set -euo pipefail
app_password=$(cat "${RUSTCART_DB_PASSWORD_FILE:?}")
psql=(psql -v ON_ERROR_STOP=1 -X -q -U "$POSTGRES_USER")

"${psql[@]}" -d postgres -v pw="$app_password" <<'SQL'
create role rustcart login createrole createdb password :'pw';
-- The core sets a module's temporary file limit, but only a superuser may set that parameter.
grant set on parameter temp_file_limit to rustcart;
revoke connect on database postgres, template1 from public;
SQL

# template1 is the template for new databases: the working one and the temporary ones that verify backups.
"${psql[@]}" -d template1 -f "$(dirname "$0")/harden.sql.part"
"${psql[@]}" -d postgres -c 'create database rustcart owner rustcart'
