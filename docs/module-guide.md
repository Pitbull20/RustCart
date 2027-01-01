# Writing a module

A module is a WebAssembly component that the shop runs in a sandbox. It has no files, environment or sockets: everything it needs, it asks the shop for through the SDK, and only within the permissions the owner has agreed to.

The contract is version **0.2** and may still change before RustCart 1.0.

## A complete module

```
my-module/
  Cargo.toml
  module.toml               what it can do and what it may touch
  settings.schema.json      the settings form, optional
  src/lib.rs
```

`Cargo.toml`:

```toml
[package]
name = "my-module"
version = "0.1.0"
edition = "2024"

[lib]
crate-type = ["cdylib"]

[dependencies]
rustcart-sdk = { path = "../../sdk/rust" }
serde = { version = "1", features = ["derive"] }
serde_json = "1"

[profile.release]
opt-level = "s"
lto = true
panic = "abort"
strip = true

[workspace]
```

`module.toml`:

```toml
id = "acme.my-module"       # publisher.name
version = "0.1.0"
api = "0.2"
name = { en = "My shipping", uk = "Моя доставка" }

[provides]
shipping-rates = {}
```

`settings.schema.json` is ordinary JSON Schema. The admin UI draws a form from it, and the shop never passes wrong settings to the module:

```json
{
  "type": "object",
  "required": ["price_minor"],
  "properties": {
    "price_minor": { "type": "integer", "minimum": 0, "title": "Price, minor units", "x-title": { "uk": "Ціна, копійки" } }
  }
}
```

`src/lib.rs`:

```rust
use rustcart_sdk::shipping::{Rate, RateRequest, ShippingRates};
use rustcart_sdk::{CallContext, Lifecycle, ModuleError, Money, Result, module, read_settings, read_store_settings};

struct MyModule;
module!(MyModule: shipping_rates);

#[derive(serde::Deserialize)]
struct Settings { price_minor: i64 }

impl Lifecycle for MyModule {
    // The owner reads this text when checking the settings.
    fn health(store_id: String) -> Result<String> {
        let _: Settings = read_store_settings(&store_id)?;
        Ok("ok".into())
    }
}

impl ShippingRates for MyModule {
    fn rates(ctx: CallContext, req: RateRequest) -> Result<Vec<Rate>> {
        if req.destination.country != "UA" {
            return Ok(vec![]); // "we do not deliver there" is not an error
        }
        let s: Settings = read_settings(&ctx)?;
        Ok(vec![Rate {
            code: "flat".into(),
            title: "Courier".into(),
            price: Money::new(s.price_minor, "UAH"),
            includes_tax: true,
            eta_days: Some((1, 3)),
            input_schema: None,
        }])
    }

    fn validate(_ctx: CallContext, rate_code: String, _req: RateRequest, _values: String) -> Result<()> {
        if rate_code == "flat" { Ok(()) } else { Err(ModuleError::InvalidInput(format!("unknown rate {rate_code}"))) }
    }
}
```

Build, pack and install:

```
rustup target add wasm32-wasip2
cargo build --release --target wasm32-wasip2
rustcart module pack . --wasm target/wasm32-wasip2/release/my_module.wasm --out my-module.rcm
rustcart module install my-module.rcm --allow-unsigned
```

The same file can be uploaded in the admin UI, which first shows the owner what the module asks for.

## Capabilities

