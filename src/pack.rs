
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock};

const MAGIC: &[u8; 4] = b"RZPK";
const VERSION: u32 = 1;
const INDEX_ID: u32 = u32::MAX;
const COMPRESSED: u8 = 1;

const KEY: [u8; 32] = *b"RustEZ pack key: have fun, mod!!";


fn quarter(s: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
    s[a] = s[a].wrapping_add(s[b]);
    s[d] = (s[d] ^ s[a]).rotate_left(16);
    s[c] = s[c].wrapping_add(s[d]);
    s[b] = (s[b] ^ s[c]).rotate_left(12);
    s[a] = s[a].wrapping_add(s[b]);
    s[d] = (s[d] ^ s[a]).rotate_left(8);
    s[c] = s[c].wrapping_add(s[d]);
    s[b] = (s[b] ^ s[c]).rotate_left(7);
}

fn chacha_block(key: &[u32; 8], counter: u32, nonce: &[u32; 3]) -> [u8; 64] {
    let mut init = [0u32; 16];
    init[..4].copy_from_slice(&[0x6170_7865, 0x3320_646e, 0x7962_2d32, 0x6b20_6574]);
    init[4..12].copy_from_slice(key);
    init[12] = counter;
    init[13..].copy_from_slice(nonce);
    let mut s = init;
    for _ in 0..10 {
        quarter(&mut s, 0, 4, 8, 12);
        quarter(&mut s, 1, 5, 9, 13);
        quarter(&mut s, 2, 6, 10, 14);
        quarter(&mut s, 3, 7, 11, 15);
        quarter(&mut s, 0, 5, 10, 15);
        quarter(&mut s, 1, 6, 11, 12);
        quarter(&mut s, 2, 7, 8, 13);
        quarter(&mut s, 3, 4, 9, 14);
    }
    let mut out = [0u8; 64];
    for i in 0..16 {
        out[i * 4..i * 4 + 4].copy_from_slice(&s[i].wrapping_add(init[i]).to_le_bytes());
    }
    out
}

fn crypt(salt: &[u8; 8], id: u32, data: &mut [u8]) {
    let mut key = [0u32; 8];
    for (i, k) in key.iter_mut().enumerate() {
        *k = u32::from_le_bytes(KEY[i * 4..i * 4 + 4].try_into().unwrap());
    }
    let nonce = [u32::from_le_bytes(salt[..4].try_into().unwrap()), u32::from_le_bytes(salt[4..].try_into().unwrap()), id];
    for (n, chunk) in data.chunks_mut(64).enumerate() {
        let ks = chacha_block(&key, n as u32, &nonce);
        for (b, k) in chunk.iter_mut().zip(ks) {
            *b ^= k;
        }
    }
}

fn random_salt() -> [u8; 8] {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    h.finish().to_le_bytes()
}


pub struct PackWriter {
    file: std::io::BufWriter<std::fs::File>,
    salt: [u8; 8],
    offset: u64,
    index: Vec<(String, u64, u64, u64, u8)>,
}

impl PackWriter {
    pub fn create(path: &Path) -> Result<Self, String> {
        let file = std::fs::File::create(path).map_err(|e| format!("Could not create {}: {e}", path.display()))?;
        let mut w = PackWriter { file: std::io::BufWriter::new(file), salt: random_salt(), offset: 0, index: Vec::new() };
        let mut header = Vec::new();
        header.extend(MAGIC);
        header.extend(VERSION.to_le_bytes());
        header.extend(w.salt);
        header.extend([0u8; 16]);
        w.write(&header)?;
        Ok(w)
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.file.write_all(bytes).map_err(|e| e.to_string())?;
        self.offset += bytes.len() as u64;
        Ok(())
    }

    pub fn add(&mut self, name: &str, data: &[u8]) -> Result<(), String> {
        let packed = miniz_oxide::deflate::compress_to_vec(data, 6);
        let (mut stored, flags) = if packed.len() + 64 < data.len() { (packed, COMPRESSED) } else { (data.to_vec(), 0) };
        crypt(&self.salt, self.index.len() as u32, &mut stored);
        let at = self.offset;
        self.write(&stored)?;
        self.index.push((name.replace('\\', "/"), at, stored.len() as u64, data.len() as u64, flags));
        Ok(())
    }

