//! Native content shares the user's connection; publication and favorite migration are atomic.
use crate::{Item, Query, user::UserIndex};
use deckard_ni_content::{Availability, DiscoveryReport, Installation, select_installations};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

pub(crate) fn initialize(db: &Connection) -> Result<(), String> {
    // Let SQLite wait for an in-flight catalog writer before reading the schema.
    db.execute_batch("BEGIN IMMEDIATE;
 CREATE TABLE IF NOT EXISTS native_schema(version INTEGER NOT NULL);
 INSERT INTO native_schema SELECT 1 WHERE NOT EXISTS(SELECT 1 FROM native_schema);
 CREATE TABLE IF NOT EXISTS native_products(product TEXT PRIMARY KEY,name TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS native_installations(id TEXT PRIMARY KEY,product TEXT NOT NULL,source TEXT NOT NULL,root TEXT,version TEXT,available INTEGER NOT NULL);
 CREATE TABLE IF NOT EXISTS native_items(key TEXT PRIMARY KEY,product TEXT NOT NULL,path TEXT NOT NULL,fingerprint TEXT NOT NULL,item TEXT NOT NULL);
 CREATE TEMP TABLE IF NOT EXISTS native_staging(key TEXT PRIMARY KEY,product TEXT NOT NULL,path TEXT NOT NULL,fingerprint TEXT NOT NULL,item TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS native_selection(product TEXT PRIMARY KEY,installation TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS native_scan_status(product TEXT PRIMARY KEY,status TEXT NOT NULL,count INTEGER NOT NULL);
 CREATE TABLE IF NOT EXISTS scan_manifest(id INTEGER PRIMARY KEY CHECK (id=1),revision INTEGER NOT NULL,payload BLOB NOT NULL);
 CREATE TABLE IF NOT EXISTS native_migrations(key TEXT PRIMARY KEY);
 CREATE INDEX IF NOT EXISTS native_items_product ON native_items(product);
 CREATE INDEX IF NOT EXISTS native_items_kind ON native_items(json_extract(item,'$.kind'),product);
 COMMIT;").map_err(|e|{let _=db.execute_batch("ROLLBACK");e.to_string()})
}
pub(crate) fn catalog(db: &Connection, report: &DiscoveryReport) -> Result<(Vec<Installation>, i64), String> {
    let chosen = select_installations(report);
    let active_ids = serde_json::to_string(&chosen.iter().map(|install| &install.id).collect::<Vec<_>>()).map_err(|e| e.to_string())?;
    let tx = rusqlite::Transaction::new_unchecked(db, rusqlite::TransactionBehavior::Immediate).map_err(|e| e.to_string())?;
    let retire: Vec<String> = {
        let mut st = tx.prepare("SELECT DISTINCT source FROM native_installations").map_err(|e| e.to_string())?;
        st.query_map([], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())?.collect::<Result<_, _>>().map_err(|e| e.to_string())?
    };
    for source in
        retire.iter().filter(|s| report.sources.as_ref().is_some_and(|scope| !scope.contains(s))).chain(report.complete_sources.iter())
    {
        tx.execute(
            "DELETE FROM native_selection WHERE installation IN (
                 SELECT id FROM native_installations WHERE source=?1 AND id NOT IN (SELECT value FROM json_each(?2))
             )",
            params![source, active_ids],
        )
        .map_err(|e| e.to_string())?;
        tx.execute(
            "UPDATE native_installations SET available=0
             WHERE source=?1 AND available<>0 AND id NOT IN (SELECT value FROM json_each(?2))",
            params![source, active_ids],
        )
        .map_err(|e| e.to_string())?;
    }
    // A product has one selected installation. Unselected copies are still in the diagnostic report.
    for i in &chosen {
        tx.execute(
            "INSERT INTO native_products VALUES(?1,?2) ON CONFLICT(product) DO UPDATE SET name=excluded.name
             WHERE name IS NOT excluded.name",
            params![i.product_id, i.name],
        )
        .map_err(|e| e.to_string())?;
        tx.execute("UPDATE native_installations SET available=0 WHERE product=?1 AND id<>?2 AND available<>0", params![i.product_id, i.id])
            .map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO native_selection VALUES(?1,?2) ON CONFLICT(product) DO UPDATE SET installation=excluded.installation
             WHERE installation IS NOT excluded.installation",
            params![i.product_id, i.id],
        )
        .map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO native_installations VALUES(?1,?2,?3,?4,?5,?6)
             ON CONFLICT(id) DO UPDATE SET product=excluded.product,source=excluded.source,
                root=excluded.root,version=excluded.version,available=excluded.available
             WHERE product IS NOT excluded.product OR source IS NOT excluded.source OR root IS NOT excluded.root
                OR version IS NOT excluded.version OR available IS NOT excluded.available",
            params![
                i.id,
                i.product_id,
                i.source,
                i.root.as_ref().map(|p| p.to_string_lossy()),
                i.version,
                i.availability == Availability::Available
            ],
        )
        .map_err(|e| e.to_string())?;
    }
    tx.execute("DELETE FROM native_staging", []).map_err(|e| e.to_string())?;
    let revision = crate::browser_index_store::scan_revision(&tx).map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok((chosen, revision))
}
// Includes retired Product labels (still used to disambiguate equal titles)
// and the selected roots that control native/manual/Maschine ownership.
#[derive(PartialEq, Eq)]
pub(crate) struct BrowserInstallation {
    product: String,
    name: String,
    selected: Option<String>,
    root: Option<String>,
    available: Option<bool>,
}

pub(crate) fn browser_installations(db: &Connection) -> Result<Vec<BrowserInstallation>, String> {
    let mut statement = db
        .prepare(
            "SELECT p.product,p.name,i.id,i.root,i.available FROM native_products p
         LEFT JOIN native_selection s ON s.product=p.product LEFT JOIN native_installations i ON i.id=s.installation ORDER BY p.product",
        )
        .map_err(|e| e.to_string())?;
    statement
        .query_map([], |r| {
            Ok(BrowserInstallation { product: r.get(0)?, name: r.get(1)?, selected: r.get(2)?, root: r.get(3)?, available: r.get(4)? })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())
}

pub(crate) fn scan_status(db: &Connection) -> Result<BTreeMap<String, String>, String> {
    let mut statement = db
        .prepare(
            "SELECT i.id, status.status FROM native_scan_status status
         JOIN native_selection s ON s.product=status.product
         JOIN native_installations i ON i.id=s.installation WHERE i.available=1",
        )
        .map_err(|e| e.to_string())?;
    statement.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(|e| e.to_string())?.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

/// A provider on an unplugged disk may have no registrations to report on startup.
/// Check the last selected roots before a reader can serve the persisted catalog.
pub(crate) fn hide_offline_roots(db: &Connection) -> Result<(), String> {
    for installation in browser_installations(db)? {
        let (Some(true), Some(id), Some(root)) = (installation.available, installation.selected, installation.root) else { continue };
        if std::fs::read_dir(&root).is_err() {
            db.execute("UPDATE native_installations SET available=0 WHERE id=?1 AND root=?2 AND available=1", params![id, root])
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

pub(crate) fn key(product: &str, relative: &str) -> String {
    format!("ni:{}:{}{}:{}", product.len(), product, relative.len(), relative)
}

pub(crate) fn key_owner(key: &str) -> Option<&str> {
    let (length, rest) = key.strip_prefix("ni:")?.split_once(':')?;
    rest.get(..length.parse::<usize>().ok()?)
}
pub(crate) fn cached(db: &Connection, key: &str, fingerprint: &str) -> Result<Option<Item>, String> {
    let value: Option<String> = db
        .query_row("SELECT item FROM native_items WHERE key=?1 AND fingerprint=?2", params![key, fingerprint], |r| r.get(0))
        .optional()
        .map_err(|e| e.to_string())?;
    value.map(|v| serde_json::from_str(&v).map_err(|e| e.to_string())).transpose()
}
/// Copy unchanged snapshots directly to staging. The bare container key used by
/// the old scanner falls outside this range.
pub(crate) fn stage_cached_ensemble(
    db: &Connection,
    product: &str,
    path: &std::path::Path,
    key: &str,
    fingerprint: &str,
) -> Result<bool, String> {
    db.execute(
        "INSERT INTO native_staging SELECT * FROM native_items WHERE key>=?1 AND key<?2 AND product=?3 AND path=?4 AND fingerprint=?5",
        params![format!("{key}#"), format!("{key}$"), product, path.to_string_lossy(), fingerprint],
    )
    .map(|n| n > 0)
    .map_err(|e| e.to_string())
}
pub(crate) fn stage(db: &Connection, product: &str, fingerprint: &str, item: &Item) -> Result<(), String> {
    let json = serde_json::to_string(item).map_err(|e| e.to_string())?;
    db.execute(
        "INSERT OR REPLACE INTO native_staging VALUES(?1,?2,?3,?4,?5)",
        params![item.native_key, product, item.path.to_string_lossy(), fingerprint, json],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}
/// Keep what was indexed at or under `unread`, which this scan couldn't look at: publishing
/// drops every row that isn't staged.
pub(crate) fn stage_unread(db: &Connection, product: &str, unread: &[std::path::PathBuf]) -> Result<(), String> {
    if unread.is_empty() {
        return Ok(());
    }
    let mut statement = db
        .prepare("SELECT key,path FROM native_items n WHERE product=?1 AND NOT EXISTS(SELECT 1 FROM native_staging s WHERE s.key=n.key)")
        .map_err(|e| e.to_string())?;
    let rows = statement
        .query_map([product], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    for (key, _) in rows.iter().filter(|(_, path)| unread.iter().any(|u| std::path::Path::new(path).starts_with(u))) {
        db.execute("INSERT INTO native_staging SELECT * FROM native_items WHERE key=?1", [key]).map_err(|e| e.to_string())?;
    }
    Ok(())
}
pub(crate) fn publish(db: &Connection, product: &str) -> Result<(bool, bool), String> {
    let changed = |sql| db.query_row(sql, [product], |r| r.get::<_, bool>(0)).map_err(|e| e.to_string());
    let removed = changed(
        "SELECT EXISTS(SELECT 1 FROM native_items n WHERE n.product=?1 AND NOT EXISTS
                           (SELECT 1 FROM native_staging s WHERE s.key=n.key))",
    )?;
    let added = changed(
        "SELECT EXISTS(SELECT 1 FROM native_staging s WHERE s.product=?1 AND NOT EXISTS
                         (SELECT 1 FROM native_items n WHERE n.key=s.key))",
    )?;
    let replaced = changed(
        "SELECT EXISTS(SELECT 1 FROM native_staging s JOIN native_items n ON n.key=s.key
                            WHERE s.product=?1 AND n.item<>s.item)",
    )?;
    let displaced = changed(
        "SELECT EXISTS(SELECT 1 FROM native_staging s JOIN native_items n ON n.key=s.key
                     WHERE s.product=?1 AND (n.product IS NOT s.product OR n.path IS NOT s.path
                        OR json_extract(n.item,'$.kind') IS NOT json_extract(s.item,'$.kind')))",
    )?;
    db.execute_batch("SAVEPOINT native_publish").map_err(|e| e.to_string())?;
    let tx = db;
    let before = db.total_changes();
    migrate_aliases(tx, product)?;
    for table in ["favorites", "not_favorites"] {
        tx.execute(&format!("INSERT OR IGNORE INTO {table}(path) SELECT s.key FROM native_staging s JOIN {table} f ON f.path=CASE WHEN json_extract(s.item,'$.reaktor_snapshot') IS NULL THEN s.path ELSE s.path||'#'||json_extract(s.item,'$.uuid') END WHERE s.product=?1 AND NOT EXISTS(SELECT 1 FROM native_migrations m WHERE m.key=s.key)"),[product]).map_err(|e|e.to_string())?;
    }
    let migrated_favorites_or_aliases = db.total_changes() != before;
    tx.execute("INSERT OR IGNORE INTO native_migrations SELECT key FROM native_staging WHERE product=?1", [product])
        .map_err(|e| e.to_string())?;
    let removed_manual = tx
        .execute("DELETE FROM items WHERE user=0 AND path IN (SELECT path FROM native_staging WHERE product=?1)", [product])
        .map_err(|e| e.to_string())?;
    let revoked = removed || displaced || removed_manual > 0 || migrated_favorites_or_aliases;
    tx.execute(
        "DELETE FROM native_items WHERE product=?1 AND NOT EXISTS (SELECT 1 FROM native_staging s WHERE s.key=native_items.key)",
        [product],
    )
    .map_err(|e| e.to_string())?;
    tx.execute(
        "INSERT INTO native_items SELECT * FROM native_staging WHERE product=?1
         ON CONFLICT(key) DO UPDATE SET product=excluded.product,path=excluded.path,fingerprint=excluded.fingerprint,item=excluded.item
         WHERE product IS NOT excluded.product OR path IS NOT excluded.path
            OR fingerprint IS NOT excluded.fingerprint OR item IS NOT excluded.item",
        [product],
    )
    .map_err(|e| e.to_string())?;
    tx.execute("DELETE FROM native_staging WHERE product=?1", [product]).map_err(|e| e.to_string())?;
    tx.execute_batch("RELEASE native_publish").map_err(|e| e.to_string())?;
    Ok((added || replaced || revoked, revoked))
}
pub(crate) fn items(own: &UserIndex, q: &crate::Query) -> Result<Vec<Item>, String> {
    if q.user {
        return Ok(vec![]);
    }
    let mut st = own
        .db
        .prepare(
            "SELECT n.item FROM native_items n
         WHERE json_extract(n.item,'$.kind')=?1 AND (?2 IS NULL OR json_extract(n.item,'$.product')=?2 COLLATE NOCASE)
         AND EXISTS(SELECT 1 FROM native_selection s JOIN native_installations i ON i.id=s.installation
                    WHERE s.product=n.product AND i.available=1)",
        )
        .map_err(|e| e.to_string())?;
    let rows = st.query_map(params![format!("{:?}", q.kind), q.product], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())?;
    rows.map(|r| r.map_err(|e| e.to_string()).and_then(|v| serde_json::from_str(&v).map_err(|e| e.to_string()))).collect()
}

/// Indexed rows needed to merge sources and count Products, without loading tags.
pub(crate) fn browser_headers(own: &UserIndex, q: &Query) -> Result<Vec<Item>, String> {
    if q.user {
        return Ok(vec![]);
    }
    let mut statement = own
        .db
        .prepare(
            "SELECT n.key, n.path, json_extract(n.item,'$.product'), json_extract(n.item,'$.bank[0]'),
                json_extract(n.item,'$.vendor'), json_extract(n.item,'$.uuid'), json_extract(n.item,'$.favorite')
         FROM native_items n
         WHERE json_extract(n.item,'$.kind')=?1
         AND EXISTS(SELECT 1 FROM native_selection s JOIN native_installations i ON i.id=s.installation
                    WHERE s.product=n.product AND i.available=1)",
        )
        .map_err(|error| error.to_string())?;
    statement
        .query_map([format!("{:?}", q.kind)], |row| {
            Ok(Item {
                native_key: Some(row.get(0)?),
                path: row.get::<_, String>(1)?.into(),
                product: row.get(2)?,
                bank: row.get::<_, Option<String>>(3)?.into_iter().collect(),
                vendor: row.get::<_, Option<String>>(4)?.unwrap_or_default(),
                uuid: row.get(5)?,
                favorite: row.get::<_, Option<bool>>(6)?.unwrap_or_default(),
                kind: q.kind,
                ..Default::default()
            })
        })
        .map_err(|error| error.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|error| error.to_string())
}

// CROSS JOIN makes SQLite drive the lookup from the selected keys. A freely
// reordered join can walk the entire JSON key list again for each catalog row.
pub(crate) const BROWSER_DETAILS_SQL: &str =
    "SELECT n.key,n.item FROM json_each(?2) selected CROSS JOIN native_items n ON n.key=selected.value
 WHERE json_extract(n.item,'$.kind')=?1
 AND EXISTS(SELECT 1 FROM native_selection s JOIN native_installations i ON i.id=s.installation
            WHERE s.product=n.product AND i.available=1)";

/// A Browser Product can span several installation products. The merged keys
/// identify the exact, kind-scoped native rows to decode.
pub(crate) fn browser_details(own: &UserIndex, q: &Query, keys: &[&str]) -> Result<HashMap<String, Item>, String> {
    if keys.is_empty() {
        return Ok(HashMap::new());
    }
    let keys = serde_json::to_string(keys).map_err(|error| error.to_string())?;
    let mut statement = own.db.prepare(BROWSER_DETAILS_SQL).map_err(|error| error.to_string())?;
    let rows = statement
        .query_map(params![format!("{:?}", q.kind), keys], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
        .map_err(|error| error.to_string())?;
    Ok(rows.flatten().filter_map(|(key, item)| serde_json::from_str(&item).ok().map(|item| (key, item))).collect())
}

pub(crate) fn browser_owners(db: &Connection) -> BTreeMap<String, String> {
    let Ok(mut statement) = db.prepare("SELECT product,name FROM native_products") else { return BTreeMap::new() };
    statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?))).map(|rows| rows.flatten().collect()).unwrap_or_default()
}

pub(crate) fn browser_vendors(db: &Connection) -> Vec<(String, String, String)> {
    let Ok(mut statement) = db.prepare(
        "SELECT DISTINCT n.product, json_extract(n.item,'$.product'), json_extract(n.item,'$.vendor')
         FROM native_items n JOIN native_selection s ON s.product=n.product JOIN native_installations i ON i.id=s.installation
         WHERE i.available=1 AND json_extract(n.item,'$.product') IS NOT NULL AND coalesce(json_extract(n.item,'$.vendor'), '')<>''",
    ) else {
        return Vec::new();
    };
    statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?))).map(|rows| rows.flatten().collect()).unwrap_or_default()
}

