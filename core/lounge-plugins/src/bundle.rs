//! `.lgp` bundles: a zip with `manifest.json`, `plugin.wasm`, `publisher.pub` (Ed25519 public
//! key, 32 bytes or 64 hex chars) and `signature.sig` (64 bytes or 128 hex chars) over
//! [`Bundle::signed_bytes`]. The publisher key is pinned on first install; an update whose key
//! differs is refused by the installer. Pictures the plugin carries are under `assets/`, each
//! held to the hash the signed manifest lists for it.

use crate::api::{self, Manifest};
use crate::{PluginError, Result};
use sha2::Digest;
use lounge_words::t;
use ed25519_dalek::{Signature, VerifyingKey};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

const MAGIC: &[u8] = b"lounge-plugin-v1\0";
/// Most files a bundle may list: the four it needs and the pictures it may carry, with a few to spare.
const MAX_ENTRIES: u16 = 16 + api::MAX_ASSETS as u16;

pub struct Bundle {
    pub manifest: Manifest,
    pub manifest_json: Vec<u8>,
    pub wasm: Vec<u8>,
    pub publisher: [u8; 32],
    pub signature: [u8; 64],
    /// The pictures the manifest lists, each by its name, with bytes that hash as listed.
    pub assets: Vec<(String, Vec<u8>)>,
}

impl Bundle {
    pub fn read(path: &Path) -> Result<Bundle> {
        let mut file = std::fs::File::open(path)?;
        // Opening a zip builds a record for every file its directory lists, so a small upload
        // listing hundreds of thousands is turned away first.
        if lists_too_many(&mut file)? {
            // Translators: fills {reason} in "This file isn't a plugin Lounge can install: {reason}."
            return Err(PluginError::Bundle(t!("it lists too many files")));
        }
        let mut zip = zip::ZipArchive::new(file).map_err(|e| PluginError::Bundle(e.to_string()))?;
        let manifest_json = entry(&mut zip, "manifest.json", 256 * 1024)?;
        let wasm = entry(&mut zip, "plugin.wasm", 16 * 1024 * 1024)?;
        let publisher = key_bytes::<32>(&entry(&mut zip, "publisher.pub", 256)?, "publisher.pub")?;
        let signature = key_bytes::<64>(&entry(&mut zip, "signature.sig", 256)?, "signature.sig")?;
        let manifest: Manifest = serde_json::from_slice(&manifest_json)?;
        manifest.validate().map_err(PluginError::Manifest)?;
        // Only what the manifest lists is read, and only as the bytes it was signed with.
        let mut assets = Vec::new();
        let mut carried = 0;
        for (name, hash) in &manifest.assets {
            let file = format!("assets/{name}");
            let bytes = entry(&mut zip, &file, api::MAX_ASSET_BYTES)?;
            carried += bytes.len();
            if hex::encode(sha2::Sha256::digest(&bytes)) != *hash {
                // Translators: {file} names a file inside the plugin. Fills {reason} in "This file isn't a plugin Lounge can install: {reason}."
                return Err(PluginError::Bundle(t!("{file} is malformed", file = file)));
            }
            if carried > api::MAX_ASSETS_BYTES {
                // Translators: {file} names a file inside the plugin. Fills {reason} in "This file isn't a plugin Lounge can install: {reason}."
                return Err(PluginError::Bundle(t!("{file} is too large", file = "assets")));
            }
            assets.push((name.clone(), bytes));
        }
        Ok(Bundle { manifest, manifest_json, wasm, publisher, signature, assets })
    }

    /// Verify the Ed25519 signature over the manifest and module.
    pub fn verify(&self) -> Result<()> {
        let key = VerifyingKey::from_bytes(&self.publisher).map_err(|_| PluginError::Signature)?;
        let sig = Signature::from_bytes(&self.signature);
        // Strict: no weak keys or signatures that other verifiers would read differently.
        key.verify_strict(&Self::signed_bytes(&self.manifest_json, &self.wasm), &sig)
            .map_err(|_| PluginError::Signature)
    }

