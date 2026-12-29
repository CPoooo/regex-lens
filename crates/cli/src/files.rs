//! Finds files and reads them.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

/// How far into a file to look for a NUL byte, the sign that it isn't text.
const PEEK: u64 = 8 << 10;

/// Every file worth searching under `root`, in order of name, folder by
/// folder. Folders that can't be read are handed to `complain` and skipped.
pub fn walk(root: &Path, complain: impl Fn(&Path, io::Error)) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut waiting = vec![(root.to_path_buf(), true)];
    while let Some((path, is_folder)) = waiting.pop() {
        if !is_folder {
            files.push(path);
            continue;
        }
        match entries(&path) {
            // The last one pushed is taken first, so they go in backwards.
            Ok(entries) => waiting.extend(entries.into_iter().rev()),
            Err(e) => complain(&path, e),
        }
    }
    files
}

/// The files and folders to visit in `folder`, sorted, with true for folders.
/// Symbolic links are neither.
fn entries(folder: &Path) -> io::Result<Vec<(PathBuf, bool)>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let name = entry.file_name();
        let hidden = name.as_encoded_bytes().starts_with(b".");
        let built = kind.is_dir() && (name == "target" || name == "node_modules");
        if !hidden && !built && (kind.is_dir() || kind.is_file()) {
            found.push((entry.path(), kind.is_dir()));
        }
    }
    found.sort();
    Ok(found)
}

/// Puts what is in a file into `text`. With `only_text`, stops early and
/// answers false if it looks binary.
pub fn read(mut file: impl Read, text: &mut Vec<u8>, only_text: bool) -> io::Result<bool> {
    text.clear();
    file.by_ref().take(PEEK).read_to_end(text)?;
    if only_text && text.contains(&0) {
        return Ok(false);
    }
    file.read_to_end(text)?;
    Ok(true)
}