    pub fn finish(mut self) -> Result<(), String> {
        let mut index = Vec::new();
        index.extend((self.index.len() as u32).to_le_bytes());
        for (name, at, len, raw, flags) in &self.index {
            index.extend((name.len() as u16).to_le_bytes());
            index.extend(name.as_bytes());
            index.extend(at.to_le_bytes());
            index.extend(len.to_le_bytes());
            index.extend(raw.to_le_bytes());
            index.push(*flags);
        }
        crypt(&self.salt, INDEX_ID, &mut index);
        let at = self.offset;
        self.write(&index)?;
        let mut file = self.file.into_inner().map_err(|e| e.to_string())?;
        file.seek(SeekFrom::Start(16)).map_err(|e| e.to_string())?;
        file.write_all(&at.to_le_bytes()).map_err(|e| e.to_string())?;
        file.write_all(&(index.len() as u64).to_le_bytes()).map_err(|e| e.to_string())?;
        Ok(())
    }
}


struct Entry {
    name: String,
    id: u32,
    offset: u64,
    len: u64,
    raw: u64,
    flags: u8,
}

pub struct Pack {
    file: Mutex<std::fs::File>,
    salt: [u8; 8],
    entries: HashMap<String, Entry>,
}

impl Pack {
    pub fn open(path: &Path) -> Result<Pack, String> {
        let bad = |what: &str| format!("{} is not a valid pack ({what})", path.display());
        let mut file = std::fs::File::open(path).map_err(|e| format!("Could not open {}: {e}", path.display()))?;
        let mut header = [0u8; 32];
        file.read_exact(&mut header).map_err(|_| bad("too short"))?;
        if &header[..4] != MAGIC {
            return Err(bad("wrong header"));
        }
        if u32::from_le_bytes(header[4..8].try_into().unwrap()) != VERSION {
            return Err(bad("made by a different RustEZ version"));
        }
        let salt: [u8; 8] = header[8..16].try_into().unwrap();
        let at = u64::from_le_bytes(header[16..24].try_into().unwrap());
        let len = u64::from_le_bytes(header[24..32].try_into().unwrap());
        let mut index = vec![0u8; len as usize];
        file.seek(SeekFrom::Start(at)).map_err(|e| e.to_string())?;
        file.read_exact(&mut index).map_err(|_| bad("index is cut off"))?;
        crypt(&salt, INDEX_ID, &mut index);
        let mut r = &index[..];
        let mut take = |n: usize| -> Result<&[u8], String> {
            if r.len() < n {
                return Err(bad("broken index"));
            }
            let (a, b) = r.split_at(n);
            r = b;
            Ok(a)
        };
        let count = u32::from_le_bytes(take(4)?.try_into().unwrap());
        let mut entries = HashMap::new();
        for id in 0..count {
            let n = u16::from_le_bytes(take(2)?.try_into().unwrap()) as usize;
            let name = String::from_utf8(take(n)?.to_vec()).map_err(|_| bad("bad name"))?;
            let offset = u64::from_le_bytes(take(8)?.try_into().unwrap());
            let len = u64::from_le_bytes(take(8)?.try_into().unwrap());
            let raw = u64::from_le_bytes(take(8)?.try_into().unwrap());
            let flags = take(1)?[0];
            entries.insert(name.to_lowercase(), Entry { name, id, offset, len, raw, flags });
        }
        Ok(Pack { file: Mutex::new(file), salt, entries })
    }

    fn read(&self, e: &Entry) -> std::io::Result<Vec<u8>> {
        let mut data = vec![0u8; e.len as usize];
        {
            let mut f = self.file.lock().unwrap();
            f.seek(SeekFrom::Start(e.offset))?;
            f.read_exact(&mut data)?;
        }
        crypt(&self.salt, e.id, &mut data);
        if e.flags & COMPRESSED != 0 {
            data = miniz_oxide::inflate::decompress_to_vec_with_limit(&data, e.raw as usize)
                .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, format!("{} is damaged", e.name)))?;
        }
        Ok(data)
    }

    pub fn read_file(&self, name: &str) -> std::io::Result<Vec<u8>> {
        match self.entries.get(&name.replace('\\', "/").to_lowercase()) {
            Some(e) => self.read(e),
            None => Err(std::io::Error::new(std::io::ErrorKind::NotFound, format!("{name} is not in the pack"))),
        }
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.values().map(|e| e.name.as_str())
    }
}

static MOUNTED: RwLock<Vec<Pack>> = RwLock::new(Vec::new());

