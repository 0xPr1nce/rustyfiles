//! A server's items, FTP or SFTP alike: what the app does to them asks here, and the address says which one does it (issue 1379).

use std::path::{Path, PathBuf};

use crate::{ftp, sftp};

fn is_sftp(url: &str) -> bool {
    sftp::is_sftp(Path::new(url))
}

/// Deletes `url`: a file, or a folder with all it holds.
pub fn delete(url: &str, is_dir: bool) -> std::io::Result<()> {
    if is_sftp(url) { sftp::delete(url, is_dir) } else { ftp::delete(url, is_dir) }
}

/// Renames `url` to `new_name` in the same folder.
pub fn rename(url: &str, new_name: &str) -> std::io::Result<()> {
    if is_sftp(url) { sftp::rename(url, new_name) } else { ftp::rename(url, new_name) }
}

/// Makes the folder `name` inside `dir_url`.
pub fn make_dir(dir_url: &str, name: &str) -> std::io::Result<()> {
    if is_sftp(dir_url) { sftp::make_dir(dir_url, name) } else { ftp::make_dir(dir_url, name) }
}

/// Downloads the file `url` to `dest`.
pub fn download(url: &str, dest: &Path) -> std::io::Result<()> {
    if is_sftp(url) { sftp::download(url, dest) } else { ftp::download(url, dest) }
}

/// Downloads `url` into `dest_dir` under its own name: a file, or a folder with all it holds. Returns what was made.
pub fn download_into(url: &str, is_dir: bool, dest_dir: &Path) -> std::io::Result<PathBuf> {
    if is_sftp(url) { sftp::download_into(url, is_dir, dest_dir) } else { ftp::download_into(url, is_dir, dest_dir) }
}

/// Uploads a local file into the remote folder `dir_url`.
pub fn upload(local: &Path, dir_url: &str) -> std::io::Result<()> {
    if is_sftp(dir_url) { sftp::upload(local, dir_url) } else { ftp::upload(local, dir_url) }
}

/// Uploads a local file or folder, with all it holds, into the remote folder `dir_url`.
pub fn upload_tree(local: &Path, dir_url: &str) -> std::io::Result<()> {
    if is_sftp(dir_url) { sftp::upload_tree(local, dir_url) } else { ftp::upload_tree(local, dir_url) }
}
