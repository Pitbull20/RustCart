//! What a visitor sees. These are plain reads: nobody has to sign in, and every query itself shows only what is
//! on sale in this store now. The number of queries of a page does not depend on how much there is on it.

mod basket;
mod blocks;
mod brand;
mod card;
mod cart;
mod category;
pub(crate) mod checkout;
mod compare;
mod filter;
mod home;
mod links;
mod listing;
mod look;
mod price;
mod product;
mod results;
mod shelf;
mod sitemap;
mod stock;
mod text_page;
mod tree;
mod visit;

pub use basket::{ChargeLine, Discount, Hint, Sums, TaxLine};
pub use blocks::{BlockShown, BlockView, Blocks, SlideShown, blocks};
pub use brand::{BrandPage, BrandTile, BrandsPage, Letter, PATH as BRANDS, brand, brands};
pub use card::{Card, Picture};
pub use cart::{Amount, CartLine, CartPage, OptionLine, PATH as CART, Trouble, cart};
pub use category::{CategoryPage, category};
pub use checkout::{Asks, Checkout, CheckoutPage, Form, Offer, PATH as CHECKOUT, SaveForm, Terms, checkout, typed_before};
pub use compare::{ComparePage, Compared, MOST as MOST_COMPARED, PATH as COMPARE, Row, compare};
pub use filter::{FilterGroup, FilterRange, FilterValue, Filters, Picked, Wanted, plain_number};
pub use home::menu;
pub use links::MenuLink;
pub use look::{Looks, StoreLook};
pub use price::{Price, PriceTag};
pub use product::{
    AttributeLine, AttributeText, Availability, BrandLink, Buy, Choice, ChoiceValue, Chosen, Found, ProductPage, Tag, product,
};
pub use results::{PATH as SEARCH, ResultsPage, Suggested, results, suggest};
pub use shelf::{Look, PER_PAGE, Paging, Shelf, SortBy};
pub use sitemap::{SitemapEntry, SitemapPart, sitemap, sitemap_part};
pub use stock::Stock;
pub use text_page::{TextPage, text_page};
pub use tree::{Crumb, MenuItem, Tile, Tree};
pub use visit::{Front, Language, Offered, Said, Visit, encode, find, front_of};

use crate::error::Result;
use crate::exec::App;
use uuid::Uuid;

/// Reads what is on sale into memory. Without this the first visitor would wait for it.
pub async fn warm(app: &App) -> Result<()> {
    app.stock.catch_up(&mut *app.db.acquire().await?).await
}

/// What an address leads to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Product(Uuid),
    Category(Uuid),
    Page(Uuid),
    Brand(Uuid),
}
/// `path` is without the prefix of the language, in lower case.
pub async fn resolve(app: &App, store: Uuid, path: &str) -> Result<Option<Target>> {
    let found = sqlx::query!("select entity_kind, entity_id from url_path where store_id = $1 and path = $2", store, path)
        .fetch_optional(&app.db)
        .await?;
    Ok(found.and_then(|f| match f.entity_kind.as_str() {
        crate::catalog::address::PRODUCT => Some(Target::Product(f.entity_id)),
        crate::catalog::address::CATEGORY => Some(Target::Category(f.entity_id)),
        crate::catalog::address::BRAND => Some(Target::Brand(f.entity_id)),
        crate::catalog::address::PAGE => Some(Target::Page(f.entity_id)),
        _ => None,
    }))
}