pub fn mount_dir(dir: &Path) -> Vec<String> {
    let mut errors = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else { return errors };
    let mut files: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "pak")).collect();
    files.sort();
    let mut mounted = MOUNTED.write().unwrap();
    for f in files {
        match Pack::open(&f) {
            Ok(p) => mounted.push(p),
            Err(e) => errors.push(e),
        }
    }
    errors
}

fn key(path: &Path) -> Option<String> {
    let p = if path.is_absolute() {
        let cwd = std::env::current_dir().ok()?;
        path.strip_prefix(&cwd).ok()?.to_path_buf()
    } else {
        path.to_path_buf()
    };
    let s = p.to_string_lossy().replace('\\', "/");
    let s = s.trim_start_matches("./").trim_end_matches('/');
    Some(s.to_lowercase())
}

fn packed<T>(path: &Path, f: impl Fn(&Pack, &str) -> Option<T>) -> Option<T> {
    let mounted = MOUNTED.read().unwrap();
    if mounted.is_empty() {
        return None;
    }
    let k = key(path)?;
    mounted.iter().find_map(|p| f(p, &k))
}

pub fn read(path: impl AsRef<Path>) -> std::io::Result<Vec<u8>> {
    let path = path.as_ref();
    if let Some(r) = packed(path, |p, k| p.entries.get(k).map(|e| p.read(e))) {
        return r;
    }
    std::fs::read(path)
}

pub fn read_to_string(path: impl AsRef<Path>) -> std::io::Result<String> {
    String::from_utf8(read(path)?).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

pub fn is_file(path: impl AsRef<Path>) -> bool {
    let path = path.as_ref();
    packed(path, |p, k| p.entries.contains_key(k).then_some(())).is_some() || path.is_file()
}

pub fn is_dir(path: impl AsRef<Path>) -> bool {
    let path = path.as_ref();
    packed(path, |p, k| {
        let prefix = format!("{k}/");
        p.entries.keys().any(|n| n.starts_with(&prefix)).then_some(())
    })
    .is_some()
        || path.is_dir()
}

pub fn list(dir: impl AsRef<Path>) -> Vec<PathBuf> {
    let dir = dir.as_ref();
    let mut out: Vec<PathBuf> = Vec::new();
    if let Some(k) = key(dir) {
        let prefix = format!("{k}/");
        for p in MOUNTED.read().unwrap().iter() {
            for (lower, e) in &p.entries {
                if let Some(rest) = lower.strip_prefix(&prefix) {
                    if !rest.contains('/') {
                        let file = &e.name[e.name.len() - rest.len()..];
                        out.push(dir.join(file));
                    }
                }
            }
        }
    }
    if let Ok(rd) = std::fs::read_dir(dir) {
        out.extend(rd.flatten().map(|e| e.path()).filter(|p| p.is_file()));
    }
    out.sort();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chacha20_matches_the_rfc() {
        let key: Vec<u32> = (0..8u32).map(|i| u32::from_le_bytes([i as u8 * 4, i as u8 * 4 + 1, i as u8 * 4 + 2, i as u8 * 4 + 3])).collect();
        let block = chacha_block(&key.try_into().unwrap(), 1, &[0x0900_0000, 0x4a00_0000, 0]);
        assert_eq!(&block[..8], &[0x10, 0xf1, 0xe7, 0xe4, 0xd1, 0x3b, 0x59, 0x15]);
    }

    #[test]
    fn packs_round_trip() {
        let path = std::env::temp_dir().join("rustez_pack_test.pak");
        let text = "Level ( name: \"x\" ) ".repeat(200);
        let noise: Vec<u8> = (0..5000u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
        let mut w = PackWriter::create(&path).unwrap();
        w.add("Levels/One.ron", text.as_bytes()).unwrap();
        w.add("Textures/a/a_Color.png", &noise).unwrap();
        w.finish().unwrap();
        let raw = std::fs::read(&path).unwrap();
        assert!(!raw.windows(5).any(|w| w == b"Level"), "contents are encrypted");
        let pack = Pack::open(&path).unwrap();
        assert_eq!(pack.read(&pack.entries["levels/one.ron"]).unwrap(), text.as_bytes());
        assert_eq!(pack.read(&pack.entries["textures/a/a_color.png"]).unwrap(), noise);
        assert!(raw.len() < text.len() + noise.len() - 2000, "text is compressed");
        let _ = std::fs::remove_file(&path);
    }
}
