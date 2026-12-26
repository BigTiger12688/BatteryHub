//! Imported sounds live under the application's data directory. Browser-side
//! decoding is confined to import. Playback only accepts our fixed PCM format.
use batteryhub::monitor::sounds::imported;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

pub(super) const RATE: usize = 24_000;
pub(in crate::desktop) const MAX_PCM: usize = RATE * 2 * 8;
const MAX_ORIGINAL: usize = 12 * 1024 * 1024;
const NO_SOUND: &str = "sound_missing";
const BAD: &str = "sound_invalid";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(in crate::desktop) struct Item {
    pub id: String,
    name: String,
    bytes: u64,
    duration: u32,
    #[serde(default)]
    pcm_hash: Option<String>,
    #[serde(default, skip_deserializing)]
    repaired: bool,
}

#[derive(Default)]
pub(super) struct Library {
    root: Option<PathBuf>,
    temporary: BTreeMap<String, (Item, Vec<u8>)>,
}

fn extension(name: &str) -> Option<&str> {
    if name.is_empty()
        || name.len() > 768
        || name
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\' | ':' | '\u{202e}'))
    {
        return None;
    }
    let ext = name.rsplit_once('.')?.1;
    ["wav", "mp3", "ogg", "flac", "m4a", "aac", "opus", "webm"]
        .into_iter()
        .find(|t| ext.eq_ignore_ascii_case(t))
}

// The frontend only receives bytes and a basename, never a path it could reuse.
pub(super) fn picked_file(path: &Path) -> Result<Vec<u8>, String> {
    let name = path.file_name().and_then(|s| s.to_str()).ok_or(BAD)?;
    extension(name).ok_or(BAD)?;
    let meta = fs::symlink_metadata(path).map_err(|_| NO_SOUND)?;
    if !meta.is_file() {
        return Err(BAD.into());
    }
    if meta.len() == 0 || meta.len() > MAX_ORIGINAL as u64 {
        return Err("sound_size".into());
    }
    let bytes = read(path, MAX_ORIGINAL).ok_or(NO_SOUND)?;
    let mut data = Vec::with_capacity(2 + name.len() + bytes.len());
    data.extend_from_slice(&(name.len() as u16).to_le_bytes());
    data.extend_from_slice(name.as_bytes());
    data.extend_from_slice(&bytes);
    Ok(data)
}

fn directory(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink())
}
fn read(path: &Path, max: usize) -> Option<Vec<u8>> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > max as u64 {
        return None;
    }
    let mut data = Vec::new();
    File::open(path)
        .ok()?
        .take(max as u64 + 1)
        .read_to_end(&mut data)
        .ok()?;
    (data.len() <= max).then_some(data)
}
fn info(dir: &Path, id: &str) -> Option<Item> {
    if !imported(id) || !directory(dir) {
        return None;
    }
    let item: Item = serde_json::from_slice(&read(&dir.join("sound.json"), 4096)?).ok()?;
    if item.id != id || extension(&item.name).is_none() || item.duration > 8000 {
        return None;
    }
    Some(item)
}
fn write(path: &Path, data: &[u8]) -> io::Result<()> {
    let mut f = File::create_new(path)?;
    f.write_all(data)?;
    f.sync_all()
}

pub(in crate::desktop) fn valid_pcm(pcm: &[u8]) -> bool {
    pcm.len() <= MAX_PCM && pcm.len().is_multiple_of(2) && pcm.iter().any(|&b| b != 0)
}