/// File keys outside the SQL product filter, used only to deduplicate optional
/// Maschine rows. The item metadata itself stays in the index.
pub(crate) fn other_product_paths(own: &UserIndex, q: &crate::Query) -> Result<Vec<(std::path::PathBuf, Option<String>)>, String> {
    let mut st = own
        .db
        .prepare(
            "SELECT n.path, json_extract(n.item,'$.uuid') FROM native_items n
             WHERE json_extract(n.item,'$.kind')=?1 AND json_extract(n.item,'$.product') IS NOT ?2 COLLATE NOCASE
             AND EXISTS(SELECT 1 FROM native_selection s JOIN native_installations i ON i.id=s.installation
                        WHERE s.product=n.product AND i.available=1)",
        )
        .map_err(|e| e.to_string())?;
    st.query_map(params![format!("{:?}", q.kind), q.product], |r| Ok((r.get::<_, String>(0)?.into(), r.get(1)?)))
        .map_err(|e| e.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())
}

pub(crate) fn owned_roots(db: &Connection) -> Vec<std::path::PathBuf> {
    let Ok(mut st) =
        db.prepare("SELECT i.root FROM native_selection s JOIN native_installations i ON i.id=s.installation WHERE i.root IS NOT NULL")
    else {
        return vec![];
    };
    st.query_map([], |r| r.get::<_, String>(0)).map(|r| r.flatten().map(Into::into).collect()).unwrap_or_default()
}

