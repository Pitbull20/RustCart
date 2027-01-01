# Writing a theme

A theme is a folder with templates, styles and texts. You need to know HTML, CSS and a little of [Jinja](https://docs.rs/minijinja/latest/minijinja/syntax/); you do not need Rust, a build tool or a restart of the shop. Change a file, reload the page, and the change is there.

A theme never starts from nothing. Everything that it does not have comes from its parent, and the standard theme, `default`, stands at the end of every chain. So a theme may be one file of styles.

## The first theme in five minutes

The folder for themes is `themes` inside of the shop's `data_dir` (`/var/lib/rustcart/themes` in the Docker image). The name of a folder is the code of the theme: lowercase letters, digits and dashes.

```
themes/
  sea/
    theme.toml
    assets/sea.css
```

`theme.toml`:

```toml
name = "Sea"
version = "1.0.0"
description = "Calm and blue."
styles = ["sea.css"]
```

`assets/sea.css`:

```css
h1,
h2 {
  letter-spacing: 0;
}
.wall {
  border-radius: 1rem 1rem 0 0;
}
```

Open **Appearance → Themes** in the admin panel. The theme is already on the list. Press **Try on**: you walk around the shop in it, and customers still see the old one. When it is ready, press **Use**.

If something is wrong, the shop goes on with the last version that worked, and nobody but you notices. What is wrong, with the file and the line, is written on the page with themes: [there is more about it](#when-something-is-wrong).

A complete example is [`themes/night`](../themes/night): a dark theme made of five files. You will often need files of the standard theme to copy a part of them. They are in [`themes/default`](../themes/default) and in the admin panel under **Files**. On the server `rustcart theme unpack ~/standard` writes them into a new folder; keep it outside of `themes/`, or it becomes one more theme.

## What may be in the folder

| Path | What it is |
|---|---|
| `theme.toml` | The name, styles, scripts and settings |
| `layouts/*.html` | The frame of a page: `base.html` is the whole document, `page.html` adds the header and the footer |
| `pages/*.html` | One file for every kind of page |
| `partials/*.html` | Parts that other templates include |
| `mail/*.html` | Letters about orders |
| `modules/<module id>/*.html` | Your own look for blocks of modules |
| `locales/<language>.ftl` | Texts: words on buttons, messages |
| `assets/*` | Styles, scripts, fonts, pictures. No folders inside |

Names consist of Latin letters, digits, `-`, `_` and `.`. Anything else in the folder is ignored, so you may keep notes and sources there. Up to 1000 files, 5 MB each.

## theme.toml

```toml
name = "Sea"                 # required
version = "1.0.0"            # required
description = "Calm and blue."
parent = "default"           # another theme may be a parent too; `default` if there is no line
styles = ["sea.css"]         # files of assets/, added after those of the parent
scripts = ["sea.js"]         # the same; they are loaded as modules
```

### Settings

A setting is a field that the owner changes in the admin panel without touching files. In templates it is `settings.<name>`, in styles `var(--<name>)`, with `_` replaced by `-`.

```toml
[[settings]]
name = "accent"
kind = "color"
default = "#0a7ea4"          # always six digits
label = { en = "Highlights", uk = "Виділення" }
hint = { en = "Discounts and buttons." }   # optional
```

| `kind` | Fields | In a template | In styles |
|---|---|---|---|
| `color` | `default`; `on = ["paper"]` names colours that it is written on, and the form warns if it cannot be read there | `"#0a7ea4"` | the colour |
| `choice` | `default`, `choices = [{ value = "serif", label = { en = "With serifs" }, css = "Georgia, serif" }]` | the `value` | the `css` of the choice, if it has one |
| `number` | `default`, `min`, `max`, `unit = "rem"` | the number | the number with the unit |
| `switch` | `default = true` | `true` or `false` | — |
| `text` | `default = ""` | the text, up to 500 characters | — |
| `picture` | — | the id of a file or `none`; show it as `/files/<id>` | — |

Settings of the parent are there as well. To change one, name it and say only what is different; the rest stays. This is the easiest way to make a theme:

```toml
[[settings]]
name = "paper"
default = "#f6efe1"

[[settings]]
name = "corner"
default = 0.75
```

With another `kind` it becomes another setting, and then it has to be described completely. The order of `choices` and their values cannot be changed in part: write the whole list.

A `text` is the same in all languages. Words belong to [texts](#texts), and a setting is for what is not translated: a phone, opening hours.

**Settings of the standard theme**

| Name | Kind | Default | Where it is seen |
|---|---|---|---|
| `logo` | picture | — | the header, instead of the name of the shop |
| `ink` | color | `#15181b` | text, lines, buttons, the background of the footer. It is written on `paper`, `wall` **and** `accent`, so it has to be readable on all three |
| `paper` | color | `#ffffff` | the background of pages, and the text on buttons and in the footer |
| `wall` | color | `#eff1ee` | behind photos, tiles of categories, tags |
| `accent` | color | `#ffd91a` | price tags with a discount, the frame around what is in focus. **The text on it is `ink`**, so one of the two has to be light and the other dark. If both are light or both are dark, give `.tag.sale` and `.skip` a colour of their own, as `night.css` does |
| `letters`, `headings` | choice | `commissioner` | fonts; also `system` and `serif` |
| `corner` | number | 0, from 0 to 1.5 rem | photos, tiles, buttons, fields |
| `blend` | switch | on | photos on white melt into `wall`; switch it off for a dark theme |
| `compare` | switch | on | the link "Compare" next to products |

**A dark theme** is `ink` light, `paper` and `wall` dark, `blend` off, and a few lines of styles. Photos of goods are usually on white, so without these lines they look like white squares on a dark wall:

```css
:root {
  color-scheme: dark;
}
.wall:has(img),
.tile img {
  background: #fff;
}
```

## Templates

A file of your theme replaces the file of the parent with the same path. To change only a part, name the file of a certain theme with its code:

```jinja
{# partials/header.html: the header of the standard theme with one line above it #}
<p class="motto">{{ settings.motto }}</p>
{% include "default:partials/header.html" %}
```

```jinja
{# pages/missing.html: everything as it was, except for one block #}
{% extends "default:pages/missing.html" %}
{% block title %}Oops{% endblock %}
```

Blocks that can be changed this way, in all templates of the standard theme:

| Template | Blocks |
|---|---|
| every page | `title`, `body`, and `main` inside of it |
| `pages/cart.html` | inside of `main`: `slip`, the receipt beside the goods |
| `pages/checkout.html` | inside of `main`: `more` (the comment and the company), `slip` with the sum and the button |
| `pages/order.html` | inside of `main`: `slip` |
| `mail/*.html` | `subject`, `main` |
| `pages/product.html` | inside of `main`: `gallery`, `cost`, `choices`, `buy`, and `below` with everything under the photo: `facts` (attributes), `description`, `tags`, `around` (accessories and similar products) |

Inside of a block `{{ super() }}` is what the parent has there, and `{{ self.facts() }}` is another block of the same page. Every block asks by itself whether it has something to show, so an empty one leaves nothing behind. Only for a part that is not a block copy the whole file: then updates of the standard theme do not reach it.

```jinja
{# pages/product.html: a line above the price, and the description before attributes #}
{% extends "default:pages/product.html" %}
{% block cost %}
{% if page.related %}<p>{{ t("sea-similar", count=page.related|length) }}</p>{% endif %}
{{ super() }}
{% endblock %}
{% block below %}{{ self.description() }}{{ self.facts() }}{{ self.tags() }}{{ self.around() }}{% endblock %}
```

`sea-similar` is a new text, so it needs a line in `locales/en.ftl`, and in the file of every other language that you speak ([more about texts](#texts)). Without it the page cannot be shown:

```
sea-similar = { $count ->
    [one] { $count_text } similar product
   *[other] { $count_text } similar products
}
```

Rules that differ from what you may be used to:

- **Everything is escaped.** Write `{{ name }}` and do not think about quotes. Only texts that the shop has cleaned itself are shown with `|safe`: `description_html`, `body_html`, `html` of blocks.
- **A missing name is a mistake**, not an empty line. If something may be absent, it is `none`, and `{% if %}` works as usual. For your own optional variables use `is defined`.
- One `{{ }}` or `{% %}` has up to 500 names and signs, and one file up to 100 `elif`. Lists and dictionaries may be longer.
- Variables of a template are seen in the partials that it includes: `{% set card = product %}{% include "partials/card.html" %}`.

### Functions and filters

Besides everything of [MiniJinja](https://docs.rs/minijinja/latest/minijinja/filters/index.html):

| | |
|---|---|
| `t("products-found", count=5)` | a text in the language of the page |
| `asset("icon.svg")` | the address of a file of `assets/` |
| `price\|money` | `{"amount": "1299.90", "currency": "UAH"}` → `1 299,90 ₴` |
| `"1234.5"\|number` | `1 234,5`, in the way of the language |
| `"2026-12-31"\|date` | `31.12.2026` |
| `"UAH"\|sign` | `₴` |
| `"UA"\|country` | `Україна`, in the language of the page |
| `text\|lines` | a text of several lines, with `<br>` between them: for what somebody has typed |

### Pictures

`/files/<id>` is the file as it was uploaded, `/files/<id>?w=480` is a smaller one. Widths are 160, 480, 960 and 1600, and no others. A picture in a template is an object: `id`, `width`, `height` (they may be `none`), `alt`.

```jinja
<img src="/files/{{ p.id }}?w=480" srcset="/files/{{ p.id }}?w=480 480w, /files/{{ p.id }}?w=960 960w" sizes="50vw" alt="{{ p.alt }}">
```

### The card of a product

`partials/card.html` is one line of every list:

```jinja
<li class="item">
  <div class="wall">…the photo, or the first letter of the name in <span class="blank">…</div>
  <div class="edge">
    {% set price = card.price %}{% include "partials/price.html" %}
    <h3><a href="{{ href if href is defined else card.url }}"{% if card.lang %} lang="{{ card.lang }}"{% endif %}>{{ card.name }}</a></h3>
    {% if href is not defined %}{% set id = card.id %}{% set of = card.name %}{% include "partials/against.html" %}{% endif %}
  </div>
</li>
```

The whole card is one link, and this is done by styles: the link in `<h3>` is stretched over the card, which is `position: relative`. So:

- do not wrap the card into another `<a>`, a link inside of a link is not allowed;
- whatever has to be pressed by itself, as the link "Compare" (`.against`), needs `position: relative; z-index: 2`;
- the price, the photo and anything else may stand in any order;
- `.item` is a container (`container-type: inline-size`), and the height of `.wall` is counted from its width. To line cards up with `subgrid`, switch it off: `.item { container-type: normal }` and `.item .wall { height: auto; aspect-ratio: 1 }`.

Classes that you will meet most often: `.shelf` is a list of cards (a grid with as many columns of at least 15rem as there is place for, two on a phone, and no gap between them), `.item` a card, `.wall` a photo with its background, `.edge` what stands under it, `.tag` a price (`.sale` with a discount, `.none` without a price), `.about` the right column of a product, `.facts` attributes, `.prose` texts of the owner, `.button`, `.heading` the title of a page with a number next to it, `.unseen` what only screen readers say.

## What a page knows

On every page except `closed` and `suggest`:

| | |
|---|---|
| `locale`, `direction` | `uk`, `ltr` or `rtl` |
| `store.name`, `store.url` | the shop and its first page in this language |
| `head` | `title`, `description`, `canonical`, `noindex`, `picture`, `languages`, `structured`: `layouts/base.html` puts them where they belong |
| `styles`, `scripts`, `settings_url` | addresses of files for `<head>` |
| `settings` | settings of the theme |
| `menu` | two levels of categories: `name`, `url`, `here`, `children`, `more` |
| `menus.header`, `menus.footer` | menus of the owner, see below |
| `blocks` | blocks of the owner by places, see below |
| `crumbs` | the way here: `name`, `url`, `lang` |
| `languages`, `currencies` | `code`, `name`, `url`, `current`; empty if there is nothing to choose from |
| `search.url`, `search.text` | for the search form; the field is called `q` |
| `compare` | the address of the comparison; add `?p=<product id>` |
| `cart.url`, `cart.items` | the cart: its address and how many things there are in it |
| `trial`, `draft`, `preview` | whoever works here tries a theme on, looks at blocks that are not published, or at a shop that is not open: show a line about it |
| `page` | the page itself |

**`lang`** next to a name is the language that it is really written in, if it is not the one of the page. Put it into `lang="…"`, so that screen readers change the voice. Names of options and attributes are objects with `text` and `lang`.

### Pages

| File | `page` |
|---|---|
| `home.html` | nothing: everything is in `blocks.main` |
| `category.html` | `name`, `description_html`, `picture`, `children` (categories inside), and a list of products |
| `brand.html` | `name`, `description_html`, `picture`, `all` (the address of all brands), and a list of products |
| `search.html` | `text` (what has been typed), `loose` (nothing has all the words, these have some), and a list of products |
| `product.html` | see below |
| `brands.html` | `letters`: `letter` and `brands` with `name`, `url`, `picture`, `products` (how many); `total` |
| `compare.html` | `products` (`card`, `brand`, `url` without this one), `rows` (`name`, `unit`, `values` for every product, `differs`), `more` (`card`, `url` with this one), `most` |
| `cart.html` | `lines`, `codes`, sums, `ready`, `open`, `checkout` (an address), `note`, see below |
| `checkout.html` | `lines`, `codes`, sums, `form`, `asks`, `countries`, `shippings`, `payments`, `delivery`, `terms`, `problems`, `seen`, `url`, `note`, see below |
| `order.html` | an order that has been made, see below |
| `pay.html` | the page between the shop and the provider that takes the money: `number`, `sum`, and `go` (an address) or `form` (`to` and `fields`) |
| `trial.html` | where the trial payment pretends to be a bank: `number`, `sum`, `url` |
| `page.html` | a page of the owner: `name`, `body_html`, `draft` |
| `missing.html` | nothing |
| `gone.html` | a product that is not sold any more; `instead` is a category with something similar, or `none` |
| `suggest.html` | under the search field while somebody is typing, without a layout: `products`, `total`, `all` |
| `closed.html` | the shop is not open: no `page`, only `locale`, `direction`, `store`, `head`, `status` (`draft`, `maintenance`, `closed`), `styles`, `scripts` and `settings` |

**A card of a product** is the same everywhere: `id`, `name`, `lang`, `url`, `picture`, `price`, `sold_out`. A price is `none` if there is no price in this currency, otherwise `price`, `old` (crossed out, or `none`), `from` (`true` if variants cost differently) and `up_to`.

**A list of products** (`partials/listing.html` shows all of it):

| | |
|---|---|
| `products` | cards |
| `paging.page`, `.pages`, `.total` | numbers |
| `pages` | `number` (`none` is a gap), `url`, `current`; `previous` and `next` are addresses or `none` |
| `sorts` | `code` (empty, `new`, `price`, `-price`, `name`), `url`, `current` |
| `filters.groups` | `kind` (`price`, `brand`, `option`, `attribute`), `key` (the name of the field), `name`, `values` (`value`, `name`, `swatch`, `count`, `chosen`) or `range` (`low`, `high`, `from`, `to`, `unit`) |
| `chips`, `clear` | what has been chosen, with addresses that take it away |
| `kept` | hidden fields of the form with filters: `name`, `value` |

`values` is also a method of dictionaries in Jinja, so write `g["values"]` and not `g.values`.

**A product**: `id`, `name`, `summary`, `description_html`, `brand` (`name`, `url`), `pictures`, `videos` (ids of files), `choices` (options: `name`, `display`, `chosen`, `values` with `name`, `url`, `chosen`, `exists`, `swatch`, `picture`), `chosen` (the variant: `id`, `sku`, `price`, `codes`, `stock.state` (`in`, `few` with `stock.left`, `order`, `out`), `buy` with `min`, `step` and `max`; `none` if nothing is sold now, and `buy` is `none` if this variant cannot be bought), `sold_out` (no variant has enough in stock to be ordered), `price`, `tax_included` (`true`, `false` or `none`), `attributes` (`name`, `unit`, `values`: `kind` is `text`, `number`, `bool` or `date`), `tags` (`text`, `url`, `lang`), `accessories` and `related` (cards), `hidden` (why customers do not see it, or `none`).

**The cart.** A line has `id`, `name`, `lang`, `url`, `sku`, `picture`, `options` (`name`, `value`), `qty`, `min`, `step`, `max`, `price` (of one), `full` and `total` (before discounts and after them) and `trouble`: `none`, or `kind` is `gone`, `out`, `few` (with `left`) or `quantity` (with `nearest`). All three prices are `none` if it cannot be bought. A code has `code`, `label`, `amount` and `why` it gives nothing. `ready` says that everything can be bought as it is, and `open` that the owner has written how orders are paid; lead to `checkout` only if both are true. `note` is what has come of the last form, and its words are texts that begin with `cart-`.

Everything in the cart is done by forms that are sent to `cart.url`, so it works without scripts. The field `do` says what to do:

| `do` | Other fields |
|---|---|
| `add` | `variant`, `qty` |
| `set`, `remove` | `line`, and `qty` for `set` |
| `code`, `drop-code` | `code` |

Put `data-cart` on a form, and the script of the standard theme sends it without leaving the page. For this it needs `data-swap="cart"` around the cart, `data-swap="sign"` on the link in the header (`partials/cart.html`), and an element with the class `said` outside of them, where the answer is told and read aloud. `data-items` on that link is the number in it: with it, a page that the browser shows again from its memory notices that the cart has changed. Words of `data-total` are read aloud from an element with `data-hear="total"` after every change. If the theme has no `data-swap="cart"`, every form leads to the page of the cart. **A header of your own needs that link**, or customers will not find their cart.

**Sums** are the same in the cart and in the checkout: `full` (goods before discounts), `discounts` (`label`, `code`, `amount`), `discount` (all of them together), `charges` (`kind`, `label`, `amount`: the delivery and everything else that is not goods; none in the cart), `total`, `tax_included` (`true`: taxes are in the prices, `false`: they are added, `none`: there are none), `taxes` (`name`, `percent`, `amount`), `hints` (discounts that are near: `label` and `left`) and `free_delivery` (the name of a promotion that will make the delivery free, or `none`). `partials/sums.html` shows all of it.

**The checkout** is one form that is sent to `page.url`. Everything that has been typed is kept, so the page is the same after every answer. The field `do` is `count` (show the page again with what it costs now) or `place` (order). Names of fields: `name`, `phone`, `email`, `country`, `region`, `city`, `postcode`, `line1`, `line2`, `branch`, `shipping`, `payment`, `comment`, `company`, `tax_number`, `terms`. Their values are in `form`.

- `asks` says what to ask for: `phone`, `region` and `postcode` are `needed`, `optional` or `no`. If `postcode_first` is `true`, the price of the delivery depends on the postcode: ask for it next to the country, before ways of delivery. `place` is `address`, `branch` (a post office: its number goes to the field `branch`, and not to the street) or `none` (the customer comes).
- `countries` have `code` and `name`. `shippings` and `payments` have `id`, `kind`, `label`, `note`, `chosen`, and ways of delivery have `price`. `delivery` is `false` if there is nothing to bring.
- `problems` is a dictionary from names of fields to what is wrong: `required`, `bad_email`, `bad_phone`, `needs_postcode`, `no_delivery`, `no_payment`, `terms_needed`. It is filled after somebody has tried to order; only `no_delivery` and `no_payment`, which no form can correct, are there at once.
- A field that is not in the form keeps what it had. So a page that asks for less does not make the shop forget the rest. The order takes only what `asks` names.
- **`seen` has to come back** in a hidden field. It is a fingerprint of the sums on the page: if they have changed since then, the shop shows the new ones instead of ordering.
- The first button of the form is what the key Enter presses, so it should be `count`.

With `data-order` on the form the script of the standard theme asks for new sums when a field with `data-recount` changes, and replaces parts with `data-swap` (`delivery`, `payment`, `slip`). `data-total` and `data-hear="total"` work as in the cart.

**An order**: `number`, `placed_on`, `state` (`open`, `completed`, `cancelled`), `payment_status`, `fulfillment_status`, `lines` (`name`, `sku`, `options`, `qty`, `price`, `full`, `total`, `picture`), `full`, `discounts`, `charges` and `taxes` (`name`, `amount`), `total`, `tax_included`, `shipping`, `shipping_note`, `payment`, `instructions`, `due` (what is left to pay) and `due_on`, `person` (`email`, `phone`, `address`, `comment`; `none` two months after the order), `shipments` (`carrier`, `tracking_no`, `tracking_url`, `sent_on`), `steps` (`kind`, `on`, `message`, `amount`, `late`). Names in it are in the language in which it was made: `locale`. The page opens only by a link that nobody can guess, and everybody who has the link sees it.

If it is paid by card, `to_pay` says that the customer still has to do it (until `due_at`), and then the page needs a form that is sent to `page.url` with `do` = `pay`. `waiting` says that they can still go back to the cart: `do` = `change`. While `payment_status` is `pending`, a bank is thinking, and nobody has to pay again. `refunded` is what has gone back, `to_return` what will go back after the order has been cancelled, `test` that no real money was taken. `note` is what has come of the last form, and its words are texts that begin with `pay-`. The script of the standard theme looks at the page again for two minutes while there is something with `data-money`.

**On the way to pay** `pay.html` leads further by itself: with `go` through the block `meta` (`<meta http-equiv="refresh">`), with `form` through a script that sends a form with `data-leave`. Keep the link and the button: they are for those who have no scripts.

**Menus.** A line has `text`, `url` (`none` for a heading), `kind` (`home`, `categories`, `heading`, `link`), `here`, `lang`, `children` and `more`. `text` is empty if the owner has not named the line: then it is the theme that has words for `home` and `categories`.

**Blocks.** The owner fills places on pages, and `partials/blocks.html` shows one place: `{% set slot = "bottom" %}{% include "partials/blocks.html" %}`. The places are `main` on the first page, `top` and `bottom` in a category, `bottom` on a product, a page and the search. Keep all of them, or the owner's work disappears. Every block has `id` and `kind`:

| `kind` | |
|---|---|
| `text` | `html`, `lang` |
| `slides` | `slides`: `picture`, `narrow` (for phones, or `none`), `title`, `text`, `alt`, `url` |
| `products` | `title`, `source` (`newest`, `discounted`, `category`, `chosen`), `products` |
| `categories` | `title`, `tiles`: `name`, `url`, `picture` |
| `module` | `module`, `block`, `html` |

To change how a block of a module looks, put a template with the same name as its own into `modules/<module id>/`: for questions and answers it is `modules/acme.faq/faq.html`. The names are in the folder `templates` of the package, which is a usual zip, and its own template is the best beginning. It gets `data`, and `t()` knows texts of the module. To see what is in `data`, write `<pre>{{ data|tojson(indent=2) }}</pre>` for a while.

Keep the class `guest` on the element around `html`. Modules may use any classes, and scripts of the standard theme do not look inside of it.

### Letters

A letter is a template in `mail/`: `placed`, `paid`, `shipped`, `cancelled`, `refunded` and `note` go to the customer, `new-order` and `attention` to the owner, `test` checks the mail. `attention` is about money that a person has to decide about; `step.kind` says what: `money_left`, `overpaid`, `chargeback`, `hold_lost`, `refund_failed`, `refund_unclear`, `capture_failed`, `capture_unclear` or `payment_unclear`. Each has the blocks `subject` and `main` and extends `mail/layout.html`. A letter knows `locale`, `direction`, `store`, `settings`, `order` (the same as on the page of an order), `url` (that page), `step` (what the letter is about, with `message`), `shipment` and `origin`: put it before `/files/…`, because a letter is read far from the shop.

Mail programs know little of CSS: write styles into `style="…"` and use tables for columns. The plain version, for those who see no HTML, is made of the same letter, so there is nothing else to write. To see a letter, press **Send a test letter** in **System → Mail**, or order something in your own shop. A letter with a mistake is sent as the standard theme writes it, and the mistake is on the page with themes.

## Texts

`locales/uk.ftl` is a file of [Fluent](https://projectfluent.org/fluent/guide/). Write only what you change or add, the rest comes from the parent:

```
newest = Щойно приїхало
days-left = { $count ->
    [one] Лишився { $count_text } день
    [few] Лишилося { $count_text } дні
   *[other] Лишилося { $count_text } днів
}
```

`{{ t("days-left", count=3) }}`. A whole number comes in two ways: `$count` chooses the form, `$count_text` is written in the way of the language. If there is no text in the language of the page, the English one is shown, so always have `en.ftl` for your own texts. The owner may change any text in **Appearance → Texts**.

## Styles and scripts

- Files of `assets/` get a new address whenever they change, so browsers never show an old one. In styles write `url(photo.jpg)` with the name alone, in templates `asset("photo.jpg")`.
- There are no inline styles and scripts: the security policy of the shop does not run `<style>`, `style="…"`, `<script>…</script>` and `onclick`. Pictures may come from other sites, everything else only from the theme.
- Use the variables of the settings instead of colours, and the owner will be able to change them. The standard theme also has `--soft` (secondary text), `--hair` (thin lines), `--gap` (the margin of the page) and `--edge` (thick lines).
- Every page has to work without scripts. Scripts of the standard theme replace parts of the page with `data-swap="…"` and need their `data-…` attributes: if you copy a template, keep them.

## When something is wrong

| Mistake | When it is found | What customers see |
|---|---|---|
| `theme.toml`, a template that cannot be read (`{% if %}` is not closed), braces in styles and in texts, a file that is named and does not exist | At once | The last version that worked |
| A name that does not exist (`{{ page.nema }}`), a text that does not exist | When that page is opened | The same page made by the standard theme |
| A property of CSS that does not exist | Never: browsers skip it silently | |

Both kinds are written under the theme in **Appearance → Themes** and in the log of the shop. If something is not closed, the line is the one where the file ends, and not where it was opened. While you are trying a theme on, a mistake of the second kind is shown to you in place of the page. Without the admin panel, `rustcart theme check themes/sea` finds mistakes of the first kind only.

If your changes do not appear, look there first: most likely the shop still shows the previous version.

## Editing in the admin panel

**Appearance → Themes → Files** changes files without access to the server. Changes go into a draft; **Try on** shows it to you alone, **Publish** to everybody, and any earlier version can be brought back. The folder on the server is not touched: what is published covers the files of the folder. A draft that does not work cannot be published.

## Before you give it to customers

- Walk with the keyboard only: every link and button can be reached, and you can see where you are.
- Zoom to 200 % and make the window 320 pixels wide: nothing runs out to the side.
- Text differs from its background at least 4.5 : 1; the form with settings counts it for you.
- There is one `<h1>` on a page, and `<main id="main" tabindex="-1">` stays: the link "Skip to content" leads there.
- Look at a product without a photo, without a price, with a very long name, and at a search that finds nothing.
- Try another language, and one that is written from right to left if the shop may need it: use `margin-inline-start` and not `margin-left`.
