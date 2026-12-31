# Contributing

The project is young and changes quickly. Before writing anything large, open an issue: it may already be planned differently in [`docs/design`](docs/design/).

## Rules the code follows

- Every change of data is a `Command` in `rc-app`, every read is a `Query`. A command without a permission does not compile.
- No network inside a transaction. `Ctx` has no HTTP client on purpose.
- SQL is written in place and checked against the schema at build time (`sqlx::query!`). After changing a query run `dev/d cargo sqlx prepare --workspace -- --all-targets --all-features` and commit `.sqlx`.
- A migration that removes something is spread over three releases, so that the previous version keeps working on the new schema.
- `unwrap` is for tests. `expect` says why it cannot happen.
- Money is never a float. `Money` has no `+`: `checked_add` returns an error for different currencies.
- A crate sees only the layers below it: `tools/check-layers.mjs`.
- Comments explain why, not what.

## Before a pull request

```
dev/d cargo fmt --all --check
dev/d cargo clippy --workspace --all-targets --all-features -- -D warnings
dev/d env RUSTCART_WASM=/t/wasm cargo test --workspace
dev/d bash -c 'cd admin-ui && npm run check'
```

A fix of a bug comes with a test that fails without it.
