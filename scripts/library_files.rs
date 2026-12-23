//! Source and installed layout. No directory scans on the hot path.
use sha2::{Digest, Sha256};
use std::{fs, io, path::Path};

// Cargo can put both OUT_DIR and test executables under build/<crate>/<hash>/out.
// Older toolchains use build/<crate>-<hash>/out.
pub fn cargo_profile(dir: &Path) -> Option<&Path> {
    dir.ancestors().find(|p| p.ends_with("build"))?.parent()
}

pub fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
pub fn paths(root: &Path) -> io::Result<Vec<String>> {
    let mut paths = vec!["metadata.json".to_owned()];
    {
        let kind = "rules";
        let mut files = Vec::new();
        for entry in fs::read_dir(root.join(kind))? {
            let entry = entry?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| io::ErrorKind::InvalidData)?;
            if !name.ends_with(".json") {
                continue;
            }
            if !entry.file_type()?.is_file()
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            {
                return Err(io::ErrorKind::InvalidData.into());
            }
            if files.len() >= 2048 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            files.push(format!("{kind}/{name}"));
        }
        files.sort();
        paths.extend(files);
    }
    Ok(paths)
}
pub fn assemble(root: &Path, paths: &[String]) -> io::Result<Vec<u8>> {
    let read = |name: &String| -> io::Result<String> {
        let path = root.join(name);
        let meta = path.symlink_metadata()?;
        if !meta.is_file() || meta.len() > 128 * 1024 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        // JSON strings cannot contain literal newlines. Drop indentation for
        // the signed payload, without changing string contents or key order.
        Ok(fs::read_to_string(path)?
            .lines()
            .map(str::trim)
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_owned())
    };
    let chunk = paths.len().div_ceil(6).max(1);
    let docs = std::thread::scope(|scope| {
        let mut jobs = vec![];
        for part in paths.chunks(chunk) {
            jobs.push(scope.spawn(move || part.iter().map(read).collect::<io::Result<Vec<_>>>()));
        }
        let mut result = Vec::new();
        for job in jobs {
            result.extend(job.join().unwrap()?);
        }
        Ok::<_, io::Error>(result)
    })?;
    let mut result = docs[0]
        .strip_suffix('}')
        .ok_or(io::ErrorKind::InvalidData)?
        .to_owned();
    result.push_str(",\"rules\":[");
    result.push_str(&docs[1..].join(","));
    result.push_str("]}\n");
    Ok(result.into_bytes())
}
