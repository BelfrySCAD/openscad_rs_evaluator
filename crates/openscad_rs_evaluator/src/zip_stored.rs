//! ZIP archives: a .3mf file is one, and an .amf file may be.

use crate::import_text::read_file;
use miniz_oxide::deflate::{compress_to_vec, compress_to_vec_zlib};
use miniz_oxide::inflate::decompress_slice_iter_to_slice;

pub struct ZipEntry {
    pub name: String,
    pub data: Vec<u8>,
}

const LOCAL_HEADER: u32 = 0x04034b50;
const CENTRAL_ENTRY: u32 = 0x02014b50;
const END_RECORD: u32 = 0x06054b50;
const ZIP64_END_RECORD: u32 = 0x06064b50;
const ZIP64_LOCATOR: u32 = 0x07064b50;
const STORED: u16 = 0;
const DEFLATED: u16 = 8;
/// The same content gives the same file, whenever it is written.
const DOS_TIME: u16 = 0;
const DOS_DATE: u16 = (40 << 9) | (1 << 5) | 1;
const COMPRESSION_LEVEL: u8 = 8;

fn crc32(data: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut table = [0; 256];
        let mut i = 0;
        while i < 256 {
            let (mut c, mut bit) = (i as u32, 0);
            while bit < 8 {
                c = if c & 1 == 1 { 0xEDB88320 ^ (c >> 1) } else { c >> 1 };
                bit += 1;
            }
            table[i] = c;
            i += 1;
        }
        table
    };
    !data.iter().fold(!0, |crc: u32, &b| TABLE[usize::from(crc as u8 ^ b)] ^ (crc >> 8))
}

/// With the header and checksum of a zlib stream.
pub fn zlib_compress(data: &[u8]) -> Vec<u8> {
    compress_to_vec_zlib(data, COMPRESSION_LEVEL)
}

pub fn write_stored_zip(path: &str, entries: &[ZipEntry]) -> Result<(), String> {
    write_zip(path, entries, false)
}
/// An entry that compression does not make smaller is stored as it is.
pub fn write_deflate_zip(path: &str, entries: &[ZipEntry]) -> Result<(), String> {
    write_zip(path, entries, true)
}
fn write_zip(path: &str, entries: &[ZipEntry], deflate: bool) -> Result<(), String> {
    let (mut out, mut directory) = (vec![], vec![]);
    for e in entries {
        let packed = deflate.then(|| compress_to_vec(&e.data, COMPRESSION_LEVEL)).filter(|p| p.len() < e.data.len());
        let method = if packed.is_some() { DEFLATED } else { STORED };
        let data = packed.as_ref().unwrap_or(&e.data);

        // What the entry's two headers have in common.
        let mut common = vec![];
        for v in [20, 0, method, DOS_TIME, DOS_DATE] {
            common.extend(v.to_le_bytes()); // version needed, flags, ...
        }
        for v in [crc32(&e.data), data.len() as u32, e.data.len() as u32] {
            common.extend(v.to_le_bytes());
        }
        common.extend((e.name.len() as u16).to_le_bytes());
        common.extend([0; 2]); // extra field length

        directory.extend(CENTRAL_ENTRY.to_le_bytes());
        directory.extend(20u16.to_le_bytes()); // version made by
        directory.extend(&common);
        directory.extend([0; 10]); // comment length, disk number, attributes
        directory.extend((out.len() as u32).to_le_bytes());
        directory.extend(e.name.as_bytes());

        out.extend(LOCAL_HEADER.to_le_bytes());
        out.extend(common);
        out.extend(e.name.as_bytes());
        out.extend(data);
    }
    let directory_start = out.len() as u32;
    out.extend(&directory);
    out.extend(END_RECORD.to_le_bytes());
    out.extend([0; 4]); // disk numbers
    for _ in 0..2 {
        out.extend((entries.len() as u16).to_le_bytes());
    }
    out.extend((directory.len() as u32).to_le_bytes());
    out.extend(directory_start.to_le_bytes());
    out.extend([0; 2]); // comment length
    write_file(path, &out)
}
pub(crate) fn write_file(path: &str, content: &[u8]) -> Result<(), String> {
    std::fs::write(path, content).map_err(|_| format!("Could not open '{path}' for writing"))
}

struct CentralEntry {
    name: Vec<u8>,
    method: u16,
    compressed: u64,
    uncompressed: u64,
    local_header: u64,
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}
fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

/// The place of the central directory and the number of its entries.
fn find_directory(file: &[u8], path: &str) -> Result<(usize, u64), String> {
    if file.len() < 22 {
        return Err(format!("'{path}' is not a valid ZIP archive"));
    }
    // The end record comes last, but for a comment of up to 64 KB.
    let last = file.len() - 22;
    let end = (last.saturating_sub(65536)..=last)
        .rev()
        .find(|&at| u32_at(file, at) == END_RECORD)
        .ok_or_else(|| format!("'{path}' is not a valid ZIP archive (no EOCD)"))?;
    let mut count = u64::from(u16_at(file, end + 10));
    let mut start = u64::from(u32_at(file, end + 16));
    let marked = count == 0xFFFF || start == 0xFFFFFFFF;
    if marked && end >= 20 && u32_at(file, end - 20) == ZIP64_LOCATOR {
        let at = u64_at(file, end - 12);
        if at > file.len() as u64 || file.len() as u64 - at < 56 || u32_at(file, at as usize) != ZIP64_END_RECORD {
            return Err(format!("'{path}': corrupt ZIP64 end of central directory"));
        }
        count = u64_at(file, at as usize + 32);
        start = u64_at(file, at as usize + 48);
    }
    if start >= file.len() as u64 {
        return Err(format!("'{path}': corrupt central directory offset"));
    }
    Ok((start as usize, count))
}

