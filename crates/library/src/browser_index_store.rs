//! Durable copies of merged Browser rows and their precomputed facet memberships.
use crate::{BrowserCatalog, BrowserContext, Kind, Library};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use std::path::Path;

const FORMAT: i64 = 2;
const VISIBILITY_POLICY: i64 = 2;
const MAX_SNAPSHOT_SIZE: usize = 256 * 1024 * 1024;
const CODEC: bincode::config::Configuration<
    bincode::config::LittleEndian,
    bincode::config::Varint,
    bincode::config::Limit<MAX_SNAPSHOT_SIZE>,
> = bincode::config::standard().with_limit::<MAX_SNAPSHOT_SIZE>();

pub(super) fn initialize(db: &Connection) -> Result<(), String> {
    let tx = Transaction::new_unchecked(db, TransactionBehavior::Immediate).map_err(|error| error.to_string())?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS browser_source_revision (
             id INTEGER PRIMARY KEY CHECK (id = 1),
             revision INTEGER NOT NULL
         );
         INSERT OR IGNORE INTO browser_source_revision VALUES (1, 0);
         CREATE TABLE IF NOT EXISTS scan_source_revision (
             id INTEGER PRIMARY KEY CHECK (id = 1),
             revision INTEGER NOT NULL
         );
         INSERT OR IGNORE INTO scan_source_revision VALUES (1, 0);
         CREATE TABLE IF NOT EXISTS browser_visibility_floor (
             id INTEGER PRIMARY KEY CHECK (id = 1),
             revision INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS browser_visibility_policy (
             id INTEGER PRIMARY KEY CHECK (id = 1),
             version INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS browser_pending_folders (
             source TEXT PRIMARY KEY,
             stamp TEXT NOT NULL,
             directories TEXT NOT NULL,
             revision INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS missing_manual_roots (
             path TEXT PRIMARY KEY NOT NULL CHECK (path <> '')
         );
         CREATE TABLE IF NOT EXISTS manual_root_visibility (
             path TEXT PRIMARY KEY NOT NULL CHECK (path <> ''),
             resolved TEXT,
             missing INTEGER NOT NULL,
             alias TEXT,
             absent TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS browser_ready_catalogs (
             kind TEXT NOT NULL,
             user INTEGER NOT NULL,
             format INTEGER NOT NULL,
             source_revision INTEGER NOT NULL,
             legacy_source TEXT NOT NULL,
             checksum INTEGER NOT NULL,
             payload BLOB NOT NULL,
             PRIMARY KEY (kind, user)
         );",
    )
    .map_err(|error| error.to_string())?;
    // Existing indexes have no history of which intervening commits removed rows.
    // Only the generation at the migration revision is known to be safe.
    let migrate = tx
        .execute("INSERT OR IGNORE INTO browser_visibility_floor SELECT id, revision FROM browser_source_revision", [])
        .map_err(|error| error.to_string())?
        > 0;
    let policy = tx
        .query_row("SELECT version FROM browser_visibility_policy WHERE id=1", [], |row| row.get::<_, i64>(0))
        .optional()
        .map_err(|error| error.to_string())?;
    if policy != Some(VISIBILITY_POLICY) {
        tx.execute_batch(
            "DROP TRIGGER IF EXISTS browser_revision_native_items_UPDATE;
             DROP TRIGGER IF EXISTS browser_native_item_replacement;",
        )
        .map_err(|error| error.to_string())?;
        tx.execute("INSERT OR REPLACE INTO browser_visibility_policy VALUES (1, ?1)", [VISIBILITY_POLICY])
            .map_err(|error| error.to_string())?;
    }
    for table in [
        "items",
        "item_vendors",
        "favorites",
        "not_favorites",
        "native_products",
        "native_installations",
        "native_selection",
        "native_items",
        "browser_pending_folders",
        "missing_manual_roots",
        "manual_root_visibility",
    ] {
        for operation in ["INSERT", "UPDATE", "DELETE"] {
            let trigger = format!("browser_revision_{table}_{operation}");
            if migrate {
                tx.execute_batch(&format!("DROP TRIGGER IF EXISTS {trigger}")).map_err(|error| error.to_string())?;
            }
            // Native publication inserts new keys after handling alias changes, manual
            // removals, and installation ownership. Those changes revoke independently.
            let floor = "UPDATE browser_visibility_floor SET revision=(SELECT revision FROM browser_source_revision WHERE id=1) WHERE id=1";
            let displaces = "OLD.key IS NOT NEW.key OR OLD.product IS NOT NEW.product OR OLD.path IS NOT NEW.path
                                OR json_extract(OLD.item,'$.kind') IS NOT json_extract(NEW.item,'$.kind')";
            let (condition, revoke) = match (table, operation) {
                ("native_items", "INSERT") => (String::new(), String::new()),
                // Removing a missing-root marker can only admit previously hidden rows.
                ("missing_manual_roots", "DELETE") => (String::new(), String::new()),
                ("manual_root_visibility", "INSERT") => ("WHEN NEW.missing OR NEW.absent <> '[]'".into(), format!("{floor};")),
                ("manual_root_visibility", "DELETE") => ("WHEN OLD.missing OR OLD.absent <> '[]'".into(), String::new()),
                ("manual_root_visibility", "UPDATE") => (
                    "WHEN OLD.missing IS NOT NEW.missing OR OLD.alias IS NOT NEW.alias OR OLD.absent IS NOT NEW.absent".into(),
                    format!("{floor} AND (NEW.missing OR NEW.absent <> '[]');"),
                ),
                ("native_items", "UPDATE") => {
                    (format!("WHEN {displaces} OR OLD.item IS NOT NEW.item"), format!("{floor} AND ({displaces});"))
                }
                _ => (String::new(), format!("{floor};")),
            };
            tx.execute_batch(&format!(
                "CREATE TRIGGER IF NOT EXISTS {trigger} AFTER {operation} ON {table} {condition}
                 BEGIN UPDATE browser_source_revision SET revision = revision + 1 WHERE id = 1; {revoke} END;"
            ))
            .map_err(|error| error.to_string())?;
            // Favorites change the Browser projection without changing the indexed content.
            if !matches!(table, "favorites" | "not_favorites") {
                tx.execute_batch(&format!(
                    "CREATE TRIGGER IF NOT EXISTS scan_revision_{table}_{operation} AFTER {operation} ON {table}
                     BEGIN UPDATE scan_source_revision SET revision = revision + 1 WHERE id = 1; END;"
                ))
                .map_err(|error| error.to_string())?;
            }
        }
    }
    // Older writers can use INSERT OR REPLACE. SQLite may omit the implicit
    // DELETE trigger, so detect a changed existing native identity before insertion.
    tx.execute_batch(
        "CREATE TRIGGER IF NOT EXISTS browser_native_item_replacement BEFORE INSERT ON native_items
         WHEN EXISTS (SELECT 1 FROM native_items WHERE key=NEW.key
                      AND (product IS NOT NEW.product OR path IS NOT NEW.path
                           OR json_extract(item,'$.kind') IS NOT json_extract(NEW.item,'$.kind')))
         BEGIN
           UPDATE browser_source_revision SET revision=revision+1 WHERE id=1;
           UPDATE browser_visibility_floor SET revision=(SELECT revision FROM browser_source_revision WHERE id=1) WHERE id=1;
         END;",
    )
    .map_err(|error| error.to_string())?;
    // Keep previously revoked paths hidden until the first refresh updates them.
    tx.execute_batch(
        "INSERT OR IGNORE INTO manual_root_visibility SELECT path, NULL, 1, NULL, '[]' FROM missing_manual_roots;
         DELETE FROM missing_manual_roots;",
    )
    .map_err(|error| error.to_string())?;
    tx.commit().map_err(|error| error.to_string())
}

pub(super) fn source_revision(db: &Connection) -> rusqlite::Result<i64> {
    db.query_row("SELECT revision FROM browser_source_revision WHERE id = 1", [], |row| row.get(0))
}

pub(super) fn scan_revision(db: &Connection) -> rusqlite::Result<i64> {
    db.query_row("SELECT revision FROM scan_source_revision WHERE id = 1", [], |row| row.get(0))
}

impl Library {
    /// Open an independent reader for preparing copies while the scan owns its connection.
    pub fn browser_catalog_reader(&self) -> Result<Self, String> {
        let path = self.own.db.path().filter(|path| !path.is_empty()).ok_or("Browser source has no persistent database path")?;
        Self::from_indexes(self.ni_path.clone(), crate::user::UserIndex::reopen(Path::new(path))?)
    }

    fn legacy_source(&self) -> String {
        self.ni_path.as_ref().map(|path| format!("{path:?}:{:?}", crate::ni::SourceStamp::read(path))).unwrap_or_default()
    }

    /// Read one prepared context only if it still describes the current sources.
    pub fn ready_browser_catalog(&self, context: BrowserContext) -> Option<BrowserCatalog> {
        self.read_browser_catalog(context, false).map(|(catalog, _)| catalog)
    }

    /// The last complete generation can serve during an additive rebuild. The flag
    /// distinguishes a current payload from a safe, older snapshot.
    pub fn usable_browser_catalog(&self, context: BrowserContext) -> Option<(BrowserCatalog, bool)> {
        self.read_browser_catalog(context, true)
    }

    fn read_browser_catalog(&self, context: BrowserContext, allow_previous: bool) -> Option<(BrowserCatalog, bool)> {
        if self.ni_error.is_some() {
            return None;
        }
        let legacy = self.legacy_source();
        let payload = self
            .own
            .db
            .query_row(
                "SELECT checksum, payload, source_revision FROM browser_ready_catalogs
                 JOIN browser_source_revision s ON s.id=1 JOIN browser_visibility_floor f ON f.id=1
                 WHERE kind = ?1 AND user = ?2 AND format = ?3 AND legacy_source = ?4
                   AND source_revision BETWEEN f.revision AND s.revision
                   AND (?6 OR source_revision = s.revision) AND length(payload) <= ?5",
                params![context.kind.table(), context.user, FORMAT, legacy, MAX_SNAPSHOT_SIZE as i64, allow_previous],
                |row| Ok((row.get::<_, u32>(0)?, row.get::<_, Vec<u8>>(1)?, row.get::<_, i64>(2)?)),
            )
            .optional()
            .ok()??;
        if crc32fast::hash(&payload.1) != payload.0 {
            return None;
        }
        let (catalog, used) = bincode::serde::decode_from_slice(&payload.1, CODEC).ok()?;
        if used != payload.1.len() || legacy != self.legacy_source() {
            return None;
        }
        // Deserializing a large context can span a separate writer's commit.
        let current = self
            .own
            .db
            .query_row(
                "SELECT ?1 = s.revision FROM browser_source_revision s JOIN browser_visibility_floor f ON f.id=s.id
             WHERE s.id=1 AND ?1 BETWEEN f.revision AND s.revision",
                [payload.2],
                |row| row.get::<_, bool>(0),
            )
            .optional()
            .ok()??;
        (current || allow_previous).then_some((catalog, current))
    }

    /// Deliver individual contexts from one already committed generation as they decode.
    /// Returning false from the visitor stops hydration after a runtime invalidation.
    pub fn visit_ready_browser_catalogs(
        &self,
        contexts: impl IntoIterator<Item = BrowserContext>,
        mut visit: impl FnMut(BrowserContext, BrowserCatalog) -> bool,
    ) -> bool {
        let Ok(revision) = source_revision(&self.own.db) else { return false };
        let legacy = self.legacy_source();
        if !self.browser_catalogs_current() {
            return false;
        }
        for context in contexts {
            let Some(catalog) = self.ready_browser_catalog(context) else { return false };
            if source_revision(&self.own.db).ok() != Some(revision) || self.legacy_source() != legacy || !visit(context, catalog) {
                return false;
            }
        }
        true
    }

    /// Hydrate a complete persisted generation without source walks or native-row decoding.
    pub fn ready_browser_catalogs(&self) -> Option<Vec<(BrowserContext, BrowserCatalog)>> {
        let revision = source_revision(&self.own.db).ok()?;
        let legacy = self.legacy_source();
        let mut catalogs = Vec::new();
        for kind in Kind::ALL {
            for user in [false, true] {
                let context = BrowserContext { kind, user };
                catalogs.push((context, self.ready_browser_catalog(context)?));
            }
        }
        (source_revision(&self.own.db).ok()? == revision && self.legacy_source() == legacy).then_some(catalogs)
    }

    pub fn browser_catalogs_current(&self) -> bool {
        if self.ni_error.is_some() {
            return false;
        }
        self.own
            .db
            .query_row(
                "SELECT count(*) FROM browser_ready_catalogs
             WHERE format = ?1 AND legacy_source = ?2
               AND source_revision = (SELECT revision FROM browser_source_revision WHERE id = 1)",
                params![FORMAT, self.legacy_source()],
                |row| row.get::<_, i64>(0),
            )
            .is_ok_and(|count| count == (Kind::ALL.len() * 2) as i64)
    }

    /// Build and persist all contexts from one source revision. An intervening source
    /// commit leaves the old generation intact and makes this build retryable.
    pub fn prepare_browser_catalogs(&mut self) -> Result<Vec<(BrowserContext, BrowserCatalog)>, String> {
        self.refresh_external_sources()?;
        let revision = source_revision(&self.own.db).map_err(|error| error.to_string())?;
        let legacy = self.legacy_source();
        let mut catalogs = Vec::new();
        let mut encoded = Vec::new();
        for kind in Kind::ALL {
            for user in [false, true] {
                let context = BrowserContext { kind, user };
                let catalog = self.try_browser_snapshot(context)?;
                if let Some(error) = &self.ni_error {
                    return Err(error.clone());
                }
                let bytes = bincode::serde::encode_to_vec(&catalog, CODEC).map_err(|error| error.to_string())?;
                let checksum = crc32fast::hash(&bytes);
                catalogs.push((context, catalog));
                encoded.push((context, checksum, bytes));
            }
        }
        let tx = Transaction::new_unchecked(&self.own.db, TransactionBehavior::Immediate).map_err(|error| error.to_string())?;
        if source_revision(&tx).map_err(|error| error.to_string())? != revision || legacy != self.legacy_source() {
            return Err("Library changed while preparing browser categories".into());
        }
        for (context, checksum, bytes) in encoded {
            tx.execute(
                "INSERT OR REPLACE INTO browser_ready_catalogs VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![context.kind.table(), context.user, FORMAT, revision, legacy, checksum, bytes],
            )
            .map_err(|error| error.to_string())?;
        }
        tx.commit().map_err(|error| error.to_string())?;
        Ok(catalogs)
    }
}

#[cfg(test)]
#[path = "browser_index_store_tests.rs"]
mod tests;
