//! SQLite index manager — 100% compatible with wallctl.py and cache_maint.py.

use rusqlite::{params, Connection, Result};

/// A row from the images table.
#[derive(Debug, Clone)]
pub struct ImageRow {
    pub id: i64,
    pub gallery: String,
    pub path: String,
    pub mtime: f64,
    pub size: i64,
    pub thumb_path: Option<String>,
}

/// Initialise the database with required pragmas and tables.
pub fn init_db(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA cache_size = -32768;
         PRAGMA temp_store = MEMORY;
         PRAGMA busy_timeout = 5000;",
    )?;

    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS images (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            gallery TEXT NOT NULL,
            path TEXT NOT NULL UNIQUE,
            mtime REAL NOT NULL,
            size INTEGER NOT NULL,
            thumb_path TEXT
        );
        CREATE INDEX IF NOT EXISTS idx_gallery ON images(gallery);
        CREATE INDEX IF NOT EXISTS idx_gallery_path ON images(gallery, path);
        CREATE TABLE IF NOT EXISTS favorites (
            path TEXT PRIMARY KEY,
            added_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_favorites_path ON favorites(path);
        "#,
    )?;

    Ok(())
}

/// Insert or update an image record (upsert by path).
pub fn upsert_image(
    conn: &Connection,
    gallery: &str,
    path: &str,
    mtime: f64,
    size: i64,
    thumb_path: Option<&str>,
) -> Result<()> {
    conn.execute(
        r#"
        INSERT INTO images (gallery, path, mtime, size, thumb_path)
        VALUES (?, ?, ?, ?, ?)
        ON CONFLICT(path) DO UPDATE SET
            gallery = excluded.gallery,
            mtime = excluded.mtime,
            size = excluded.size,
            thumb_path = excluded.thumb_path
        "#,
        params![gallery, path, mtime, size, thumb_path],
    )?;
    Ok(())
}

/// Delete an image record by path.
pub fn delete_image(conn: &Connection, path: &str) -> Result<()> {
    conn.execute("DELETE FROM images WHERE path = ?", params![path])?;
    Ok(())
}

fn map_row(row: &rusqlite::Row<'_>) -> Result<ImageRow> {
    Ok(ImageRow {
        id: row.get(0)?,
        gallery: row.get(1)?,
        path: row.get(2)?,
        mtime: row.get(3)?,
        size: row.get(4)?,
        thumb_path: row.get(5)?,
    })
}

/// Query images by gallery and optional query (substring match on path).
pub fn query_images(
    conn: &Connection,
    gallery: Option<&str>,
    query: Option<&str>,
) -> Result<Vec<ImageRow>> {
    let mut sql = "SELECT id, gallery, path, mtime, size, thumb_path FROM images".to_string();
    let mut params: Vec<String> = Vec::new();

    let mut has_where = false;
    if let Some(g) = gallery {
        sql.push_str(" WHERE gallery = ?");
        params.push(g.to_string());
        has_where = true;
    }
    if let Some(q) = query {
        if has_where {
            sql.push_str(" AND ");
        } else {
            sql.push_str(" WHERE ");
        }
        sql.push_str("path LIKE ?");
        params.push(format!("%{}%", q));
    }

    sql.push_str(" ORDER BY path COLLATE NOCASE");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(params.iter()), map_row)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// Query a single image by path (exact match).
pub fn query_image_by_path(conn: &Connection, path: &str) -> Result<Option<ImageRow>> {
    let mut stmt = conn.prepare(
        "SELECT id, gallery, path, mtime, size, thumb_path FROM images WHERE path = ?",
    )?;
    let mut rows = stmt.query_map(params![path], map_row)?;
    match rows.next() {
        Some(r) => Ok(Some(r?)),
        None => Ok(None),
    }
}

/// Gallery list with live counts, ordered case-insensitively.
pub fn query_galleries(conn: &Connection) -> Result<Vec<(String, i64)>> {
    let mut stmt = conn.prepare(
        "SELECT gallery, COUNT(*) FROM images GROUP BY gallery ORDER BY gallery COLLATE NOCASE",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upsert_query_and_favorites() {
        let conn = Connection::open_in_memory().unwrap();
        init_db(&conn).unwrap();
        upsert_image(&conn, "g", "/tmp/a.jpg", 1.0, 100, Some("/t/a.jpg")).unwrap();
        upsert_image(&conn, "g", "/tmp/b.jpg", 2.0, 200, None).unwrap();
        assert_eq!(query_images(&conn, Some("g"), None).unwrap().len(), 2);
        assert_eq!(query_images(&conn, None, Some("a.jpg")).unwrap().len(), 1);
        assert_eq!(query_galleries(&conn).unwrap(), vec![("g".to_string(), 2)]);
        assert!(query_image_by_path(&conn, "/tmp/a.jpg").unwrap().is_some());
        delete_image(&conn, "/tmp/a.jpg").unwrap();
        assert!(query_image_by_path(&conn, "/tmp/a.jpg").unwrap().is_none());
    }
}

/// Open the index database read-only if it exists; returns None when missing.
pub fn open_readonly() -> Result<Option<Connection>> {
    let path = crate::paths::db_path();
    if !path.exists() {
        return Ok(None);
    }
    let conn = Connection::open_with_flags(
        &path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
            | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX
            | rusqlite::OpenFlags::SQLITE_OPEN_URI,
    )?;
    conn.execute_batch(
        "PRAGMA busy_timeout = 5000;
         PRAGMA cache_size = -32768;
         PRAGMA temp_store = MEMORY;",
    )?;
    Ok(Some(conn))
}

/// Load every image row ordered by path (case-insensitive).
pub fn all_images(conn: &Connection) -> Result<Vec<ImageRow>> {
    let mut stmt = conn.prepare(
        "SELECT id, gallery, path, mtime, size, thumb_path FROM images ORDER BY path COLLATE NOCASE",
    )?;
    let rows = stmt.query_map([], map_row)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// Set of favorite paths.
pub fn favorite_paths(conn: &Connection) -> Result<std::collections::HashSet<String>> {
    let mut stmt = conn.prepare("SELECT path FROM favorites")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    let mut out = std::collections::HashSet::new();
    for r in rows {
        out.insert(r?);
    }
    Ok(out)
}
