//! Pages that have nothing of their own but the menu. What stands on the first one is said by its blocks.

use super::{Tree, Visit};
use crate::error::Result;
use crate::exec::App;

pub async fn menu(app: &App, v: &Visit) -> Result<Tree> {
    Tree::load(&mut *app.db.acquire().await?, v, &[]).await
}
