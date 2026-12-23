//! Safe ZIP packing/unpacking rejecting path traversal (`zip-slip`) and decompression bombs.

use crate::{Result, ScanError};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// Validates a single archive entry path against traversal, absolute roots, drives, and NUL bytes.
pub fn validate_archive_entry_path(name: &str) -> Result<PathBuf> {
    if name.is_empty() || name.contains('\0') {
        return Err(ScanError::UnsafePath("empty or NUL archive entry".to_string()));
    }
    if name.starts_with('/') || name.starts_with('\\') {
        return Err(ScanError::UnsafePath(format!("absolute path rejected: {name}")));
    }
    let normalized = name.replace('\\', "/");
    let bytes = normalized.as_bytes();
    if bytes.len() >= 2 && bytes.get(1) == Some(&b':') {
        return Err(ScanError::UnsafePath(format!("drive prefix rejected: {name}")));
    }
    let mut clean = PathBuf::new();
    for comp in Path::new(&normalized).components() {
        match comp {
            Component::Normal(seg) => clean.push(seg),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(ScanError::UnsafePath(format!("traversal rejected: {name}")));
            }
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(ScanError::UnsafePath(format!("empty normalized path: {name}")));
    }
    Ok(clean)
}

fn collect_files(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() {
            continue; // never follow symlinks into archive
        }
        if meta.is_dir() {
            collect_files(root, &path, out)?;
        } else if meta.is_file() {
            let rel = path
                .strip_prefix(root)
                .map_err(|_| ScanError::UnsafePath("file escaped archive root".to_string()))?;
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            let _ = validate_archive_entry_path(&rel_str)?;
            out.push((rel_str, path));
        }
    }
    Ok(())
}

/// Compresses all regular files under `src_dir` into `dst_zip`, skipping symlinks.
pub fn zip_directory(src_dir: &Path, dst_zip: &Path) -> Result<usize> {
    if let Some(parent) = dst_zip.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut files = Vec::new();
    collect_files(src_dir, src_dir, &mut files)?;
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let file = File::create(dst_zip)?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (rel, path) in &files {
        zip.start_file(rel, opts)
            .map_err(|e| ScanError::Codec(format!("zip start_file failed: {e}")))?;
        let mut src = File::open(path)?;
        std::io::copy(&mut src, &mut zip)?;
    }
    zip.finish()
        .map_err(|e| ScanError::Codec(format!("zip finish failed: {e}")))?;
    Ok(files.len())
}

/// Extracts `src_zip` into `dst_dir` enforcing path-traversal rejection and `max_total_bytes`.
pub fn unzip_safe(src_zip: &Path, dst_dir: &Path, max_total_bytes: u64) -> Result<usize> {
    fs::create_dir_all(dst_dir)?;
    let file = File::open(src_zip)?;
    let mut archive = ZipArchive::new(file)
        .map_err(|e| ScanError::Codec(format!("open zip failed: {e}")))?;

    let mut total_written: u64 = 0;
    let mut count = 0usize;
    let mut buf = [0u8; 16 * 1024];

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| ScanError::Codec(format!("zip entry {i} failed: {e}")))?;
        if entry.is_dir() {
            continue;
        }
        let rel = validate_archive_entry_path(entry.name())?;
        let target = dst_dir.join(&rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out = File::create(&target)?;
        loop {
            let n = entry.read(&mut buf)?;
            if n == 0 {
                break;
            }
            total_written = total_written
                .checked_add(n as u64)
                .ok_or_else(|| ScanError::Bounds("zip extracted size overflow".to_string()))?;
            if total_written > max_total_bytes {
                let _ = fs::remove_file(&target);
                return Err(ScanError::Bounds(format!(
                    "zip exceeds max extracted bytes ({max_total_bytes})"
                )));
            }
            let slice = buf
                .get(..n)
                .ok_or_else(|| ScanError::Bounds("buffer slice out of bounds".to_string()))?;
            out.write_all(slice)?;
        }
        count += 1;
    }
    Ok(count)
}