impl Library {
    pub fn new(root: Option<PathBuf>) -> Self {
        Self {
            root,
            ..Default::default()
        }
    }
    pub fn list(&self) -> Vec<Item> {
        let Some(root) = &self.root else {
            return self
                .temporary
                .values()
                .map(|(item, _)| item.clone())
                .collect();
        };
        let mut items: Vec<Item> = fs::read_dir(root)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|d| info(&d.path(), d.file_name().to_str()?))
            .collect();
        items.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
        items
    }

    pub fn view(&self) -> serde_json::Value {
        serde_json::json!({"folder":self.root,"entries":self.list(),"waves":super::voice::waveforms()})
    }

    /// Little-endian name length (u16), original length (u32), UTF-8
    /// basename, byte-for-byte source, then 24 kHz mono 16-bit PCM.
    pub fn import(&mut self, data: &[u8]) -> Result<Item, String> {
        self.import_bytes(data, true)
    }

    // A design carries only the playable clip. Rebuild the WAV locally so
    // the catalogue ID never depends on a path, a supplied name or a codec.
    pub fn restore(&mut self, old_id: &str, pcm: &[u8]) -> Result<String, String> {
        if !imported(old_id) || !valid_pcm(pcm) {
            return Err(BAD.into());
        }
        if self.samples(old_id).as_deref() == Ok(pcm) {
            return Ok(old_id.to_owned());
        }
        let wav: Vec<u8> = super::voice::wave(pcm, 100)
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect();
        let hash = format!("{:x}", Sha256::digest(&wav));
        let id = format!("local-{hash}");
        if self.samples(&id).as_deref() == Ok(pcm) {
            return Ok(id);
        }
        let name = format!("BatteryHub-{}.wav", &hash[..12]);
        let mut data = Vec::with_capacity(6 + name.len() + wav.len() + pcm.len());
        data.extend((name.len() as u16).to_le_bytes());
        data.extend((wav.len() as u32).to_le_bytes());
        data.extend(name.as_bytes());
        data.extend(wav);
        data.extend(pcm);
        self.import_bytes(&data, false).map(|item| item.id)
    }

    fn import_bytes(&mut self, data: &[u8], repair: bool) -> Result<Item, String> {
        if data.len() < 7 || data.len() > MAX_ORIGINAL + MAX_PCM + 774 {
            return Err(BAD.into());
        }
        let n = u16::from_le_bytes([data[0], data[1]]) as usize;
        let original = u32::from_le_bytes([data[2], data[3], data[4], data[5]]) as usize;
        if n == 0 || original == 0 || original > MAX_ORIGINAL || 6 + n + original >= data.len() {
            return Err(BAD.into());
        }
        let name = std::str::from_utf8(&data[6..6 + n]).map_err(|_| BAD)?;
        extension(name).ok_or(BAD)?;
        let (source, pcm) = data[6 + n..].split_at(original);
        if !valid_pcm(pcm) {
            return Err(BAD.into());
        }
        let id = format!("local-{:x}", Sha256::digest(source));
        let mut item = Item {
            id: id.clone(),
            name: name.into(),
            bytes: original as u64,
            duration: (pcm.len() * 500 / RATE) as u32,
            pcm_hash: Some(format!("{:x}", Sha256::digest(pcm))),
            repaired: false,
        };
        let Some(root) = self.root.as_ref() else {
            if !repair && self.temporary.contains_key(&id) {
                return Err(BAD.into());
            }
            return Ok(self
                .temporary
                .entry(id)
                .or_insert_with(|| (item, pcm.to_vec()))
                .0
                .clone());
        };
        let dir = root.join(&id);
        let repairing = directory(&dir);
        if !repair && repairing {
            return Err(BAD.into());
        }
        if let Some(existing) = info(&dir, &id) {
            let ext = extension(&existing.name).ok_or(BAD)?;
            if self.samples(&id).is_ok()
                && read(&dir.join(format!("original.{ext}")), MAX_ORIGINAL).as_deref()
                    == Some(source)
            {
                return Ok(existing);
            }
            item.name = existing.name;
        }
        let ext = extension(&item.name).ok_or(BAD)?;
        // Publish a directory only after all three files are safely written.
        // Never open the original path, even when another entry has the same name.
        let write_new = || -> io::Result<()> {
            fs::create_dir_all(root)?;
            if !directory(root) {
                return Err(io::Error::other("sound folder unavailable"));
            }
            let random = getrandom::u64().map_err(|_| io::Error::other("sound library"))?;
            let scratch = root.join(format!(".import-{random:016x}"));
            fs::create_dir(&scratch)?;
            let paths = [
                scratch.join(format!("original.{ext}")),
                scratch.join("audio.pcm"),
                scratch.join("sound.json"),
            ];
            let result = (|| {
                write(&paths[0], source)?;
                write(&paths[1], pcm)?;
                write(&paths[2], &serde_json::to_vec(&item)?)?;
                if !repairing {
                    return fs::rename(&scratch, &dir);
                }
                // A damaged entry may already be assigned to several devices.
                // Replace only our three files, with the metadata published last.
                // Keep other files in the folder and preserve its catalogue ID.
                if !directory(&dir) {
                    return Err(io::Error::other("sound folder unavailable"));
                }
                for file in &paths {
                    let dest = dir.join(file.file_name().unwrap());
                    fs::rename(file, dest)?;
                }
                fs::remove_dir(&scratch)
            })();
            if result.is_err() {
                for p in paths {
                    let _ = fs::remove_file(p);
                }
                let _ = fs::remove_dir(scratch);
            }
            result
        };
        write_new().map_err(|_| "sound_write")?;
        item.repaired = repairing;
        Ok(item)
    }

    pub fn samples(&self, id: &str) -> Result<Vec<u8>, String> {
        if !imported(id) {
            return Err(NO_SOUND.into());
        }
        let data = if let Some(root) = &self.root {
            let path = root.join(id);
            let meta = info(&path, id).ok_or(NO_SOUND)?;
            read(&path.join("audio.pcm"), MAX_PCM).filter(|pcm| {
                (pcm.len() * 500 / RATE) as u32 == meta.duration
                    && meta
                        .pcm_hash
                        .is_none_or(|hash| hash == format!("{:x}", Sha256::digest(pcm)))
            })
        } else {
            self.temporary.get(id).map(|(_, data)| data.clone())
        };
        data.filter(|d| !d.is_empty() && d.len().is_multiple_of(2))
            .ok_or_else(|| NO_SOUND.into())
    }

    pub fn remove(&mut self, id: &str) -> Result<(), String> {
        if !imported(id) {
            return Err(NO_SOUND.into());
        }
        let Some(root) = self.root.as_ref() else {
            self.temporary.remove(id).ok_or(NO_SOUND)?;
            return Ok(());
        };
        let path = root.join(id);
        let item = info(&path, id).ok_or(NO_SOUND)?;
        let ext = extension(&item.name).ok_or(NO_SOUND)?;
        for file in [
            format!("original.{ext}"),
            "audio.pcm".to_string(),
            "sound.json".to_string(),
        ] {
            match fs::remove_file(path.join(file)) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(_) => return Err("sound_write".into()),
            }
        }
        // Don't recursively remove anything another program put here.
        let _ = fs::remove_dir(path);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request(name: &str, source: &[u8], pcm: &[u8]) -> Vec<u8> {
        let mut data = (name.len() as u16).to_le_bytes().to_vec();
        data.extend((source.len() as u32).to_le_bytes());
        data.extend(name.as_bytes());
        data.extend(source);
        data.extend(pcm);
        data
    }
    #[test]
    fn copied_sounds_outlive_the_source_deduplicate_by_contents_and_never_delete_the_original() {
        let test = std::env::temp_dir().join(format!("bh-sounds-{:x}", getrandom::u64().unwrap()));
        fs::create_dir(&test).unwrap();
        let root = test.join("sounds");
        let source = test.join("原始提示.wav");
        let pcm = super::super::voice::builtin("wood").unwrap();
        let bytes: Vec<u8> = super::super::voice::wave(&pcm, 48)
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect();
        fs::write(&source, &bytes).unwrap();
        let picked = picked_file(&source).unwrap();
        let n = u16::from_le_bytes([picked[0], picked[1]]) as usize;
        assert_eq!(&picked[2..2 + n], "原始提示.wav".as_bytes());
        assert_eq!(&picked[2 + n..], bytes);
        assert!(picked_file(&test.join("other.exe")).is_err());
        let item = {
            let mut bank = Library::new(Some(root.clone()));
            let first = bank
                .import(&request("原始提示.wav", &fs::read(&source).unwrap(), &pcm))
                .unwrap();
            let duplicate = bank
                .import(&request("duplicate.wav", &bytes, &pcm))
                .unwrap();
            assert_eq!(first.id, duplicate.id);
            assert_eq!(bank.list().len(), 1);
            let second = bank
                .import(&request("原始提示.wav", b"RIFF-different", &pcm))
                .unwrap();
            assert_ne!(second.id, first.id);
            bank.remove(&second.id).unwrap();
            first
        };
        let moved = test.join("moved.wav");
        fs::rename(&source, &moved).unwrap();
        let mut restarted = Library::new(Some(root.clone()));
        assert_eq!(restarted.samples(&item.id).unwrap(), pcm);
        assert_eq!(
            fs::read(root.join(&item.id).join("original.wav")).unwrap(),
            bytes
        );
        assert!(restarted.remove("../moved.wav").is_err());
        restarted.remove(&item.id).unwrap();
        assert_eq!(fs::read(&moved).unwrap(), bytes);
        assert!(restarted.list().is_empty());
        fs::remove_file(moved).unwrap();
        fs::remove_dir(root).unwrap();
        fs::remove_dir(test).unwrap();
    }
    #[test]
    fn reimport_repairs_a_broken_copy_without_changing_assignments_or_neighboring_files() {
        let root = std::env::temp_dir().join(format!("bh-repair-{:x}", getrandom::u64().unwrap()));
        let mut bank = Library::new(Some(root.clone()));
        let pcm = super::super::voice::builtin("air").unwrap();
        let data = request("女声提示.wav", b"RIFFsame", &pcm);
        let first = bank.import(&data).unwrap();
        let path = root.join(&first.id);
        fs::write(path.join("note.txt"), b"keep me").unwrap();
        for file in ["audio.pcm", "original.wav", "sound.json"] {
            fs::remove_file(path.join(file)).unwrap();
            let repaired = bank.import(&data).unwrap();
            assert!(repaired.repaired);
            assert_eq!(repaired.id, first.id);
            assert_eq!(bank.samples(&first.id).unwrap(), pcm);
            assert_eq!(fs::read(path.join("original.wav")).unwrap(), b"RIFFsame");
            assert!(!bank.import(&data).unwrap().repaired);
        }
        fs::write(path.join("audio.pcm"), vec![1; pcm.len()]).unwrap();
        assert!(bank.samples(&first.id).is_err());
        let renamed = bank
            .import(&request("renamed.WAV", b"RIFFsame", &pcm))
            .unwrap();
        assert!(renamed.repaired);
        assert_eq!(renamed.name, first.name);
        assert_eq!(bank.samples(&first.id).unwrap(), pcm);
        bank.remove(&first.id).unwrap();
        assert_eq!(fs::read(path.join("note.txt")).unwrap(), b"keep me");
        fs::remove_file(path.join("note.txt")).unwrap();
        fs::remove_dir(path).unwrap();
        fs::remove_dir(root).unwrap();
    }
    #[test]
    fn portable_clips_reuse_local_originals_or_generate_stable_wav_ids_without_overwrites() {
        let pcm = &[0, 0, 1, 0, 2, 0, 3, 0];
        let mut first = Library::default();
        let id = first
            .import(&request("private.mp3", b"original", pcm))
            .unwrap()
            .id;
        assert_eq!(first.restore(&id, pcm).unwrap(), id);
        let root = std::env::temp_dir().join(format!("bh-clip-{:x}", getrandom::u64().unwrap()));
        let mut second = Library::new(Some(root.clone()));
        let next = second.restore(&id, pcm).unwrap();
        assert_ne!(next, id);
        assert_eq!(second.restore(&id, pcm).unwrap(), next);
        assert_eq!(second.samples(&next).unwrap(), pcm);
        let dir = root.join(&next);
        assert_eq!(&fs::read(dir.join("original.wav")).unwrap()[44..], pcm);
        assert!(
            !fs::read_to_string(dir.join("sound.json"))
                .unwrap()
                .contains("private")
        );
        fs::write(dir.join("audio.pcm"), b"other").unwrap();
        assert!(second.restore(&id, pcm).is_err());
        assert_eq!(fs::read(dir.join("audio.pcm")).unwrap(), b"other");
        second.remove(&next).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn malformed_imports_do_not_create_a_sound() {
        let mut b = Library::new(None);
        for bad in [
            vec![],
            vec![255; 10],
            request("a.exe", b"test", &[1, 2]),
            request("../a.wav", b"data", &[1, 2]),
            request("a.wav", b"data", &[0, 0]),
            request("a.wav", b"data", &[1]),
            request("a.wav", b"", &[1, 2]),
            request("a.ogg", b"data", &vec![3; MAX_PCM + 2]),
        ] {
            assert!(b.import(&bad).is_err());
        }
        assert!(b.list().is_empty());
    }
}
