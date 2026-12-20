use super::{super::asset::DEFAULT_FONT_BYTES, TextError};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Seek};
use std::sync::{Arc, OnceLock};
use ttf_parser::{Face, Tag};

pub const MAX_FONT_BYTES: usize = 64 * 1024 * 1024;
pub(super) const MAX_AXES: usize = 63;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FontSpec {
    pub path: Option<String>,
    pub face_index: u32,
    pub variations: Vec<(String, f64)>,
}

#[derive(Clone, Debug, Eq, PartialEq, Hash, Ord, PartialOrd, Serialize)]
pub struct FontKey {
    pub digest: [u8; 32],
    pub face_index: u32,
    // Sorted tag and design value (IEEE-754 bits), including defaults.
    pub axes: Vec<([u8; 4], u32)>,
}

#[derive(Clone)]
pub struct FontInstance {
    key: FontKey,
    bytes: Arc<[u8]>,
}

impl std::fmt::Debug for FontInstance {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FontInstance").field("key", &self.key).finish()
    }
}

// Match bytes on the open descriptor. File name, inode and timestamps cannot
// establish the identity of a font replaced in place between requests.
fn same_file(file: &mut File, bytes: &[u8]) -> std::io::Result<bool> {
    let mut buffer = [0; 32 * 1024];
    for expected in bytes.chunks(buffer.len()) {
        let block = &mut buffer[..expected.len()];
        file.read_exact(block)?;
        if block != expected {
            return Ok(false);
        }
    }
    Ok(file.read(&mut buffer[..1])? == 0)
}

type Snapshot = (Arc<[u8]>, [u8; 32]);

fn read_font(path: &str, previous: Option<&FontInstance>) -> Result<Snapshot, TextError> {
    let io = |e: std::io::Error| TextError::new("FONT_IO", e.to_string());
    let mut file = File::open(path).map_err(io)?;
    let metadata = file.metadata().map_err(io)?;
    if !metadata.is_file() || metadata.len() > MAX_FONT_BYTES as u64 {
        return Err(TextError::new("FONT_IO", "expected a regular font file up to 64 MiB"));
    }
    if let Some(old) = previous.filter(|f| f.bytes.len() as u64 == metadata.len()) {
        if same_file(&mut file, &old.bytes).map_err(io)? {
            return Ok((old.bytes.clone(), old.key.digest));
        }
        file.rewind().map_err(io)?;
    }
    let mut buf = Vec::with_capacity(metadata.len() as usize);
    file.take(MAX_FONT_BYTES as u64 + 1).read_to_end(&mut buf).map_err(io)?;
    if buf.len() > MAX_FONT_BYTES {
        return Err(TextError::limit("font bytes"));
    }
    let digest = Sha256::digest(&buf).into();
    Ok((buf.into(), digest))
}

pub(super) fn tag(s: &str) -> Option<[u8; 4]> {
    let bytes: [u8; 4] = s.as_bytes().try_into().ok()?;
    (bytes[0] != b' ' && bytes.iter().all(|c| (32..=126).contains(c))).then_some(bytes)
}

fn axes(face: &Face<'_>, requested: &[(String, f64)]) -> Result<Vec<([u8; 4], u32)>, TextError> {
    let invalid = || TextError::new("INVALID_FONT_AXIS", "unknown, repeated or invalid axis or design coordinate");
    if requested.len() > MAX_AXES || usize::from(face.variation_axes().len()) > MAX_AXES {
        return Err(TextError::limit("variation axes"));
    }
    let mut values = std::collections::BTreeMap::new();
    for (name, value) in requested {
        if !value.is_finite() || values.insert(tag(name).ok_or_else(invalid)?, *value).is_some() {
            return Err(invalid());
        }
    }
    let mut result = Vec::new();
    for axis in face.variation_axes() {
        let name = axis.tag.to_bytes();
        let v = values.remove(&name).unwrap_or(f64::from(axis.def_value));
        if !(f64::from(axis.min_value)..=f64::from(axis.max_value)).contains(&v) {
            return Err(invalid());
        }
        result.push((name, if v == 0. { 0 } else { (v as f32).to_bits() }));
    }
    result.sort_unstable();
    if !values.is_empty() || result.windows(2).any(|p| p[0].0 == p[1].0) {
        return Err(invalid());
    }
    Ok(result)
}

impl FontInstance {
    pub fn load(spec: &FontSpec) -> Result<Self, TextError> {
        Self::load_reusing(spec, None)
    }

    pub fn load_reusing(spec: &FontSpec, previous: Option<&Self>) -> Result<Self, TextError> {
        static BUNDLED: OnceLock<Snapshot> = OnceLock::new();
        let (bytes, digest) = match &spec.path {
            None => BUNDLED
                .get_or_init(|| (Arc::from(DEFAULT_FONT_BYTES), Sha256::digest(DEFAULT_FONT_BYTES).into()))
                .clone(),
            Some(path) => read_font(path, previous)?,
        };
        let face_index = spec.face_index;
        if face_index >= ttf_parser::fonts_in_collection(&bytes).unwrap_or(1) {
            return Err(TextError::new("INVALID_FONT_FACE", format!("face {face_index} does not exist")));
        }
        let face = Face::parse(&bytes, face_index).map_err(|_| TextError::new("INVALID_FONT", "invalid font data"))?;
        let axes = axes(&face, &spec.variations)?;
        let key = FontKey { digest, face_index, axes };
        Ok(Self { key, bytes })
    }

    pub fn key(&self) -> &FontKey {
        &self.key
    }

    pub fn bytes(&self) -> &Arc<[u8]> {
        &self.bytes
    }

    pub fn short_id(&self) -> String {
        format!("{:02x?}/{}:{:?}", &self.key.digest[..5], self.key.face_index, self.key.axes)
    }

    pub fn face(&self) -> Result<Face<'_>, TextError> {
        let mut face = Face::parse(&self.bytes, self.key.face_index)
            .map_err(|_| TextError::new("INVALID_FONT", "invalid font face"))?;
        for (name, bits) in &self.key.axes {
            face.set_variation(Tag::from_bytes(name), f32::from_bits(*bits))
                .ok_or_else(|| TextError::new("INVALID_FONT_AXIS", "cannot apply design coordinate"))?;
        }
        Ok(face)
    }
}

impl FontKey {
    pub fn fingerprint(&self) -> [u8; 32] {
        let mut hash = Sha256::new();
        hash.update(self.digest);
        hash.update(self.face_index.to_be_bytes());
        for (tag, value) in &self.axes {
            hash.update(tag);
            hash.update(value.to_be_bytes());
        }
        hash.finalize().into()
    }
}

impl FontInstance {
    pub fn share_bytes(mut self, other: Option<&Self>) -> Self {
        if let Some(f) = other.filter(|f| f.key.digest == self.key.digest) {
            self.bytes = f.bytes.clone();
        }
        self
    }
}
