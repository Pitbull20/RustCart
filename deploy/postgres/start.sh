#!/bin/bash
# Starts PostgreSQL with a memory limit on every process.
#
# Without it, a single SELECT from a module with a huge string makes Linux kill a database process,
# and PostgreSQL restarts all sessions, the core's included. With the limit the same query
# gets "out of memory" and everything else keeps working. Checked in crates/rc-modules/tests.
set -e
limit_mb="${PG_PROCESS_MEMORY_MB:-800}"
if [ "$1" = postgres ]; then
  shift
  # The core needs this marker: it gives modules database access only when it sees this limit.
  # Defaults of PostgreSQL are meant for spinning disks, and compiling queries only pays off in long reports.
  set -- postgres -c "rustcart.process_memory_mb=$limit_mb" -c random_page_cost=1.1 -c jit=off "$@"
fi
ulimit -v $((limit_mb * 1024))
exec docker-entrypoint.sh "$@"
