# RustCart

Self-hosted e-commerce platform in Rust. Everything OpenCart does, without its architectural debts.

> **Status: early development.** The foundation is ready: accounts and rights, audit, events and jobs, sandboxed modules, backups and upgrades. Products can be entered, imported, shown, searched, filtered and compared, the look is changed by themes and blocks. Customers can order with delivery or pickup and pay by card (Stripe, LiqPay), on delivery or by bank transfer, and the owner works with orders, stock and refunds. Customer accounts are not there yet. See the [roadmap](docs/design/10-roadmap.md) (in Ukrainian).

[Українською](README.uk.md)

## What makes it different

- **Modules cannot break the shop.** They are WebAssembly components with declared permissions and limits on time, memory and database use. A hundred hostile calls at once delay other requests by less than a millisecond, even on one core.
- **Nothing is lost or done twice.** Every change is written together with its event and audit record in one transaction. Workers can be killed at any moment.
- **Backups that are known to restore.** Every scheduled backup is encrypted, restored into a temporary database and compared with the original.
- **Search that understands people.** Word forms, typos, product codes and the wrong keyboard layout, in Ukrainian and English: the right product is among the first five for 195 of 200 test queries. A category of 13,000 products with all its filters and their counts is made in under 30 ms.
- **Upgrades that return by themselves** if the new version does not work.
- **One program and PostgreSQL.** No Redis, no nginx, no PHP.

## Try it

```
git clone https://github.com/Pitbull20/RustCart && cd RustCart
docker compose up -d --build
docker compose logs app        # contains the link for creating the owner
```

The first build takes several minutes. Open the link from the log on the same computer: by default the shop listens only on `127.0.0.1:8080`. For a real domain put a TLS proxy in front and describe it in `.env`:

```
PUBLIC_URL=https://shop.example.com/
# Whose word about the visitor's address to believe. Without it all visitors look like one, and somebody
# else's wrong passwords will lock you out. This network covers a proxy on the same machine.
TRUSTED_PROXIES=172.16.0.0/12
```

With Caddy one line is enough, and it gets the certificate by itself: `shop.example.com { reverse_proxy 127.0.0.1:8080 }`. Do not open port 8080 to the world.

**Keep a copy of the master key** apart from backups: `docker compose cp app:/data/master.key .` Without it neither secrets nor backups can be opened.

## Commands

```
docker compose exec app rustcart doctor           explains what is wrong with the installation
docker compose exec app rustcart backup create    makes a copy and checks it; also: verify, restore, list
docker compose exec app rustcart access-link --email you@example.com    if you have lost the password or the phone
```

## Products from a spreadsheet

[The format](docs/csv.md) of import and export: one line is one variant, an empty cell changes nothing.

## Themes

Put a folder with one file of styles next to the shop's data, and it is a theme: no build, no restart. Everything that it does not have comes from its parent, and one that is broken does not break the shop. [The guide](docs/theme-guide.md) begins with a theme in five minutes; [`themes/night`](themes/night/) is an example. Colours, fonts and the logo are changed in a form, without files at all.

## Writing modules

[The guide](docs/module-guide.md) shows a complete shipping module in 30 lines and a block for pages of the shop. The contract is in [`wit/`](wit/), the SDK in [`sdk/rust`](sdk/rust/), real examples in [`modules/`](modules/).

## Development

Everything runs in containers, the host needs only Docker, Bash and Node.

```
docker compose -f dev/compose.yaml up -d --build
dev/d sh crates/rc-modules/tests/build.sh /t/wasm
dev/d env RUSTCART_WASM=/t/wasm cargo test --workspace
```

See [CONTRIBUTING.md](CONTRIBUTING.md). Design documents live in [`docs/design`](docs/design/) and are in Ukrainian for now. To report a vulnerability, see [SECURITY.md](SECURITY.md).

## Licence

The core is under [MPL-2.0](LICENSE): changes to its files stay open, your modules and themes may have any licence. The SDK is under MIT or Apache-2.0.

RustCart is an independent project. It is not affiliated with the Rust Foundation or OpenCart.
