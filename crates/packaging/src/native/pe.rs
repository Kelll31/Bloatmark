//! Portable reader for the standard PE32/PE32+ RT_VERSION resource.
//! A non-Windows build must not turn a versioned key file into an
//! unversioned one. Reject ambiguous resources instead of choosing a locale.
use super::mismatch;
use crate::{Error, Result};

fn invalid() -> Error {
    mismatch("invalid or ambiguous PE version resource")
}

fn span(data: &[u8], offset: usize, len: usize) -> Result<&[u8]> {
    data.get(offset..)
        .and_then(|d| d.get(..len))
        .ok_or_else(invalid)
}

fn word(data: &[u8], offset: usize) -> Result<u16> {
    let v = span(data, offset, 2)?;
    Ok(u16::from_le_bytes([v[0], v[1]]))
}

fn dword(data: &[u8], offset: usize) -> Result<u32> {
    let v = span(data, offset, 4)?;
    Ok(u32::from_le_bytes([v[0], v[1], v[2], v[3]]))
}

// Translate a resource RVA only when the complete range is backed by one
// section's raw bytes. Zero-filled virtual space cannot contain metadata.
fn resource<'a>(data: &'a [u8], sections: &[u8], rva: u32, size: u32) -> Result<&'a [u8]> {
    let mut found = None;
    for section in sections.as_chunks::<40>().0 {
        let Some(delta) = rva.checked_sub(dword(section, 12)?) else {
            continue;
        };
        if delta.checked_add(size).ok_or_else(invalid)? > dword(section, 16)? {
            continue;
        }
        let offset = dword(section, 20)?.checked_add(delta).ok_or_else(invalid)?;
        let bytes = span(data, offset as usize, size as usize)?;
        if found.replace(bytes).is_some() {
            return Err(invalid());
        }
    }
    found.ok_or_else(invalid)
}

const DIRECTORY: u32 = 0x8000_0000;

fn entries(table: &[u8], directory: u32) -> Result<&[u8]> {
    if directory & DIRECTORY == 0 {
        return Err(invalid());
    }
    let dir = table
        .get((directory & !DIRECTORY) as usize..)
        .ok_or_else(invalid)?;
    let count = usize::from(word(dir, 12)?) + usize::from(word(dir, 14)?);
    span(dir, 16, count * 8)
}

fn one(table: &[u8], directory: u32) -> Result<u32> {
    let entry = entries(table, directory)?;
    if entry.len() != 8 || dword(entry, 0)? > u32::from(u16::MAX) {
        return Err(invalid());
    }
    dword(entry, 4)
}

pub(super) fn read(data: &[u8]) -> Result<Option<(String, String)>> {
    if !data.starts_with(b"MZ") || data.len() < 64 {
        return Ok(None);
    }
    let dos_end = dword(data, 60)? as usize;
    let Some(pe) = data.get(dos_end..).and_then(|d| d.strip_prefix(b"PE\0\0")) else {
        return Ok(None);
    };
    let optional = span(pe, 20, usize::from(word(pe, 16)?))?;
    let dirs = match word(optional, 0)? {
        0x10b => 96,
        0x20b => 112,
        _ => return Err(invalid()),
    };
    if dword(optional, dirs - 4)? < 3 {
        return Ok(None);
    }
    let rva = dword(optional, dirs + 16)?;
    let size = dword(optional, dirs + 20)?;
    match (rva, size) {
        (0, 0) => return Ok(None),
        (0, _) | (_, 0) => return Err(invalid()),
        _ => {}
    }
    let sections = span(pe, 20 + optional.len(), usize::from(word(pe, 2)?) * 40)?;
    let table = resource(data, sections, rva, size)?;
    let mut version = None;
    for entry in entries(table, DIRECTORY)?.as_chunks::<8>().0 {
        if dword(entry, 0)? == 16 && version.replace(dword(entry, 4)?).is_some() {
            return Err(invalid());
        }
    }
    let Some(ty) = version else {
        return Ok(None);
    };
    let leaf = one(table, one(table, ty)?)?;
    if leaf & DIRECTORY != 0 {
        return Err(invalid());
    }
    let entry = span(table, leaf as usize, 16)?;
    let data = resource(data, sections, dword(entry, 0)?, dword(entry, 4)?)?;
    parse_version(data).map(Some)
}

struct Block<'a> {
    key: &'a [u8],
    value: &'a [u8],
    children: &'a [u8],
}

impl Block<'_> {
    fn named(&self, name: &str) -> bool {
        self.key
            .iter()
            .copied()
            .eq(name.encode_utf16().flat_map(u16::to_le_bytes))
    }
}

// VS_VERSIONINFO and its children are WORD-prefixed, DWORD-aligned blocks.
// No recursion or unbounded string allocation is needed.
fn next<'a>(data: &mut &'a [u8]) -> Result<Block<'a>> {
    let input = *data;
    let len = usize::from(word(input, 0)?);
    let raw = span(input, 0, len)?;
    let kind = word(raw, 4)?;
    if kind > 1 {
        return Err(invalid());
    }
    let key_len = raw[6..]
        .as_chunks::<2>()
        .0
        .iter()
        .position(|s| *s == [0, 0])
        .ok_or_else(invalid)?
        * 2;
    let value_start = (8 + key_len).next_multiple_of(4);
    let value_size = usize::from(word(raw, 2)?) * (1 + usize::from(kind));
    let value = span(raw, value_start, value_size)?;
    let children = raw
        .get((value_start + value_size).next_multiple_of(4)..)
        .unwrap_or_default();
    *data = input.get(len.next_multiple_of(4)..).unwrap_or_default();
    Ok(Block {
        key: &raw[6..6 + key_len],
        value,
        children,
    })
}