fn read_directory(file: &[u8], path: &str) -> Result<Vec<CentralEntry>, String> {
    let (mut p, count) = find_directory(file, path)?;
    let mut entries = vec![];
    for _ in 0..count {
        if p + 46 > file.len() || u32_at(file, p) != CENTRAL_ENTRY {
            return Err(format!("'{path}': corrupt central directory entry"));
        }
        let [name_len, extra_len, comment_len] = [28, 30, 32].map(|at| usize::from(u16_at(file, p + at)));
        let name_end = p + 46 + name_len;
        let extra_end = name_end + extra_len;
        if extra_end > file.len() {
            return Err(format!("'{path}': corrupt central directory entry name"));
        }
        let mut e = CentralEntry {
            name: file[p + 46..name_end].to_vec(),
            method: u16_at(file, p + 10),
            compressed: u32_at(file, p + 20).into(),
            uncompressed: u32_at(file, p + 24).into(),
            local_header: u32_at(file, p + 42).into(),
        };
        read_zip64_field(&file[name_end..extra_end], &mut e)
            .ok_or_else(|| format!("'{path}': corrupt ZIP64 extra field"))?;
        entries.push(e);
        p = extra_end + comment_len;
    }
    Ok(entries)
}
/// Puts in the sizes that need 64 bits, which the entry itself marks with all ones. `None`: cut short.
fn read_zip64_field(mut extra: &[u8], e: &mut CentralEntry) -> Option<()> {
    while extra.len() >= 4 {
        let (id, len) = (u16_at(extra, 0), usize::from(u16_at(extra, 2)));
        let end = (4 + len).min(extra.len());
        if id == 1 {
            let mut values = extra[4..end].chunks_exact(8);
            for v in [&mut e.uncompressed, &mut e.compressed, &mut e.local_header] {
                if *v == 0xFFFFFFFF {
                    *v = u64_at(values.next()?, 0);
                }
            }
            return Some(());
        }
        extra = &extra[end..];
    }
    Some(())
}

fn extract(file: &[u8], path: &str, e: &CentralEntry) -> Result<Vec<u8>, String> {
    let name = String::from_utf8_lossy(&e.name);
    if e.method != STORED && e.method != DEFLATED {
        return Err(format!(
            "'{path}': entry '{name}' uses an unsupported ZIP compression method ({}; only stored and DEFLATE are \
             supported)",
            e.method
        ));
    }
    // DEFLATE makes nothing more than 1032 times smaller: refused before so much memory is taken.
    let most = i32::MAX as u64;
    let too_big = e.compressed > most || e.uncompressed > most || e.uncompressed > e.compressed * 1032 + 1024;
    if e.method == DEFLATED && too_big {
        return Err(format!("'{path}': entry '{name}' declares an impossible size"));
    }
    let size = file.len() as u64;
    let header = e.local_header;
    if header > size || size - header < 30 || u32_at(file, header as usize) != LOCAL_HEADER {
        return Err(format!("'{path}': corrupt local file header for '{name}'"));
    }
    let header = header as usize;
    let start = header + 30 + usize::from(u16_at(file, header + 26)) + usize::from(u16_at(file, header + 28));
    if start > file.len() || e.compressed > (file.len() - start) as u64 {
        return Err(format!("'{path}': truncated entry '{name}'"));
    }
    let data = &file[start..start + e.compressed as usize];
    if e.method == STORED {
        return Ok(data.to_vec());
    }
    let mut out = vec![0; e.uncompressed as usize];
    match decompress_slice_iter_to_slice(&mut out, std::iter::once(data), false, false) {
        Ok(n) if n == out.len() => Ok(out),
        _ => Err(format!("'{path}': failed to inflate DEFLATE-compressed entry '{name}'")),
    }
}

fn read_first(path: &str, wanted: impl Fn(&[u8]) -> bool, missing: &str) -> Result<Vec<u8>, String> {
    let file = read_file(path).map_err(|what| match what {
        "open" => format!("Could not open '{path}' for reading"),
        _ => format!("Could not read '{path}'"),
    })?;
    let entries = read_directory(&file, path)?;
    let e = entries.iter().find(|e| wanted(&e.name)).ok_or_else(|| format!("'{path}': no entry {missing}"))?;
    extract(&file, path, e)
}
pub fn read_stored_zip_entry(path: &str, name: &str) -> Result<Vec<u8>, String> {
    read_first(path, |n| n == name.as_bytes(), &format!("named '{name}'"))
}
/// The first entry whose name ends so, in capitals or not.
pub fn read_stored_zip_entry_by_suffix(path: &str, suffix: &str) -> Result<Vec<u8>, String> {
    let ends = suffix.to_ascii_lowercase();
    read_first(path, |n| n.to_ascii_lowercase().ends_with(ends.as_bytes()), &format!("ending with '{suffix}'"))
}
