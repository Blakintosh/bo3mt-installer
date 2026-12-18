//! The fixed footer after a setup exe's payload: magic, the payload's offset and length, and its SHA-256.
//!
//! ```text
//! exe bytes | payload (zip) | magic[16] | offset u64 LE | length u64 LE | sha256[32]
//! ```
//!
//! The footer is the file's last 64 bytes. Authenticode signing after bundling appends a certificate table (aligned
//! to 8 bytes), so the footer is also looked for just before that table.

use sha2::{Digest, Sha256};

/// Written after every payload since the BO3 Mod Tools Setup rename (padded with a NUL to 16 bytes).
pub const MAGIC: [u8; 16] = *b"bo3mt.bundle/0\n\0";
/// The magic setups were sealed with before the rename. Still read, so an existing `<id>-setup.exe` opens.
pub const LEGACY_MAGIC: [u8; 16] = *b"gscode.bundle/0\n";
pub const LEN: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Footer {
    pub offset: u64,
    pub length: u64,
    pub sha256: [u8; 32],
}

impl Footer {
    pub fn for_payload(offset: u64, payload: &[u8]) -> Self {
        Self { offset, length: payload.len() as u64, sha256: Sha256::digest(payload).into() }
    }

    pub fn encode(&self) -> [u8; LEN] {
        let mut out = [0u8; LEN];
        out[..16].copy_from_slice(&MAGIC);
        out[16..24].copy_from_slice(&self.offset.to_le_bytes());
        out[24..32].copy_from_slice(&self.length.to_le_bytes());
        out[32..].copy_from_slice(&self.sha256);
        out
    }

    /// `None` unless `bytes` is exactly a footer.
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let bytes: &[u8; LEN] = bytes.try_into().ok()?;
        if bytes[..16] != MAGIC && bytes[..16] != LEGACY_MAGIC {
            return None;
        }
        Some(Self {
            offset: u64::from_le_bytes(bytes[16..24].try_into().ok()?),
            length: u64::from_le_bytes(bytes[24..32].try_into().ok()?),
            sha256: bytes[32..].try_into().ok()?,
        })
    }
}

/// The footer of `image`, a whole exe, and the payload it points at; `None` if it carries no bundle. The footer must
/// sit right after the payload it describes.
pub fn locate(image: &[u8]) -> Option<(Footer, &[u8])> {
    ends(image).into_iter().find_map(|end| {
        let start = end.checked_sub(LEN)?;
        let footer = Footer::decode(&image[start..end])?;
        let offset = usize::try_from(footer.offset).ok()?;
        let length = usize::try_from(footer.length).ok()?;
        (offset.checked_add(length)? == start).then(|| (footer, &image[offset..start]))
    })
}

/// Where a footer may end: the end of the file, or the start of a trailing certificate table less its padding.
fn ends(image: &[u8]) -> Vec<usize> {
    let mut ends = vec![image.len()];
    if let Some(table) = certificate_table(image) {
        let zeros = image[..table].iter().rev().take(7).take_while(|b| **b == 0).count();
        ends.extend((0..=zeros).map(|pad| table - pad));
    }
    ends
}

/// The file offset of a PE's certificate table, when it runs to the end of the file.
fn certificate_table(image: &[u8]) -> Option<usize> {
    let u16_at = |at: usize| Some(u16::from_le_bytes(image.get(at..at + 2)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_le_bytes(image.get(at..at + 4)?.try_into().ok()?));
    if image.get(..2)? != b"MZ" {
        return None;
    }
    let pe = usize::try_from(u32_at(0x3c)?).ok()?;
    if image.get(pe..pe + 4)? != b"PE\0\0" {
        return None;
    }
    let optional = pe + 24;
    // Data directory 4 (security) holds a file offset, not an RVA.
    let directories = match u16_at(optional)? {
        0x10b => optional + 96,
        0x20b => optional + 112,
        _ => return None,
    };
    let offset = usize::try_from(u32_at(directories + 4 * 8)?).ok()?;
    let size = usize::try_from(u32_at(directories + 4 * 8 + 4)?).ok()?;
    (offset != 0 && offset.checked_add(size)? == image.len()).then_some(offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bundled(exe: &[u8], payload: &[u8]) -> Vec<u8> {
        let mut out = exe.to_vec();
        out.extend_from_slice(payload);
        out.extend_from_slice(&Footer::for_payload(exe.len() as u64, payload).encode());
        out
    }

    #[test]
    fn a_footer_round_trips() {
        let footer = Footer { offset: 0x0123_4567_89ab, length: 42, sha256: [7; 32] };
        assert_eq!(Footer::decode(&footer.encode()), Some(footer));
    }

    #[test]
    fn a_footer_is_found_after_its_payload() {
        let image = bundled(b"MZ not really an exe", b"the payload");
        let (footer, payload) = locate(&image).unwrap();
        assert_eq!(payload, b"the payload");
        assert_eq!(footer.offset, 20);
        assert_eq!(footer.sha256, <[u8; 32]>::from(Sha256::digest(b"the payload")));
    }

    #[test]
    fn a_footer_is_written_with_the_bo3mt_magic() {
        let footer = Footer::for_payload(3, b"x").encode();
        assert_eq!(&footer[..16], b"bo3mt.bundle/0\n\0");
    }

    #[test]
    fn a_legacy_gscode_footer_still_reads() {
        let mut image = bundled(b"exe", b"sealed before the rename");
        let at = image.len() - LEN;
        image[at..at + 16].copy_from_slice(&LEGACY_MAGIC);
        let (_, payload) = locate(&image).unwrap();
        assert_eq!(payload, b"sealed before the rename");
    }

    #[test]
    fn a_plain_exe_has_no_footer() {
        assert_eq!(locate(b"MZ just an exe, long enough to hold a footer's worth of bytes, and then some more"), None);
        assert_eq!(locate(b""), None);
    }

    #[test]
    fn a_footer_that_points_elsewhere_is_not_a_bundle() {
        let mut image = bundled(b"exe", b"payload");
        let at = image.len() - LEN;
        let mut footer = Footer::decode(&image[at..]).unwrap();
        footer.length += 1;
        image[at..].copy_from_slice(&footer.encode());
        assert_eq!(locate(&image), None);
    }

    #[test]
    fn a_footer_is_found_before_a_certificate_table() {
        // A minimal PE32+ header: e_lfanew at 0x3c, then the signature and an optional header magic.
        let mut exe = vec![0u8; 0x200];
        exe[..2].copy_from_slice(b"MZ");
        exe[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        exe[0x80..0x84].copy_from_slice(b"PE\0\0");
        exe[0x98..0x9a].copy_from_slice(&0x20bu16.to_le_bytes());
        let mut image = bundled(&exe, b"signed later");
        image.extend_from_slice(&[0, 0, 0]); // alignment to 8
        let table = image.len();
        image.extend_from_slice(&[0xAA; 24]);
        let security = 0x98 + 112 + 4 * 8;
        image[security..security + 4].copy_from_slice(&(table as u32).to_le_bytes());
        image[security + 4..security + 8].copy_from_slice(&24u32.to_le_bytes());
        let (_, payload) = locate(&image).unwrap();
        assert_eq!(payload, b"signed later");
    }
}
