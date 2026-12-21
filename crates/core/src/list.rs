//! Paginated list query — compatible with `wallctl.py list` and the eww widget.

use anyhow::Result;
use rusqlite::Connection;
use serde::Serialize;

use crate::cache;
use crate::config::AppConfig;

#[derive(Debug, Clone, Serialize)]
pub struct ListItem {
    pub id: i64,
    pub gallery: String,
    pub name: String,
    pub path: String,
    pub thumb: String,
    pub thumb_target: String,
    pub thumb_ready: bool,
    pub thumb_width: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct ListPage {
    pub page: u32,
    pub page_size: u32,
    pub total: i64,
    pub pages: u32,
    pub policy: String,
    pub items: Vec<ListItem>,
}

/// Query one page of images for a gallery/favorites + full-library search.
pub fn query_page(
    conn: &Connection,
    cfg: &AppConfig,
    gallery: &str,
    page: u32,
    limit: u32,
    query: &str,
) -> Result<ListPage> {
    let policy = cfg.thumb_policy.clone();
    let thumb_w = cfg.thumb_width.max(1);
    let page_size = limit.max(1);
    let page = page.max(1);
    let offset = (page - 1) as i64 * page_size as i64;

    let favorites_mode = gallery == "__favorites__" || gallery == "Favorites";
    let all_mode = gallery.is_empty() || gallery == "__all__";

    let mut where_parts: Vec<String> = Vec::new();
    let mut params: Vec<String> = Vec::new();
    let join = if favorites_mode {
        " JOIN favorites f ON f.path = i.path"
    } else {
        ""
    };
    if !favorites_mode && !all_mode {
        where_parts.push("i.gallery = ?".to_string());
        params.push(gallery.to_string());
    }
    if !query.is_empty() {
        where_parts.push("i.path LIKE ?".to_string());
        params.push(format!("%{query}%"));
    }
    let clause = if where_parts.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", where_parts.join(" AND "))
    };

    let total: i64 = conn.query_row(
        &format!("SELECT COUNT(*) FROM images i{join}{clause}"),
        rusqlite::params_from_iter(params.iter()),
        |r| r.get(0),
    )?;

    let mut sql = format!(
        "SELECT i.id, i.gallery, i.path, i.thumb_path FROM images i{join}{clause} ORDER BY i.path COLLATE NOCASE LIMIT ? OFFSET ?"
    );
    let mut qparams: Vec<rusqlite::types::Value> = params
        .iter()
        .map(|s| rusqlite::types::Value::Text(s.clone()))
        .collect();
    qparams.push(rusqlite::types::Value::Integer(page_size as i64));
    qparams.push(rusqlite::types::Value::Integer(offset));

    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(qparams.iter()), |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, Option<String>>(3)?,
        ))
    })?;

    let mut items = Vec::new();
    for row in rows {
        let (id, gal, path_str, tpath_str) = row?;
        let name = path_str
            .rsplit('/')
            .next()
            .unwrap_or(&path_str)
            .to_string();
        let tp = tpath_str
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| cache::thumb_path(&path_str, thumb_w).to_string_lossy().to_string());
        let thumb_ready = policy != "off" && std::path::Path::new(&tp).is_file();
        items.push(ListItem {
            id,
            gallery: gal,
            name,
            thumb: if policy != "off" {
                tp.clone()
            } else {
                path_str.clone()
            },
            thumb_target: tp,
            thumb_ready,
            thumb_width: thumb_w,
            path: path_str,
        });
    }
    sql.clear();

    let pages = ((total as u64 + page_size as u64 - 1) / page_size as u64).max(1) as u32;
    Ok(ListPage {
        page,
        page_size,
        total,
        pages,
        policy,
        items,
    })
}
