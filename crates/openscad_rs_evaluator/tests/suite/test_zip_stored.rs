//! The ZIP archives of 3MF files.

use crate::common::*;
use openscad_rs_evaluator::zip_stored::*;

// Direct tests for zip_stored.hpp -- writeStoredZip()'s own STORED-entry
// round trip, plus reading a DEFLATE-compressed (method 8) entry, which is
// what most third-party ZIP/3MF writers actually emit.
//
// Also what writeDeflateZip() and writeThreeMf() put in the archive. That
// went untested: the round-trip tests pass either way, since the reader
// handles both methods, so a silent regression to STORED would only show
// up as files several times larger. The method byte is read out of the
// central directory here so it cannot regress unnoticed.

/// Numbers of all sizes in little-endian order, one after the other.
macro_rules! put {
    ($out:expr, $($ty:ident $v:expr),+ $(,)?) => {{ $($out.extend_from_slice(&($v as $ty).to_le_bytes());)+ }};
}

// Hand-builds a single-entry ZIP archive with an explicit compression
// method, bypassing writeStoredZip() (which only ever writes method 0) so
// DEFLATE (method 8) reading can be exercised without a second ZIP-writing
// dependency.
fn write_single_entry_zip(path: &str, name: &str, method: u16, crc: u32, size: u32, compressed_data: &[u8]) {
    let mut out = vec![];
    let offset = 0;

    put!(
        out,
        u32 0x04034b50, u16 20, u16 0, u16 method, u16 0, u16 0, u32 crc, u32 compressed_data.len(),
        u32 size, u16 name.len(), u16 0,
    );
    out.extend_from_slice(name.as_ref());
    out.extend_from_slice(compressed_data);

    let cd_start = out.len();
    put!(
        out,
        u32 0x02014b50, u16 20, u16 20, u16 0, u16 method, u16 0, u16 0, u32 crc, u32 compressed_data.len(),
        u32 size, u16 name.len(), u16 0, u16 0, u16 0, u16 0, u32 0, u32 offset,
    );
    out.extend_from_slice(name.as_ref());
    let cd_size = out.len() - cd_start;

    put!(
        out,
        u32 0x06054b50, u16 0, u16 0, u16 1, u16 1, u32 cd_size, u32 cd_start, u16 0,
    );

    std::fs::write(path, out).unwrap();
}

fn entry(name: &str, data: impl AsRef<[u8]>) -> ZipEntry {
    ZipEntry { name: name.into(), data: data.as_ref().into() }
}

