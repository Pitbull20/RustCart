//! Uploaded files. The type is decided by the content, never by the name or the browser's word.

use crate::access::{Permission, Scope, Who};
use crate::error::{AppError, Result};
use crate::exec::{App, Command, Ctx, Query, ReadCtx};
use bytes::Bytes;
use jiff::SignedDuration;
use rc_db::Time;
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub const MAX_BYTES: usize = 32 << 20;
/// SVG and HTML are absent on purpose: they carry scripts.
const ALLOWED: &[(&str, &str)] = &[
    ("image/jpeg", "image"),
    ("image/png", "image"),
    ("image/webp", "image"),
    ("image/gif", "image"),
    ("image/avif", "image"),
    ("video/mp4", "video"),
    ("video/webm", "video"),
    ("application/pdf", "file"),
    ("application/zip", "file"),
];

#[derive(Serialize, utoipa::ToSchema)]
pub struct MediaView {
    pub id: Uuid,
    pub kind: String,
    pub visibility: String,
    pub mime: String,
    pub bytes: i64,
    /// In pixels, for pictures.
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub original_name: String,
    pub created_at: Time,
}

pub struct ListMedia {
    pub before: Option<Uuid>,
    pub limit: i64,
}
impl Query for ListMedia {
    type Output = Vec<MediaView>;
    const PERMISSION: Permission = Permission::MediaRead;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<Vec<MediaView>> {
        Ok(sqlx::query_as!(
            MediaView,
            "select id, kind, visibility, mime, bytes, width, height, original_name, created_at from media
             where $1::uuid is null or id < $1 order by id desc limit $2",
            self.before,
            self.limit.clamp(1, 200)
        )
        .fetch_all(ctx.db)
        .await?)
    }
}

/// Stores the file first and the row second: a crash in between leaves an orphan file, never a row without a file.
pub async fn upload(app: &App, who: &Who, name: &str, private: bool, data: Bytes) -> Result<Uuid> {
    app.authorize(who, Permission::MediaWrite, Scope::All, false).await?;
    if data.len() > MAX_BYTES {
        return Err(AppError::invalid("too_large", "file", format!("up to {} MB", MAX_BYTES >> 20)));
    }
    let mime = infer::get(&data).map(|t| t.mime_type()).unwrap_or_default();
    let (mime, kind) =
        *ALLOWED.iter().find(|a| a.0 == mime).ok_or(AppError::invalid("bad_type", "file", "this type of file is not accepted"))?;
    let id = Uuid::now_v7();
    // The last characters of UUIDv7 are random, so folders fill evenly.
    let text = id.simple().to_string();
    let key = format!("media/{}/{text}", &text[30..]);
    let row = Record {
        id,
        kind,
        mime,
        key: key.clone(),
        private,
        bytes: data.len() as i64,
        size: (kind == "image").then(|| crate::thumbnail::size(&data)).flatten(),
        sha256: Sha256::digest(&data).into(),
        name: clean_name(name),
    };
    app.files.put(&key, data).await?;
    if let Err(e) = app.execute(who, &row).await {
        let _ = app.files.delete(&key).await;
        return Err(e);
    }
    Ok(id)
}
fn clean_name(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = base.chars().filter(|c| !c.is_control()).take(200).collect();
    if clean.trim().is_empty() { "file".into() } else { clean }
}
struct Record {
    id: Uuid,
    kind: &'static str,
    mime: &'static str,
    key: String,
    private: bool,
    bytes: i64,
    size: Option<(u32, u32)>,
    sha256: [u8; 32],
    name: String,
}
impl Command for Record {
    type Output = ();
    const NAME: &'static str = "media.upload";
    const PERMISSION: Permission = Permission::MediaWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        sqlx::query!(
            "insert into media (id, kind, visibility, storage_key, sha256, mime, bytes, original_name, width, height) values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
            self.id,
            self.kind,
            if self.private { "private" } else { "public" },
            self.key,
            &self.sha256[..],
            self.mime,
            self.bytes,
            self.name,
            self.size.map(|s| s.0 as i32),
            self.size.map(|s| s.1 as i32)
        )
        .execute(&mut *ctx.db)
        .await?;
        ctx.audit(Self::NAME, Some(("media", self.id.to_string())), Some(json!({ "name": self.name, "bytes": self.bytes }))).await
    }
}

pub struct DeleteMedia {
    pub id: Uuid,
}
impl Command for DeleteMedia {
    type Output = ();
    const NAME: &'static str = "media.delete";
    const PERMISSION: Permission = Permission::MediaWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let gone = sqlx::query!("delete from media where id = $1 returning storage_key, original_name", self.id)
            .fetch_optional(&mut *ctx.db)
            .await
            .map_err(crate::catalog::in_use(
                "media_in_use",
                "a product, a category, a brand, an option or a block on a page shows this file",
            ))?
            .ok_or(AppError::NotFound("file"))?;
        // The file goes a day later, so that a backup running right now still finds it.
        let mut job = crate::queue::NewJob::new("core.delete_file", json!({ "key": gone.storage_key }));
        job.delay = SignedDuration::from_hours(24);
        ctx.enqueue(job).await?;
        ctx.audit(Self::NAME, Some(("media", self.id.to_string())), Some(json!({ "name": gone.original_name }))).await
    }
}

pub struct MediaFile {
    pub key: String,
    pub mime: String,
    pub name: String,
}
/// Finds a file to serve. A private one needs a signature made by [`sign`].
pub async fn locate(app: &App, id: Uuid, signature: Option<(i64, &str)>) -> Result<MediaFile> {
    let m = sqlx::query!("select storage_key, mime, original_name, visibility from media where id = $1", id)
        .fetch_optional(&app.db)
        .await?
        .ok_or(AppError::NotFound("file"))?;
    if m.visibility != "public" {
        let ok = signature.is_some_and(|(until, sig)| {
            until > app.now().unix() && hex::decode(sig).is_ok_and(|s| app.keys.verify("media-link", &format!("{id}|{until}"), &s))
        });
        if !ok {
            return Err(AppError::NotFound("file"));
        }
    }
    Ok(MediaFile { key: m.storage_key, mime: m.mime, name: m.original_name })
}
/// Expiry and signature for a temporary link to a file that exists.
pub async fn link(app: &App, who: &Who, id: Uuid, valid: SignedDuration) -> Result<(i64, String)> {
    app.authorize(who, Permission::MediaRead, Scope::All, false).await?;
    let there = sqlx::query_scalar!("select exists (select from media where id = $1) as \"e!\"", id).fetch_one(&app.db).await?;
    if there { Ok(sign(app, id, valid)) } else { Err(AppError::NotFound("file")) }
}
pub fn sign(app: &App, id: Uuid, valid: SignedDuration) -> (i64, String) {
    let until = (app.now() + valid).unix();
    (until, hex::encode(app.keys.sign("media-link", &format!("{id}|{until}"))))
}