    /// The bytes a publisher signs: a magic prefix, then the length-prefixed manifest and module.
    pub fn signed_bytes(manifest_json: &[u8], wasm: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(MAGIC.len() + 16 + manifest_json.len() + wasm.len());
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&(manifest_json.len() as u64).to_le_bytes());
        out.extend_from_slice(manifest_json);
        out.extend_from_slice(&(wasm.len() as u64).to_le_bytes());
        out.extend_from_slice(wasm);
        out
    }

    pub fn publisher_hex(&self) -> String {
        hex::encode(self.publisher)
    }

    /// Write a bundle that carries no pictures.
    pub fn write(path: &Path, manifest_json: &[u8], wasm: &[u8], publisher: &[u8; 32], signature: &[u8; 64]) -> Result<()> {
        Self::write_with(path, manifest_json, wasm, &[], publisher, signature)
    }

    /// Write a bundle with the pictures its manifest lists; used by the `lgp` tool.
    pub fn write_with(path: &Path, manifest_json: &[u8], wasm: &[u8], assets: &[(String, Vec<u8>)], publisher: &[u8; 32], signature: &[u8; 64]) -> Result<()> {
        let file = std::fs::File::create(path)?;
        let mut zip = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        let z = |e: zip::result::ZipError| PluginError::Bundle(e.to_string());
        zip.start_file("manifest.json", opts).map_err(z)?;
        zip.write_all(manifest_json)?;
        zip.start_file("plugin.wasm", opts).map_err(z)?;
        zip.write_all(wasm)?;
        zip.start_file("publisher.pub", stored).map_err(z)?;
        zip.write_all(hex::encode(publisher).as_bytes())?;
        zip.start_file("signature.sig", stored).map_err(z)?;
        zip.write_all(hex::encode(signature).as_bytes())?;
        // A picture is packed already, so it is stored as it is.
        for (name, bytes) in assets {
            zip.start_file(format!("assets/{name}"), stored).map_err(z)?;
            zip.write_all(bytes)?;
        }
        zip.finish().map_err(z)?;
        Ok(())
    }
}

fn entry(zip: &mut zip::ZipArchive<std::fs::File>, name: &str, max: usize) -> Result<Vec<u8>> {
    // Translators: {file} names a file inside the plugin. Fills {reason} in "This file isn't a plugin Lounge can install: {reason}."
    let missing = |_| PluginError::Bundle(t!("{file} is missing", file = name));
    // Translators: {file} names a file inside the plugin. Fills {reason} in "This file isn't a plugin Lounge can install: {reason}."
    let too_large = || PluginError::Bundle(t!("{file} is too large", file = name));
    let mut f = zip.by_name(name).map_err(missing)?;
    if f.size() as usize > max {
        return Err(too_large());
    }
    let mut buf = Vec::with_capacity((f.size() as usize).min(max));
    f.by_ref().take(max as u64 + 1).read_to_end(&mut buf)?;
    if buf.len() > max {
        return Err(too_large());
    }
    Ok(buf)
}

fn key_bytes<const N: usize>(raw: &[u8], what: &str) -> Result<[u8; N]> {
    // Translators: {file} names a file inside the plugin. Fills {reason} in "This file isn't a plugin Lounge can install: {reason}."
    let malformed = || PluginError::Bundle(t!("{file} is malformed", file = what));
    let bytes: Vec<u8> = if raw.len() == N {
        raw.to_vec()
    } else {
        let text = std::str::from_utf8(raw).map_err(|_| malformed())?;
        hex::decode(text.trim()).map_err(|_| malformed())?
    };
    // Translators: {file} names a file inside the plugin. Fills {reason} in "This file isn't a plugin Lounge can install: {reason}."
    bytes.try_into().map_err(|_| PluginError::Bundle(t!("{file} has the wrong length", file = what)))
}

/// How far back from the end of a file an end record is looked for, which is further than the
/// zip reader itself looks.
const TAIL: u64 = 128 * 1024;

