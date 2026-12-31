# Products in a spreadsheet

One line is one variant. Export and import use the same columns, so the easiest way to get a template is to export a few products. An exported file that is imported back changes nothing.

## Rules

- **An empty cell means "leave it as it is".** A file with only `sku` and `price` is a normal file: it changes prices and nothing else.
- **A lone dash removes the value.** `-` in `old_price` takes the crossed out price away, `-` in `name:en` removes the English texts. A text that really is a dash is written as `'-`.
- **Existing variants are found by `sku`**, letter case does not matter. Without a known SKU the line makes a new product. If a product has several variants, a line with a price needs a SKU or options, otherwise it is not clear which variant it is about.
- **Lines of one new product** have the same text in `product`, any text you like. In exported files it is the id of the product. Keep these lines together.
- Brands, categories, values of options and choices of attributes that do not exist yet are created. Options and attributes themselves have to exist: a spreadsheet does not say what type they are.
- **An error in one product does not stop the others.** Lines that are joined by `product` are imported all together or not at all: a corrected line alone would otherwise make a second product.
- Errors in the file itself are shown before anything changes. Numbers of lines are the same as in the spreadsheet.
- One import runs at a time. If an error of the shop has stopped it, it can be started again and goes on from the same place.

## Columns

Words after a colon are a language, a currency or a code. Without them the main language and currency are meant. The common Ukrainian and English titles (`Назва`, `Ціна`, `Артикул`, `Title`, `Barcode`) are understood too.

| Column | What is in it |
|---|---|
| `product` | Joins lines of one product |
| `sku` | Article number of the variant. Given by the shop if empty |
| `name:uk`, `summary:uk`, `description:uk` | Texts. The description is HTML |
| `meta_title:uk`, `meta_description:uk` | For search engines |
| `address:uk` | The address of the page, without the slash in front: `black-t-shirt`. A dash makes a new one out of the name. The old address keeps leading here |
| `status` | `draft`, `active` or `archived`; `Draft`, `On sale` and `Archived` work too, as the admin UI calls them |
| `kind` | `physical`, `digital` or `service` |
| `brand` | Name |
| `categories` | `Clothes > T-shirts; Sale`. The first one is the main one |
| `stores` | Codes of stores: `main; outlet`. A new product without them is sold everywhere |
| `price:UAH`, `old_price:UAH` | `1234.50` and `1 234,50` both work |
| `option:color` | A value that makes this variant different |
| `weight_g`, `length_mm`, `width_mm`, `height_mm` | Numbers |
| `code:ean`, `code:mpn` | Barcodes and other codes |
| `attribute:material` | Choices of a list go through `;`. Yes and no are `true` and `false`, dates look like `2026-12-31` |
| `attribute:care:uk` | Attributes that are texts have a language |

Texts that belong to the whole product are taken from its first line that has them.

## Numbers

`1,234` is one thousand in one country and one and a quarter in another, so such a number is an error and not a guess. Write `1234`, or `1.2340`. The export does the same: `1.234` goes out as `1.2340`.

Spreadsheets like to turn a long barcode into `4,82E+12`. The digits are lost at that moment, so this is an error too. Format the column as text before you paste barcodes into it.

## Files

CSV with commas, semicolons or tabs, in UTF-8, UTF-16 or Windows-1251, up to 64 MB, 300,000 lines and 500 columns. Descriptions take most of a file: a large catalogue can be exported without them. A name that begins with `=`, `+`, `-` or `@` is exported with an apostrophe in front, so that a spreadsheet does not run it as a formula; the import takes the apostrophe away.

A price like `1299,90` in a file with commas has to be in quotes. Without them it becomes two cells, and the line is reported as having more cells than there are columns.