pub(crate) fn products(own: &UserIndex, q: &crate::Query) -> Result<Vec<String>, String> {
    if q.user {
        return Ok(vec![]);
    }
    let mut st = own
        .db
        .prepare(
            "SELECT DISTINCT json_extract(n.item,'$.product'), CASE WHEN ?2 THEN json_extract(n.item,'$.vendor') END FROM native_items n
         WHERE json_extract(n.item,'$.product') IS NOT NULL AND json_extract(n.item,'$.kind')=?1
         AND NOT EXISTS(SELECT 1 FROM items u WHERE u.path=n.path AND u.user=1)
         AND EXISTS(SELECT 1 FROM native_selection s JOIN native_installations i ON i.id=s.installation
                    WHERE s.product=n.product AND i.available=1)",
        )
        .map_err(|e| e.to_string())?;
    let mut products = std::collections::BTreeSet::new();
    let mut rows = st.query(params![format!("{:?}", q.kind), q.vendor.is_some()]).map_err(|e| e.to_string())?;
    while let Some(row) = rows.next().map_err(|e| e.to_string())? {
        let vendor: Option<String> = row.get(1).map_err(|e| e.to_string())?;
        if q.admits_vendor(vendor.as_deref().unwrap_or_default()) {
            products.insert(row.get::<_, String>(0).map_err(|e| e.to_string())?);
        }
    }
    Ok(products.into_iter().collect())
}