/// Whether a zip's end declares more files than a plugin may hold. Every record the reader
/// could take for the end is looked at, so that a small count written beside the real one does
/// not hide it. An archive in the zip64 form, which can count past any limit, is refused too.
fn lists_too_many(file: &mut std::fs::File) -> Result<bool> {
    let len = file.metadata()?.len();
    let tail = len.min(TAIL);
    file.seek(SeekFrom::End(-(tail as i64)))?;
    let mut buf = vec![0u8; tail as usize];
    file.read_exact(&mut buf)?;
    file.seek(SeekFrom::Start(0))?;
    let (mut ends, mut too_many) = (0, false);
    for at in 0..buf.len().saturating_sub(21) {
        if buf[at..at + 4] != [0x50, 0x4b, 0x05, 0x06] {
            continue;
        }
        let short = |from: usize| u16::from_le_bytes([buf[at + from], buf[at + from + 1]]);
        let long = |from: usize| u32::from_le_bytes([buf[at + from], buf[at + from + 1], buf[at + from + 2], buf[at + from + 3]]);
        // The reader takes a record whose comment ends within the file, whatever follows it.
        if at + 22 + usize::from(short(20)) > buf.len() {
            continue;
        }
        ends += 1;
        let files = short(8).max(short(10));
        let zip64 = files == u16::MAX || long(12) == u32::MAX || long(16) == u32::MAX;
        // A record that puts its directory after itself is one the reader passes over.
        let placed = u64::from(long(16)) < len - tail + at as u64;
        too_many |= zip64 || (files > MAX_ENTRIES && placed);
    }
    if ends == 0 {
        // Translators: fills {reason} in "This file isn't a plugin Lounge can install: {reason}."
        return Err(PluginError::Bundle(t!("it is not a zip file")));
    }
    Ok(too_many)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    #[test]
    fn bundle_roundtrip_and_tamper() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.lgp");
        let key = SigningKey::from_bytes(&[7u8; 32]);
        let manifest = br#"{"id":"tv.lounge.test","name":"Test","version":"1"}"#;
        let wasm = b"\0asm\x01\0\0\0";
        let sig = key.sign(&Bundle::signed_bytes(manifest, wasm));
        Bundle::write(&path, manifest, wasm, key.verifying_key().as_bytes(), &sig.to_bytes()).unwrap();
        let b = Bundle::read(&path).unwrap();
        assert_eq!(b.manifest.id, "tv.lounge.test");
        b.verify().unwrap();

        let mut tampered = Bundle::read(&path).unwrap();
        tampered.wasm.push(0);
        assert!(matches!(tampered.verify(), Err(PluginError::Signature)));
    }

    /// Writes a bundle whose manifest lists `listed`, each by name with the bytes it says it
    /// has, and whose zip holds `packed`.
    fn carrying(dir: &Path, listed: &[(&str, &[u8])], packed: &[(&str, &[u8])]) -> std::path::PathBuf {
        let path = dir.join("art.lgp");
        let key = SigningKey::from_bytes(&[7u8; 32]);
        let assets: std::collections::BTreeMap<String, String> = listed.iter().map(|(name, bytes)| (name.to_string(), hex::encode(sha2::Sha256::digest(bytes)))).collect();
        let manifest = serde_json::to_vec(&serde_json::json!({"id": "tv.lounge.art", "name": "Art", "version": "1", "assets": assets})).unwrap();
        let wasm = b"\0asm\x01\0\0\0";
        let sig = key.sign(&Bundle::signed_bytes(&manifest, wasm));
        let packed: Vec<(String, Vec<u8>)> = packed.iter().map(|(name, bytes)| (name.to_string(), bytes.to_vec())).collect();
        Bundle::write_with(&path, &manifest, wasm, &packed, key.verifying_key().as_bytes(), &sig.to_bytes()).unwrap();
        path
    }

    #[test]
    fn a_bundle_carries_the_pictures_its_manifest_lists_and_no_others() {
        let dir = tempfile::tempdir().unwrap();
        let (sun, rain): (&[u8], &[u8]) = (b"sun's bytes", b"rain's bytes");
        // A file the manifest does not list is not read, since nothing signed vouches for it.
        let b = Bundle::read(&carrying(dir.path(), &[("sun.png", sun), ("rain.png", rain)], &[("sun.png", sun), ("rain.png", rain), ("stray.png", b"x")])).unwrap();
        b.verify().unwrap();
        assert_eq!(b.assets, [("rain.png".to_string(), rain.to_vec()), ("sun.png".to_string(), sun.to_vec())]);
        let refused = |listed: &[(&str, &[u8])], packed: &[(&str, &[u8])]| match Bundle::read(&carrying(dir.path(), listed, packed)) {
            Err(PluginError::Bundle(why)) => why,
            _ => panic!("the bundle was read"),
        };
        // One swapped for other bytes, or left out, stops the install.
        assert!(refused(&[("sun.png", sun)], &[("sun.png", rain)]).contains("assets/sun.png is malformed"));
        assert!(refused(&[("sun.png", sun)], &[]).contains("assets/sun.png is missing"));
        // Each has a size it may be, and so do all of them together.
        let large = vec![7u8; api::MAX_ASSET_BYTES + 1];
        assert!(refused(&[("big.png", &large)], &[("big.png", &large)]).contains("assets/big.png is too large"));
        let full = vec![7u8; api::MAX_ASSET_BYTES];
        let many: Vec<(String, Vec<u8>)> = (0..9).map(|n| (format!("p{n}.png"), [full.as_slice(), &[n]].concat()[1..].to_vec())).collect();
        let many: Vec<(&str, &[u8])> = many.iter().map(|(name, bytes)| (name.as_str(), bytes.as_slice())).collect();
        assert!(refused(&many, &many).contains("assets is too large"));
    }

    #[test]
    fn a_bundle_listing_too_many_files_is_refused_before_it_is_opened() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("many.lgp");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        for i in 0..MAX_ENTRIES + 4 {
            zip.start_file(format!("f{i}"), zip::write::SimpleFileOptions::default()).unwrap();
        }
        zip.finish().unwrap();
        assert!(matches!(Bundle::read(&path), Err(PluginError::Bundle(e)) if e.contains("too many")));

        // A record listing one file does not hide it, written into the real one's comment or after it.
        let many = std::fs::read(&path).unwrap();
        let one_file = |directory_at: u32| {
            let mut record = vec![0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0, 1, 0, 1, 0, 0, 0, 0, 0];
            record.extend(directory_at.to_le_bytes());
            record.extend([0, 0]);
            record
        };
        let refused = |bytes: &[u8]| {
            std::fs::write(&path, bytes).unwrap();
            matches!(Bundle::read(&path), Err(PluginError::Bundle(e)) if e.contains("too many"))
        };
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        for i in 0..MAX_ENTRIES + 4 {
            zip.start_file(format!("f{i}"), zip::write::SimpleFileOptions::default()).unwrap();
        }
        zip.set_raw_comment(one_file(0).into_boxed_slice()).unwrap();
        zip.finish().unwrap();
        assert!(matches!(Bundle::read(&path), Err(PluginError::Bundle(e)) if e.contains("too many")));
        assert!(refused(&[many.clone(), one_file(0xffff_fffe)].concat()));
        // Nor does a long run of other bytes after the real record.
        assert!(refused(&[many.clone(), vec![0; 66_000]].concat()));
        // A record that leaves the count to the zip64 form is refused whatever it says itself.
        assert!(refused(&[vec![0; 64], one_file(0xffff_ffff)].concat()));

        // A sound bundle with a stray byte after its end is still read as far as its files.
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        zip.start_file("manifest.json", zip::write::SimpleFileOptions::default()).unwrap();
        zip.finish().unwrap();
        let sound = std::fs::read(&path).unwrap();
        std::fs::write(&path, [sound, vec![0]].concat()).unwrap();
        assert!(matches!(Bundle::read(&path), Err(e) if !e.to_string().contains("too many") && !e.to_string().contains("not a zip")));
    }
}
