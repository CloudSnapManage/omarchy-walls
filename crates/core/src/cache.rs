//! BLAKE2b cache-path helpers — byte-for-byte compatible with the Python tools.
//!
//! thumb key: `blake2b("{path}:{width}", digest_size=12)`
//! hi key:    `blake2b("{path}:{mtime_ns}:{size}:{width}", digest_size=12)`
//! Layout:    `<dir>/<h[0..2]>/<h[2..4]>/<h>.jpg`

use blake2::digest::consts::U12;
use blake2::{Blake2b, Digest};
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::paths;

/// BLAKE2b-96 (12-byte) hex digest of `input`.
pub fn digest_hex(input: &str) -> String {
    let mut h = Blake2b::<U12>::new();
    h.update(input.as_bytes());
    let out = h.finalize();
    hex_encode(&out)
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0xf) as usize] as char);
    }
    s
}

fn sharded(root: PathBuf, hex: &str) -> PathBuf {
    let a = &hex[0..2];
    let b = &hex[2..4];
    root.join(a).join(b).join(format!("{hex}.jpg"))
}

/// Persistent grid-thumbnail path for `src` at `width`.
/// Matches Python `thumb_for(path, width)`.
pub fn thumb_path(src: &str, width: u32) -> PathBuf {
    let hex = digest_hex(&format!("{src}:{width}"));
    sharded(paths::thumb_dir(), &hex)
}

/// Persistent high-res frame path for `src` at `width`.
/// Matches Python `hi_path_for(src, width)` (falls back to `path:width`
/// when the file cannot be stat'ed).
pub fn hi_path(src: &str, width: u32) -> PathBuf {
    let sig = match std::fs::metadata(src) {
        Ok(md) => {
            use std::os::unix::fs::MetadataExt;
            // Full st_mtime_ns since the Unix epoch, matching Python's
            // `st.st_mtime_ns` (mtime() is whole seconds, mtime_nsec() the
            // sub-second nanoseconds).
            let mtime_ns = md.mtime().saturating_mul(1_000_000_000) + md.mtime_nsec();
            format!("{}:{}:{}:{}", src, mtime_ns, md.len(), width)
        }
        Err(_) => format!("{src}:{width}"),
    };
    let hex = digest_hex(&sig);
    sharded(paths::hi_dir(), &hex)
}

/// True if the path has an image extension the indexer recognizes.
pub fn is_image_ext(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "jpg" | "jpeg" | "png" | "webp" | "bmp"
    )
}

/// Atomic write: create parents, write to a unique temp file in the same
/// directory, fsync, then `rename()` over the destination.
pub fn atomic_write(dst: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = dst
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(format!(
            ".{}.tmp.{}.{}",
            dst.file_name().map(|s| s.to_string_lossy()).unwrap_or_default(),
            std::process::id(),
            nanos_suffix()
        ));
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
    }
    match std::fs::rename(&tmp, dst) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

fn nanos_suffix() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    (std::process::id() as u64) ^ nanos
}

/// Copy a file atomically (temp file + rename) — used when a cache file is
/// already a valid JPEG at the target size.
pub fn atomic_copy(src: &Path, dst: &Path) -> std::io::Result<()> {
    let mut buf = Vec::new();
    std::fs::File::open(src)?.read_to_end(&mut buf)?;
    atomic_write(dst, &buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digest_matches_python_blake2b12() {
        // Python: hashlib.blake2b(b"abc", digest_size=12).hexdigest()
        let h = digest_hex("abc");
        assert_eq!(h.len(), 24);
        assert_eq!(h, "48b4f1f9042a2d5033b382b5");
    }

    #[test]
    fn thumb_layout() {
        let p = thumb_path("/home/x/a.jpg", 420);
        let s = p.to_string_lossy();
        assert!(s.contains("thumbs/"));
        assert!(s.ends_with(".jpg"));
    }
}

#[cfg(test)]
mod compat_tests {
    use super::*;

    #[test]
    fn real_db_thumb_path_matches() {
        let db = paths::db_path();
        if !db.exists() {
            return;
        }
        let conn = rusqlite::Connection::open(&db).unwrap();
        let (path, tp): (String, String) = conn
            .query_row("SELECT path, thumb_path FROM images LIMIT 1", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!(thumb_path(&path, 420).to_string_lossy(), tp);
    }

    #[test]
    fn hi_path_matches_python_vector() {
        let p = "/home/shrijan/Pictures/OFF CAMPUS/S1E5/off-campus-S01E05-0001.jpg";
        if !std::path::Path::new(p).exists() {
            return;
        }
        // Python: hashlib.blake2b(f"{p}:{st.st_mtime_ns}:{st.st_size}:1280", digest_size=12)
        let out = hi_path(p, 1280);
        let s = out.to_string_lossy();
        assert!(s.ends_with("hi/38/d9/38d974ba47ee085d0778db56.jpg"), "got {s}");
    }
}
