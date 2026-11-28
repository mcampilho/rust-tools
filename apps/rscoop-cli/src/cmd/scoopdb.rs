//! Scoop's SQLite cache (`scoop.db`, on with `use_sqlite_cache`) kept up to
//! date by the commands done here, as Scoop's own keep it: `update` (the
//! manifests the pull added, changed or removed), `bucket add` and
//! `bucket rm`. The rows are made by `rt_scoop::db`.

use super::Ctx;
use rt_scoop::db;
use std::path::PathBuf;

/// Is the cache on?
pub fn on(ctx: &Ctx) -> bool {
    ctx.scoop.enabled("use_sqlite_cache")
}

/// `info 'Updating cache...'`, then `Set-ScoopDB -Path` with `files` and
/// `Remove-ScoopDBItem` with `removed` (app, or the whole bucket, and bucket).
pub fn update(ctx: &mut Ctx, files: &[PathBuf], removed: &[(Option<String>, String)]) {
    let line = ctx.t.get("db.updating").to_string();
    ctx.say(line);
    let arch = ctx.arch();
    let result = db::set(&ctx.scoop, files, arch).and_then(|_| db::remove(&ctx.scoop, removed));
    if let Err(why) = result {
        ctx.warn("db.failed", &[("why", &why)]);
    }
}