fn parse_version(mut data: &[u8]) -> Result<(String, String)> {
    let mut root = next(&mut data)?;
    if !root.named("VS_VERSION_INFO")
        || root.value.len() != 52
        || dword(root.value, 0)? != 0xFEEF_04BD
    {
        return Err(invalid());
    }
    let ms = dword(root.value, 8)?;
    let ls = dword(root.value, 12)?;
    let version = format!("{}.{}.{}.{}", ms >> 16, ms & 0xffff, ls >> 16, ls & 0xffff);
    let mut language = None;
    while !root.children.is_empty() {
        let mut group = next(&mut root.children)?;
        if group.named("VarFileInfo") {
            while !group.children.is_empty() {
                let item = next(&mut group.children)?;
                if !item.named("Translation") || item.value.len() != 4 || language.is_some() {
                    return Err(invalid());
                }
                language = Some(word(item.value, 0)?.to_string());
            }
        }
    }
    Ok((version, language.unwrap_or_default()))
}

// A data-only x64 image with a single .rsrc section. Its fixed file version
// intentionally differs from both its ProductVersion and the MSI version.
#[cfg(test)]
pub(super) fn fixture() -> Vec<u8> {
    fn w(buf: &mut [u8], at: usize, n: u16) {
        buf[at..at + 2].copy_from_slice(&n.to_le_bytes());
    }
    fn d(buf: &mut [u8], at: usize, n: u32) {
        buf[at..at + 4].copy_from_slice(&n.to_le_bytes());
    }
    fn label(buf: &mut [u8], at: usize, name: &str) {
        for (i, code) in name.encode_utf16().enumerate() {
            w(buf, at + 6 + i * 2, code);
        }
    }

    let mut image = vec![0u8; 1024];
    image[..2].copy_from_slice(b"MZ");
    d(&mut image, 60, 128);
    image[128..132].copy_from_slice(b"PE\0\0");
    let header = &mut image[132..];
    w(header, 0, 0x8664);
    w(header, 2, 1);
    w(header, 16, 240);
    w(header, 18, 0x22);
    let opt = &mut header[20..];
    w(opt, 0, 0x20b);
    d(opt, 8, 512);
    d(opt, 24, 0x4000_0000);
    d(opt, 28, 1);
    d(opt, 32, 4096);
    d(opt, 36, 512);
    w(opt, 40, 6);
    w(opt, 48, 6);
    d(opt, 56, 8192);
    d(opt, 60, 512);
    w(opt, 68, 3);
    d(opt, 108, 16);
    d(opt, 128, 4096);
    d(opt, 132, 256);
    let section = &mut opt[240..];
    section[..5].copy_from_slice(b".rsrc");
    d(section, 8, 256);
    d(section, 12, 4096);
    d(section, 16, 512);
    d(section, 20, 512);
    d(section, 36, 0x4000_0040);
    let r = &mut image[512..];
    for (at, id, child) in [
        (0, 16, DIRECTORY | 24),
        (24, 1, DIRECTORY | 48),
        (48, 1033, 72),
    ] {
        w(r, at + 14, 1);
        d(r, at + 16, id);
        d(r, at + 20, child);
    }
    d(r, 72, 4096 + 96);
    d(r, 76, 160);
    let info = &mut r[96..];
    w(info, 0, 160);
    w(info, 2, 52);
    label(info, 0, "VS_VERSION_INFO");
    d(info, 40, 0xFEEF_04BD);
    d(info, 44, 0x1_0000);
    d(info, 48, (7 << 16) | 12);
    d(info, 52, (345 << 16) | 6);
    d(info, 56, 0x1_0000);
    d(info, 64, 63);
    d(info, 72, 0x4_0004);
    d(info, 76, 1);
    w(info, 92, 68);
    w(info, 96, 1);
    label(info, 92, "VarFileInfo");
    w(info, 124, 36);
    w(info, 126, 4);
    label(info, 124, "Translation");
    w(info, 156, 1033);
    w(info, 158, 1200);
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_directory_is_bounded_and_unambiguous() {
        let mut bytes = fixture();
        assert_eq!(
            read(&bytes).unwrap(),
            Some(("7.12.345.6".into(), "1033".into()))
        );
        for len in 0..768 {
            let _ = read(&bytes[..len]);
        }
        assert!(read(&bytes[..767]).is_err());
        bytes[512 + 48 + 14] = 2; // unsupported multiple language leaves
        assert!(read(&bytes).is_err());
        bytes[512 + 48 + 14] = 1;
        bytes[512 + 96 + 40] = 0; // invalid fixed-file signature
        assert!(read(&bytes).is_err());
        bytes[512 + 16] = 3; // RT_ICON only
        assert_eq!(read(&bytes).unwrap(), None);
    }
}
