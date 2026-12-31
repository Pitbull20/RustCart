//! All pages of a store for search engines, in parts: a hundred thousand products do not go into one file.

use super::Visit;
use crate::error::Result;
use crate::exec::App;
use rc_db::Time;
use uuid::Uuid;

/// One file. It is named after the last thing of the previous one, so it does not move when something is added.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SitemapPart {
    Categories,
    Products { after: Option<Uuid> },
}
pub struct SitemapEntry {
    pub url: String,
    pub changed: Option<Time>,
}
const PER_PART: i64 = 2000;

pub async fn sitemap(app: &App, v: &Visit) -> Result<Vec<SitemapPart>> {
    let ends = sqlx::query_scalar!(
        "select id from (select p.id, row_number() over (order by p.id) as n, count(*) over () as total from product p
                         join product_store s on s.product_id = p.id and s.store_id = $1
                         where p.status = 'active' and s.available_from <= $2 and (s.available_until is null or s.available_until > $2)) x
         where n % $3 = 0 and n < total order by n",
        v.front.id,
        v.now,
        PER_PART
    )
    .fetch_all(&app.db)
    .await?;
    let products = std::iter::once(None).chain(ends.into_iter().map(Some)).map(|after| SitemapPart::Products { after });
    Ok(std::iter::once(SitemapPart::Categories).chain(products).collect())
}

/// Every page in every language that it has a text in.
pub async fn sitemap_part(app: &App, v: &Visit, part: SitemapPart) -> Result<Vec<SitemapEntry>> {
    let spoken: Vec<String> = v.front.languages.iter().map(|l| l.locale.clone()).collect();
    let mut all: Vec<SitemapEntry> = Vec::new();
    match part {
        SitemapPart::Categories => {
            all.extend(spoken.iter().map(|l| SitemapEntry { url: v.link_in(l, ""), changed: None }));
            let rows = sqlx::query!(
                "select a.locale as \"locale: String\", a.path from category_on_show c join url_canonical a on a.entity_id = c.id and a.store_id = c.store_id
                 where c.store_id = $1 and a.locale::text = any($2) order by c.id, a.locale",
                v.front.id,
                &spoken
            );
            let rows = rows.fetch_all(&app.db).await?;
            all.extend(rows.into_iter().map(|r| SitemapEntry { url: v.link_in(&r.locale, &r.path), changed: None }));
        }
        SitemapPart::Products { after } => {
            let rows = sqlx::query!(
                "select a.locale as \"locale: String\", a.path, p.updated_at
                 from (select p.id, p.updated_at from product p join product_store s on s.product_id = p.id and s.store_id = $1
                       where p.status = 'active' and s.available_from <= $2 and (s.available_until is null or s.available_until > $2)
                         and ($3::uuid is null or p.id > $3) order by p.id limit $4) p
                 join url_canonical a on a.entity_id = p.id and a.store_id = $1 where a.locale::text = any($5) order by p.id, a.locale",
                v.front.id,
                v.now,
                after,
                PER_PART,
                &spoken
            );
            let rows = rows.fetch_all(&app.db).await?;
            all.extend(rows.into_iter().map(|r| SitemapEntry { url: v.link_in(&r.locale, &r.path), changed: Some(r.updated_at) }));
        }
    }
    Ok(all)
}
