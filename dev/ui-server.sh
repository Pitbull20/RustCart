#!/bin/bash
# A server for working on the admin UI, on its own database. Inside the network of dev/compose.yaml it is
# http://dev:8080/. A debug build reads admin-ui/dist from the disk, so after `npm run build` just reload.
#
#   dev/d bash dev/ui-server.sh          start (or restart) and keep the data
#   dev/d bash dev/ui-server.sh reset    start with an empty shop and print a link for creating the owner
# RUSTCART_BIN is another program to run: a copy that is not replaced by the next build.
set -e
export PGPASSWORD=$(cat /secrets/db_password)
pkill -f 'rustcart serve' || true
pkill -f "${RUSTCART_BIN:-rustcart} serve" || true
# It finishes its work first, and until then the address is taken.
for i in $(seq 60); do curl -s http://127.0.0.1:8080/health/live > /dev/null || break; sleep 0.5; done
if [ "$1" = reset ]; then
  psql -h db -U rustcart -d rustcart -Xqc 'drop database if exists uidev' -c 'create database uidev'
  rm -rf /tmp/uidev
fi
export RUSTCART__DATABASE__HOST=db RUSTCART__DATABASE__NAME=uidev RUSTCART__DATABASE__PASSWORD_FILE=/secrets/db_password
export RUSTCART__PUBLIC_URL=http://dev:8080/ RUSTCART__DATA_DIR=/tmp/uidev
(cd /w && nohup ${RUSTCART_BIN:-/t/debug/rustcart} serve > /tmp/uidev.log 2>&1 &)
for i in $(seq 60); do curl -fs http://127.0.0.1:8080/health/ready > /dev/null && break; sleep 0.5; done
curl -fsS http://127.0.0.1:8080/health/ready; echo
[ "$1" = reset ] && grep -o 'http://dev:8080/admin/link#.*' /tmp/uidev.log || true