/// Legacy manual paths may be symlink aliases of the registered path. Migrate
/// these once by physical file, then remove only their factory ownership rows.
fn migrate_aliases(db: &Connection, product: &str) -> Result<(), String> {
    struct LegacyPath {
        path: String,
        factory: bool,
        favorite: bool,
        suppressed: bool,
    }

    #[derive(Default)]
    struct LegacyGroup {
        unresolved: Vec<LegacyPath>,
        targets: Option<HashMap<PathBuf, Vec<LegacyPath>>>,
    }

    // Sample fresh file metadata at each publication. A stale canonical
    // path could transfer a favorite to the wrong product or miss the
    // one opportunity to transfer it to the right product.
    let mut legacy = HashMap::<_, LegacyGroup>::new();
    let mut st = db
        .prepare(
            "SELECT path, MAX(kind=0), MAX(kind=1), MAX(kind=2)
             FROM (SELECT path,0 AS kind FROM items WHERE user=0
                   UNION ALL SELECT path,1 FROM favorites
                   UNION ALL SELECT path,2 FROM not_favorites)
             GROUP BY path",
        )
        .map_err(|e| e.to_string())?;
    let rows = st
        .query_map([], |r| Ok(LegacyPath { path: r.get(0)?, factory: r.get(1)?, favorite: r.get(2)?, suppressed: r.get(3)? }))
        .map_err(|e| e.to_string())?;
    for row in rows {
        let old = row.map_err(|e| e.to_string())?;
        if let Ok(meta) = std::fs::metadata(&old.path) {
            legacy.entry(file_group(&meta)).or_default().unresolved.push(old);
        }
    }
    if legacy.is_empty() {
        return Ok(());
    }
    let mut st = db
        .prepare("SELECT key,path,json_extract(s.item,'$.reaktor_snapshot') IS NULL AND NOT EXISTS(SELECT 1 FROM native_migrations m WHERE m.key=s.key) FROM native_staging s WHERE product=?1")
        .map_err(|e| e.to_string())?;
    let rows = st
        .query_map([product], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, bool>(2)?)))
        .map_err(|e| e.to_string())?;
    for row in rows {
        let (key, path, new) = row.map_err(|e| e.to_string())?;
        let path = Path::new(&path);
        let Ok(meta) = path.metadata() else { continue };
        let Some(group) = legacy.get_mut(&file_group(&meta)) else { continue };
        // Metadata only rules out unrelated files. Hard links (and,
        // on non-Unix, equal sizes) still require an exact path match.
        let targets = group.targets.get_or_insert_with(|| {
            let mut targets = HashMap::<_, Vec<_>>::new();
            for old in group.unresolved.drain(..) {
                let alias = Path::new(&old.path);
                if let Ok(real) = alias.canonicalize()
                    && real != alias
                {
                    targets.entry(real).or_default().push(old);
                }
            }
            targets
        });
        if targets.is_empty() {
            continue;
        }
        let Ok(real) = path.canonicalize() else { continue };
        let Some(aliases) = targets.get(&real) else { continue };
        for old in aliases {
            if old.factory {
                db.execute("DELETE FROM items WHERE path=?1 AND user=0", [&old.path]).map_err(|e| e.to_string())?;
            }
            if new && old.favorite {
                db.execute("INSERT OR IGNORE INTO favorites VALUES(?1)", [&key]).map_err(|e| e.to_string())?;
            }
            if new && old.suppressed {
                db.execute("INSERT OR IGNORE INTO not_favorites VALUES(?1)", [&key]).map_err(|e| e.to_string())?;
            }
        }
    }
    Ok(())
}

#[cfg(unix)]
fn file_group(meta: &std::fs::Metadata) -> (u64, u64) {
    use std::os::unix::fs::MetadataExt;
    (meta.dev(), meta.ino())
}

#[cfg(not(unix))]
fn file_group(meta: &std::fs::Metadata) -> u64 {
    meta.len()
}

pub(crate) fn unavailable_roots(db: &Connection) -> Vec<std::path::PathBuf> {
    let Ok(mut st)=db.prepare("SELECT i.root FROM native_selection s JOIN native_installations i ON i.id=s.installation WHERE i.root IS NOT NULL AND i.available=0") else{return vec![]};
    st.query_map([], |r| r.get::<_, String>(0)).map(|r| r.flatten().map(Into::into).collect()).unwrap_or_default()
}