| `[provides]` | `module!` | Trait | Called |
|---|---|---|---|
| `shipping-rates` | `shipping_rates` | `shipping::ShippingRates` | at checkout |
| `shipping-suggest` | `shipping_suggest` | `shipping::ShippingSuggest` | while filling in a field |
| `shipping-labels` | `shipping_labels` | `shipping::ShippingLabels` | in the background |
| `shipping-tracking` | `shipping_tracking` | `shipping::ShippingTracking` | in the background |
| `event-handler = { events = ["store.updated"] }` | `event_handler` | `events::EventHandler` | after every such event, in order |
| `scheduled-task` | `scheduled_task` | `tasks::ScheduledTask` | by `[[schedule]]` or `background::enqueue` |
| `admin-source` | `admin_source` | `admin::AdminSource` | for `[[admin.page]]` |
| `storefront-block` | `storefront_block` | `blocks::StorefrontBlock` | for `[[block]]`, see [below](#blocks-on-pages) |
| `payment-checkout` | `payment_checkout` | `payments::PaymentCheckout` | for `[[payment]]`, see [below](#taking-money) |
| `payment-operations` | `payment_operations` | `payments::PaymentOperations` | when the owner gives money back or takes what is held |
| `payment-webhooks` | `payment_webhooks` | `payments::PaymentWebhooks` | when the provider tells something |

The full list, including taxes and prices, is in [`wit/capabilities.wit`](../wit/capabilities.wit). The shop does not call the rest yet. Shipping is called from stage E3, when checkout appears; until then only `rustcart` itself and tests call it.

Events of the core so far: `store.created`, `store.updated`, `setting.changed`, `module.installed`, `module.updated`, and `created`, `updated`, `deleted` for `product`, `category`, `brand`, `option` and `attribute`, for example `product.updated`. The payload of an update has `fields`: which parts have changed. An import of a hundred thousand products sends as many events.

## Taking money

The customer pays on a page of the provider and comes back; the store never sees the card. Complete examples are [`modules/stripe`](../modules/stripe) (a redirect, and a provider that knows repeated requests) and [`modules/liqpay`](../modules/liqpay) (a form, and one that does not).

```toml
# module.toml
[provides]
payment-checkout = {}
payment-operations = {}
payment-webhooks = {}

[permissions]
net = ["api.pay.example"]          # where the module itself goes
send_to = ["checkout.pay.example"] # where customers are sent

[[payment]]
code = "card"
title = { en = "Card", uk = "Картка" }
```

The shop calls `offers` every time somebody opens the checkout, so it must not go to the network: it only says which methods can be used in this currency and for which sums. `start` begins a payment, `fetch` asks what has become of it, `capture`, `refund` and `void` do what their names say, and `receive` understands a message of the provider.

**All of them answer with a report**, and a good report has everything that the provider knows about the payment: each operation with its state. The shop counts an operation once however often it is told, by `provider_ref` or by our `idempotency_key`, and counts the sums itself. Put the key into every operation that the shop has asked for, in every report: most providers keep it in metadata, and for one that does not, remember it in `kv`. A refund without our key is one that the owner has made in the account of the provider, and is counted as one more, unless a person has already said how ours has ended and the sum is the same. A hold is taken only once, so a capture without a key is the one that the shop has asked for. So do not remember anything between calls and do not send only what is new: ask the provider and tell all of it. What you have once called `Pending` must not just disappear from a later report: say that it has failed, or the shop waits for it and does not let the customer pay anew.

- `closed` means that nobody can pay this payment any more. Then the customer may begin another one. A card that was refused on a page where another one can be tried is not `closed`.
- Money that is only held is `authorize`; letting it go is `void`. What a bank has taken back is `chargeback`.
- `void` closes the page. Money that is held is let go only if `release` is set: without it the shop does not know of that money yet, so somebody has paid at that very moment. Leave it and tell it.
- If you do not know whether something has been done, return `Temporary`, and the same call comes again with the same key and `again` = true. So it does if the shop itself has died in the middle. A provider that recognizes the key may simply be asked once more. If asking once more could move the money twice, do not: look what has become of it, and if that is not clear, return an operation that is `Pending` with a `note`. The owner looks into the account of the provider and says how it was.
- Return `Rejected` only if nothing has happened and nothing will.
- Take the id of the payment from what the provider has signed or answered, and never from an unsigned message.
- `receive` may get a message hours later: the shop keeps it while the module is switched off. Return `Rejected` for a wrong signature and an empty list for something that is not about this shop.

The address for messages is `https://<shop>/hooks/<module>/<store>`; `start` gets it as `webhook_url`, and the owner sees it in **Delivery and payment**. Messages only make things faster: the shop asks by itself when the customer comes back, and then after 2, 10 and 60 minutes and a day. What has been paid is asked about now and then for four months more, so what a bank takes back is not missed.

To see the whole way without a provider, add **Trial payment** to the store.

## Blocks on pages

A block is something that the owner puts on a page of the shop next to banners and products. A complete example is [`modules/faq`](../modules/faq).

```
module.toml
blocks/faq.schema.json      settings of the block, optional
templates/faq.html          how it looks
locales/en.ftl, uk.ftl      its texts
src/lib.rs
```

```toml
# module.toml
[provides]
storefront-block = {}

[[block]]
code = "faq"
title = { en = "Questions and answers", uk = "Питання й відповіді" }
about = { en = "Every answer opens when its question is pressed." }
```

The module gets the settings of the block and the page (`{"kind": "product", "entity_id": "…"}`; kinds are `home`, `category`, `product`, `page`, `search`), and returns data for a template:

```text
impl StorefrontBlock for Faq {
    fn render(ctx: CallContext, block: String, settings: String, page: String) -> Result<BlockOutput> {
        let s: Settings = serde_json::from_str(&settings)?;
        show("faq.html", &s, 3600) // remember it for an hour
    }
}
```

**Time.** A page waits for a module for 0.2 seconds. The call itself may take 4: its answer is kept for the next visitors. What is older than `cache_seconds` is still shown while a fresh answer is being made. Every combination of settings, page, language and currency is kept apart, and nothing about the visitor is known. `background::invalidate("tag")` drops answers that had this tag in `cache_tags`, in all processes, within two seconds; saving settings of the module drops all of them. After thousands of tags in a row all blocks of the module are dropped at once: slower for a moment, but never old. 0 seconds means that the module is asked every time.

**Templates** are a small part of Jinja: `{{ }}`, `if`, `for`, `include "…"`, comparisons, `and`, `or`, `not`, `-`, `%`, the function `t`, the filters `money`, `number`, `date`, `sign`, `length`, `first`, `last`, `default`, `upper`, `lower` and the tests `defined`, `undefined`, `none`, `odd`, `even`. There are no variables, macros, lists and putting texts together: do it in the module. A template sees `data`, `locale` and `direction`; a name that does not exist is a mistake.

The result is cleaned: no scripts, `style`, `id`, `data-…`, forms and frames. Use classes of the theme (`prose`, `shelf`, `button`) and ordinary HTML such as `<details>`. A theme may have its own template for your block, so describe your data in the README. Names of texts are lowercase letters, digits and dashes: others work, but the owner cannot change them.

**Limits:** 64 KB of data and of a template, 256 KB of HTML and 5000 tags in it, 0.5 seconds to show a block, 500 words and signs inside of one `{{ }}`, 1000 characters for an argument of `t`, 4 KB for one text, 256 KB for a language, 1 MB and 10,000 texts in all of them, 1 MB of templates, 64 KB of settings, 50 tags of up to 200 bytes.

Mistakes do not break the page: the block is not there, and the reason is in the log of the module.

Settings are described the same way as those of the module. `"x-multiline": true` makes a field of several lines. Secrets are not allowed here.

## Permissions

```toml
[permissions]
net = ["api.example.com"]      # https to exactly these domains
send_to = ["pay.example.com"]  # where customers go to pay, see "Taking money"
kv = true                      # up to 16 MB of keys and values
db = true                      # own tables, created by migrations/*.sql of the package
events = true                  # publishing events and queueing own tasks
shipments = "read"
"customers.pii" = "the recipient's name and phone are printed on the label"
```

Ask only for what you need: every line is shown to the owner. If an update asks for more, it waits for consent, and the old version keeps working.

## Types

Decimal numbers come as strings, so that nothing is rounded on the way. Money is an integer in the smallest units: `Money::new(7000, "UAH")` is 70 hryvnias.

| Type | Fields |
|---|---|
| `CallContext` | `store_id: String`, `vendor_id: Option<String>`, `locale: String` (`"uk"`, `"pt-BR"`), `currency: String`, `request_id: String`, `sandbox: bool` |
| `RateRequest` | `origin: Option<Address>`, `destination: Address`, `lines: Vec<ParcelLine>`, `subtotal: Money` |
| `Address` | `country` (`"UA"`), `region: Option<String>`, `city`, `postcode`, `line1`, `line2`, `recipient`, `phone: Option<String>`, `extra: String` (JSON) |
| `ParcelLine` | `line_id`, `variant_id`, `sku`, `name`, `quantity`, `unit_price: Money`, `weight_g: Option<String>`, `dimensions_mm: Option<(String, String, String)>` |
| `Rate` | `code`, `title`, `price: Money`, `includes_tax: bool`, `eta_days: Option<(u16, u16)>`, `input_schema: Option<String>` (JSON Schema of extra fields) |

## Errors

| `ModuleError` | Means | What the shop does |
|---|---|---|
| `InvalidInput` | the request is wrong; the customer may see the text | does not retry |
| `NotConfigured` | the owner has not finished the settings | tells the owner |
| `Rejected` | the outside service has refused | does not retry |
| `Temporary` | a passing failure | retries later |
| `Internal` | a bug in the module | counts it as a failure |

After five failures in a row the module is switched off for half a minute, and the owner sees why. The text of a panic is in the module's log.

## Limits

Each call starts with clean memory: global variables do not survive. 128 MB of memory, 4 s in total and 100 ms of processor time at checkout, more in the background. 10,000 requests to the host per call; each one that reaches the database counts as 20.

Some things add up over time:

| | At once | After that |
|---|---|---|
| Log | 128 KB | 1 KB a second; the rest is dropped and counted |
| Events and tasks, 1 KB each plus the payload | 4 MB | 8 KB a second; `publish` and `enqueue` return an error |
| Size of one payload | 64 KB | |
| Time of queries to own tables | 2 minutes | one connection may be busy all the time, the others wait |
| Own tables | 1 GB, the owner may change it | reading only |

One call holds at most 4,000 things of the host, such as shipments. All modules together get half of the background workers, one module a quarter.

Handlers of events and tasks may be called again after a failure, so repeating them must be harmless. `create` of shipping labels gets an `idempotency_key` for that.

## Own tables

Migrations are plain SQL in `migrations/0001_init.sql`, run in order as the module's own PostgreSQL user. A schema may hold tables, indexes, views, sequences, enums and domains. Functions, triggers, materialized views, range types, casts and row security are not available. An applied migration must never be changed; add a new one. The previous version of the module must keep working after the migration, otherwise rollback is not possible.

Applied migrations are remembered in the table `_applied_migration` of your schema. Backups save and restore your tables separately, under a user with another name, so do not write the name of the current user into a constraint: such tables will not restore.

At run time `db::query` and `db::execute` accept `select`, `insert`, `update`, `delete`, `merge` and `with`.

## Signing

```
rustcart module keygen publisher.key
rustcart module pack . --wasm … --key publisher.key --out my-module.rcm
```

Keep the key: updates of an installed module must be signed by the same one.

## TypeScript

Works, but there is no SDK yet. Components built by `jco componentize` with the QuickJS backend are accepted as they are. Expect about 2 MB per module and roughly 20 times more processor time than Rust, which is fine for shipping and payments and too much for prices.