#[test]
fn ZipStored__StoredRoundTrip() {
    let path = temp_path("stored.zip");
    let content = "hello stored world";
    write_stored_zip(&path, &[entry("hello.txt", &content)]).unwrap();

    let read = read_stored_zip_entry(&path, "hello.txt").unwrap();
    assert_eq!(String::from_utf8(read).unwrap(), content);
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn ZipStored__ReadsDeflateCompressedEntry() {
    // Raw DEFLATE bytes (zlib wbits=-15, i.e. no header/trailer -- ZIP's
    // own "method 8" stream format) for the 51-byte payload below,
    // precomputed via Python's zlib.compressobj(9, DEFLATED, -15).
    let plaintext = "Hello, DEFLATE ZIP world! Hello, DEFLATE ZIP world!";
    let compressed = [
        0xf3, 0x48, 0xcd, 0xc9, 0xc9, 0xd7, 0x51, 0x70, 0x71, 0x75, 0xf3, 0x71, 0x0c, 0x71, 0x55, 0x88, 0xf2, 0x0c,
        0x50, 0x28, 0xcf, 0x2f, 0xca, 0x49, 0x51, 0x54, 0xf0, 0xc0, 0x25, 0x03, 0x00,
    ];
    assert_eq!(plaintext.len(), 51);

    let path = temp_path("deflate.zip");
    write_single_entry_zip(&path, "hello.txt", 8, 0xbde53822, plaintext.len() as u32, &compressed);

    let read = read_stored_zip_entry(&path, "hello.txt").unwrap();
    assert_eq!(String::from_utf8(read).unwrap(), plaintext);
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn ZipStored__WriteDeflateRoundTrip() {
    // Highly repetitive text compresses well -- also exercises reading our
    // own DEFLATE output back through readStoredZipEntry's method-8 path,
    // a full write->read round trip through this project's own code both
    // directions.
    let content = "a".repeat(500);
    let p = temp_path("deflate_roundtrip.zip");
    write_deflate_zip(&p, &[entry("hello.txt", &content)]).unwrap();
    let read = read_stored_zip_entry(&p, "hello.txt").unwrap();
    assert_eq!(String::from_utf8(read).unwrap(), content);
    std::fs::remove_file(&p).unwrap();
}

#[test]
fn ZipStored__WriteDeflateActuallyShrinksCompressibleData() {
    let content = "x".repeat(2000);
    let p = temp_path("deflate_shrink.zip");
    write_deflate_zip(&p, &[entry("big.txt", &content)]).unwrap();
    assert!(std::fs::metadata(&p).unwrap().len() < content.len() as u64);

    let read = read_stored_zip_entry(&p, "big.txt").unwrap();
    assert_eq!(String::from_utf8(read).unwrap(), content);
    std::fs::remove_file(&p).unwrap();
}

#[test]
fn ZipStored__WriteDeflateFallsBackToStoredForTinyEntry() {
    // A handful of bytes can't shrink under DEFLATE once its own framing
    // overhead is counted -- writeDeflateZip should store it raw instead
    // of writing a larger "compressed" entry.
    let content = "hi";
    let p = temp_path("deflate_tiny.zip");
    write_deflate_zip(&p, &[entry("tiny.txt", &content)]).unwrap();
    let read = read_stored_zip_entry(&p, "tiny.txt").unwrap();
    assert_eq!(String::from_utf8(read).unwrap(), content);
    std::fs::remove_file(&p).unwrap();
}

#[test]
fn ZipStored__WriteDeflateMultipleEntries() {
    let p = temp_path("deflate_multi.zip");
    let (a, b) = ("a".repeat(300), "b".repeat(300));
    write_deflate_zip(&p, &[entry("a.txt", &a), entry("b.txt", &b)]).unwrap();
    let read_a = read_stored_zip_entry(&p, "a.txt").unwrap();
    let read_b = read_stored_zip_entry(&p, "b.txt").unwrap();
    assert_eq!(String::from_utf8(read_a).unwrap(), a);
    assert_eq!(String::from_utf8(read_b).unwrap(), b);
    std::fs::remove_file(&p).unwrap();
}

#[test]
fn ZipStored__UnsupportedCompressionMethodThrows() {
    let path = temp_path("bogus_method.zip");
    // Method 12 (BZIP2) -- real but genuinely unsupported here.
    write_single_entry_zip(&path, "hello.txt", 12, 0, 0, &[]);
    assert!(read_stored_zip_entry(&path, "hello.txt").is_err());
    std::fs::remove_file(&path).unwrap();
}

// --- what we WRITE, not just what we can read -------------------------

// The compression method of the first central-directory entry whose name
// ends with `suffix`. Read from the central directory rather than the local
// header, since that is the authoritative copy.
fn central_dir_method_by_suffix(path: &str, suffix: &str) -> u16 {
    let buf = std::fs::read(path).unwrap();
    // Walk central-directory headers by signature; these archives are small
    // and have no ZIP comment, so a forward scan is enough.
    for h in (0..buf.len()).map(|i| &buf[i..]).filter(|h| h.len() >= 46 && h.starts_with(b"PK\x01\x02")) {
        let method = u16::from_le_bytes([h[10], h[11]]);
        let name_len = u16::from_le_bytes([h[28], h[29]]) as usize;
        if h.get(46..46 + name_len).is_some_and(|name| name.ends_with(suffix.as_bytes())) {
            return method;
        }
    }
    panic!("no central-directory entry ending in {suffix}");
}

// Compressible: long runs, which is what 3MF's indented XML looks like.
fn compressible_bytes(n: usize) -> Vec<u8> {
    let unit = "\t\t\t\t\t<vertex x=\"0\" y=\"0\" z=\"0\" />\n";
    unit.bytes().cycle().take(n).collect()
}

#[test]
fn ZipStored__DeflateZipReallyWritesMethod8() {
    let path = temp_path("deflate_method.zip");
    let data = compressible_bytes(64 * 1024);
    write_deflate_zip(&path, &[entry("3D/3dmodel.model", &data)]).unwrap();
    assert_eq!(central_dir_method_by_suffix(&path, "3dmodel.model"), 8);
    // And it still reads back byte for byte.
    assert_eq!(read_stored_zip_entry(&path, "3D/3dmodel.model").unwrap(), data);
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn ZipStored__DeflateZipActuallyShrinksCompressibleData() {
    let path = temp_path("deflate_size.zip");
    let data = compressible_bytes(256 * 1024);
    write_deflate_zip(&path, &[entry("3D/3dmodel.model", &data)]).unwrap();
    let on_disk = std::fs::metadata(&path).unwrap().len() as usize;
    // Highly repetitive input; anything near its original size means the
    // compressor did not run.
    assert!(on_disk < data.len() / 4);
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn ZipStored__DeflateZipStoresDataThatWouldNotShrink() {
    let path = temp_path("deflate_tiny.zip");
    let tiny = b"x";
    write_deflate_zip(&path, &[entry("a.txt", tiny)]).unwrap();
    assert_eq!(central_dir_method_by_suffix(&path, "a.txt"), 0);
    assert_eq!(read_stored_zip_entry(&path, "a.txt").unwrap(), tiny);
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn ZipStored__StoredZipWritesMethod0() {
    // The control for the tests above: same call shape, opposite method.
    let path = temp_path("stored_method.zip");
    let data = compressible_bytes(64 * 1024);
    write_stored_zip(&path, &[entry("3D/3dmodel.model", &data)]).unwrap();
    assert_eq!(central_dir_method_by_suffix(&path, "3dmodel.model"), 0);
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn ZipStored__ReadsZip64Archive() {
    // The shape lib3mf writes (BelfrySCAD #800): every size and offset in the
    // central directory and classic end record all ones, the real values in a
    // ZIP64 extra field and a ZIP64 end record found through its locator.
    let name = "3D/3dmodel.model";
    let content = "zip64 payload";
    let mut out = vec![];

    put!(
        out,
        u32 0x04034b50, u16 45, u16 0, u16 0, u16 0, u16 0, u32 0, u32 content.len(), u32 content.len(),
        u16 name.len(), u16 0,
    );
    out.extend_from_slice(name.as_ref());
    out.extend_from_slice(content.as_ref());

    let cd_start = out.len();
    put!(
        out,
        u32 0x02014b50, u16 45, u16 45, u16 0, u16 0, u16 0, u16 0, u32 0, u32 0xFFFFFFFF,
        u32 0xFFFFFFFF, u16 name.len(), u16 4 + 24 + 4 + 4, // an unrelated field first, then ZIP64
        u16 0, u16 0, u16 0, u32 0, u32 0xFFFFFFFF,
    );
    out.extend_from_slice(name.as_ref());
    put!(
        out,
        u16 0x5455, u16 4, u32 0, u16 0x0001, u16 24, u64 content.len(), u64 content.len(),
        u64 0,
    );
    let cd_size = out.len() - cd_start;

    let z64 = out.len();
    put!(
        out,
        u32 0x06064b50, u64 44, u16 45, u16 45, u32 0, u32 0, u64 1, u64 1, u64 cd_size, u64 cd_start,
    );

    put!(
        out,
        u32 0x07064b50, u32 0, u64 z64, u32 1,
    );

    put!(
        out,
        u32 0x06054b50, u16 0, u16 0, u16 0xFFFF, u16 0xFFFF, u32 0xFFFFFFFF, u32 0xFFFFFFFF,
        u16 0,
    );

    let path = temp_path("zip64.zip");
    std::fs::write(&path, &out).unwrap();
    let read = read_stored_zip_entry(&path, &name).unwrap();
    assert_eq!(String::from_utf8(read).unwrap(), content);
    std::fs::remove_file(&path).unwrap();
}

macro_rules! poke {
    ($b:expr, $at:expr, $ty:ident $v:expr) => {{
        let at: usize = $at;
        let v = ($v as $ty).to_le_bytes();
        $b[at..at + v.len()].copy_from_slice(&v);
    }};
}

// What reading `bytes` as a ZIP throws, or "" if it reads entry `name`.
fn read_error(bytes: &[u8]) -> String {
    read_error_of(bytes, "a.txt")
}
fn read_error_of(bytes: &[u8], name: &str) -> String {
    let p = temp_path("probe.zip");
    std::fs::write(&p, bytes).unwrap();
    let error = read_stored_zip_entry(&p, name).err().unwrap_or_default();
    std::fs::remove_file(&p).unwrap();
    error
}

// One stored entry "a.txt" = "hello", as writeStoredZip lays it out:
// local header 0..35, data 35..40, central directory 40..91, EOCD 91..113.
fn hello_zip() -> Vec<u8> {
    let p = temp_path("hello.zip");
    write_stored_zip(&p, &[entry("a.txt", "hello")]).unwrap();
    let b = std::fs::read(&p).unwrap();
    std::fs::remove_file(&p).unwrap();
    b
}

// Every way the reader refuses a damaged archive says what is wrong, rather
// than reading past the end of the buffer.
#[test]
fn ZipStored__DamagedArchivesAreRefusedWithTheReason() {
    let good = hello_zip();
    assert_eq!(good.len(), 113);
    assert_eq!(read_error(&good), "");
    let (cd, eocd) = (40, 91);

    assert!(read_error(&[]).contains("is not a valid ZIP archive"));
    assert!(read_error(&[0; 10]).contains("is not a valid ZIP archive"));
    assert!(read_error(&[b'x'; 40]).contains("no EOCD"));

    let mut b = good.clone();
    poke!(b, eocd + 16, u32 5000);
    assert!(read_error(&b).contains("corrupt central directory offset"));

    b = good.clone();
    poke!(b, cd, u32 0x12345678);
    assert!(read_error(&b).contains("corrupt central directory entry"));

    b = good.clone(); // a second entry the directory does not hold runs into the EOCD
    poke!(b, eocd + 10, u16 2);
    assert!(read_error(&b).contains("corrupt central directory entry"));

    b = good.clone();
    poke!(b, cd + 28, u16 500);
    assert!(read_error(&b).contains("corrupt central directory entry name"));

    b = good.clone();
    poke!(b, cd + 42, u32 100000);
    assert!(read_error(&b).contains("corrupt local file header for 'a.txt'"));

    b = good.clone();
    poke!(b, 0, u32 0);
    assert!(read_error(&b).contains("corrupt local file header"));

    b = good.clone();
    poke!(b, cd + 20, u32 1000);
    assert!(read_error(&b).contains("truncated entry 'a.txt'"));

    // A classic record pointing to ZIP64 with no locator before it.
    b = good.clone();
    poke!(b, eocd + 16, u32 0xFFFFFFFF);
    assert!(read_error(&b).contains("corrupt central directory offset"));

    // An archive that is nothing but an end record, too short to hold a locator.
    let mut bare = good[eocd..].to_vec();
    poke!(bare, 10, u16 0);
    poke!(bare, 16, u32 0xFFFFFFFF);
    assert!(read_error(&bare).contains("corrupt central directory offset"));

    // A ZIP64 locator pointing past the end, and one pointing at the wrong record.
    for z64 in [100000, 0] {
        let mut z = good[..eocd].to_vec();
        put!(
            z,
            u32 0x07064b50, u32 0, u64 z64, u32 1,
        );
        z.extend_from_slice(&good[eocd..]);
        poke!(z, z.len() - 22 + 16, u32 0xFFFFFFFF);
        assert!(read_error(&z).contains("corrupt ZIP64 end of central directory"));
    }

    assert!(read_error_of(&good, "b.txt").contains("no entry named 'b.txt'"));
    let p = temp_path("suffix.zip");
    std::fs::write(&p, &good).unwrap();
    assert_eq!(read_stored_zip_entry_by_suffix(&p, ".TXT").unwrap().len(), 5);
    assert!(read_stored_zip_entry_by_suffix(&p, ".model").is_err());
    std::fs::remove_file(&p).unwrap();
    assert!(read_stored_zip_entry(&temp_path("missing.zip"), "a.txt").is_err());
    assert!(write_stored_zip(&(temp_path("no_such_dir") + "/x.zip"), &[]).is_err());
}

// A trailing archive comment puts the end record before the last 22 bytes.
#[test]
fn ZipStored__ReadsPastATrailingComment() {
    let mut b = hello_zip();
    poke!(b, 91 + 20, u16 7);
    b.extend_from_slice(b"comment");
    assert_eq!(read_error(&b), "");
}

// A ZIP64 extra field carries only the sizes whose classic field is all
// ones: here the uncompressed size alone. Cut short, it is refused.
#[test]
fn ZipStored__Zip64ExtraFieldHoldsOnlyTheFieldsMarkedAllOnes() {
    let good = hello_zip();
    let with_extra = |len: usize| {
        let mut z = good[..91].to_vec();
        poke!(z, 40 + 24, u32 0xFFFFFFFF);
        poke!(z, 40 + 30, u16 4 + len);
        put!(
            z,
            u16 0x0001, u16 len,
        );
        z.extend_from_slice(if len >= 8 { &[5, 0, 0, 0, 0, 0, 0, 0] } else { &[0; 8][..len] });
        z.extend_from_slice(&good[91..]);
        poke!(z, z.len() - 22 + 12, u32 51 + 4 + len);
        z
    };
    assert_eq!(read_error(&with_extra(8)), "");
    assert!(read_error(&with_extra(4)).contains("corrupt ZIP64 extra field"));
}

// A DEFLATE entry that will not inflate, or inflates to the wrong size.
#[test]
fn ZipStored__BadDeflateDataIsRefused() {
    let p = temp_path("deflate_bad.zip");
    write_deflate_zip(&p, &[entry("a.txt", compressible_bytes(4096))]).unwrap();
    let good = std::fs::read(&p).unwrap();
    std::fs::remove_file(&p).unwrap();
    assert_eq!(read_error(&good), "");
    let cd = good.len() - 22 - 51;

    let mut b = good.clone();
    poke!(b, cd + 24, u32 4097);
    assert!(read_error(&b).contains("failed to inflate"));

    b = good.clone();
    b[35] = 0xFF; // BFINAL with the reserved block type 3
    assert!(read_error(&b).contains("failed to inflate"));
}

// --- hostile archives (2026-12 security audit) ------------------------------

#[test]
fn ZipStored__Zip64RecordOffsetNearTwoToTheSixtyFourIsRefused() {
    // `z64 + 56 > size` wrapped for z64 near 2^64, and the record was then
    // read from before the start of the file's buffer.
    let mut out = vec![];
    put!(
        out,
        u32 0x07064b50, // ZIP64 end-of-central-directory locator
        u32 0, u64 u64::MAX - 8, // its record's offset
        u32 1, u32 0x06054b50, // end of central directory
        u16 0, u16 0, u16 0xFFFF, u16 0xFFFF, u32 0, u32 0xFFFFFFFF, u16 0,
    );
    let path = temp_path("wrap64.zip");
    std::fs::write(&path, &out).unwrap();
    assert!(read_stored_zip_entry(&path, "x").is_err());
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn ZipStored__DeflateEntryDeclaringAnImpossibleSizeIsRefusedBeforeAllocating() {
    // Two compressed bytes claiming 4 GB: the buffer was allocated and zeroed
    // before inflating found out.
    let path = temp_path("liar.zip");
    write_single_entry_zip(&path, "x", 8, 0, 0xFFFFFFF0, &[0x03, 0x00]);
    let error = read_stored_zip_entry(&path, "x").expect_err("no error");
    assert!(error.contains("impossible size"));
    std::fs::remove_file(&path).unwrap();
}
