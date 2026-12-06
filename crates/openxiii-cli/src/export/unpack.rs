//! Unpacking of the console builds: the packages of an Xbox or PlayStation 2 build are stored in
//! one UMOD archive (`xboxgame.umd`, `PSX2GAME.UMD`), itself on the disc image. `unpack` takes the
//! archive, or the disc image (Xbox XDVDFS or ISO 9660), and writes the packages as a game
//! folder (System, StaticMeshes, Maps…) that the other commands and the browser can open.
//!
//! UMOD: a 20-byte footer (u32 magic 0x9FE3C5A3, directory offset, total size, version, CRC);
//! the directory is a compact count, then per file a compact-length name (with its final NUL),
//! u32 offset, u32 size, u32 flags. The September 2003 Xbox archive names its packages without
//! folder or extension: they are placed after their contents.

use openxiii_package::Package;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const UMOD_MAGIC: u32 = 0x9FE3_C5A3;
const SECTOR: u64 = 2048;

fn compact(b: &[u8], p: &mut usize) -> Option<i32> {
    let mut x = *b.get(*p)?;
    *p += 1;
    let negative = x & 0x80 != 0;
    let mut v = (x & 0x3F) as i32;
    if x & 0x40 != 0 {
        let mut shift = 6;
        loop {
            x = *b.get(*p)?;
            *p += 1;
            v |= ((x & 0x7F) as i32) << shift;
            shift += 7;
            if x & 0x80 == 0 || shift > 27 {
                break;
            }
        }
    }
    Some(if negative { -v } else { v })
}

fn u32_at(b: &[u8], p: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(p..p + 4)?.try_into().ok()?))
}

/// The files of a UMOD archive: (name, offset, size).
pub fn umod_entries(data: &[u8]) -> Option<Vec<(String, usize, usize)>> {
    let foot = data.len().checked_sub(20)?;
    if u32_at(data, foot)? != UMOD_MAGIC {
        return None;
    }
    let mut p = u32_at(data, foot + 4)? as usize;
    let count = compact(data, &mut p)?;
    let mut out = Vec::new();
    for _ in 0..count.max(0) {
        let len = compact(data, &mut p)?.max(1) as usize;
        let name = String::from_utf8_lossy(data.get(p..p + len - 1)?).to_string();
        p += len;
        let (offset, size) = (u32_at(data, p)? as usize, u32_at(data, p + 4)? as usize);
        p += 12;
        data.get(offset..offset + size)?;
        out.push((name, offset, size));
    }
    Some(out)
}

/// Folder and extension of a package stored without them, from its contents.
fn place_of(data: &[u8]) -> (&'static str, &'static str) {
    let Ok(p) = Package::parse(data) else { return ("Other", "") };
    let classes: Vec<&str> = (0..p.exports.len()).map(|i| p.export_class(i)).collect();
    let has = |c: &str| classes.contains(&c);
    if has("Level") || has("LevelInfo") {
        ("Maps", ".unr")
    } else if has("Class") || has("Function") || has("TextBuffer") || has("MeshAnimation") || has("SkeletalMesh") {
        ("System", ".u")
    } else if has("StaticMesh") {
        ("StaticMeshes", ".usx")
    } else if has("Sound") {
        ("Sounds", ".uax")
    } else {
        ("TexturesPC", ".utx")
    }
}

/// Writes the files of a UMOD archive under `out`. Returns the number of files.
pub fn unpack_umod(data: &[u8], out: &Path) -> Result<usize, String> {
    let entries = umod_entries(data).ok_or("not a UMOD archive")?;
    for (name, offset, size) in &entries {
        let bytes = &data[*offset..*offset + *size];
        let relative: PathBuf = if name.contains(['\\', '/', '.']) {
            name.split(['\\', '/']).filter(|s| !s.is_empty() && *s != "..").collect()
        } else {
            let (dir, ext) = place_of(bytes);
            Path::new(dir).join(format!("{name}{ext}"))
        };
        let path = out.join(relative);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(entries.len())
}

fn read_at(f: &mut File, offset: u64, len: usize) -> Option<Vec<u8>> {
    f.seek(SeekFrom::Start(offset)).ok()?;
    let mut b = vec![0; len];
    f.read_exact(&mut b).ok()?;
    Some(b)
}

/// The UMOD archives of an Xbox disc image (XDVDFS, possibly after a video partition):
/// (path on the disc, offset, size).
fn xdvdfs_archives(f: &mut File) -> Option<Vec<(String, u64, u64)>> {
    let base = [0u64, 0x1830_0000, 0x0FD9_0000, 0x0208_0000]
        .into_iter()
        .find(|&b| read_at(f, b + 32 * SECTOR, 20).is_some_and(|m| m == b"MICROSOFT*XBOX*MEDIA"))?;
    let head = read_at(f, base + 32 * SECTOR + 20, 8)?;
    let (root, root_size) = (u32_at(&head, 0)? as u64, u32_at(&head, 4)? as usize);
    let mut out = Vec::new();
    let mut dirs = vec![(root, root_size, String::new())];
    while let Some((sector, size, path)) = dirs.pop() {
        let table = read_at(f, base + sector * SECTOR, size)?;
        let mut stack = vec![0usize];
        let mut seen = std::collections::HashSet::new();
        while let Some(o) = stack.pop() {
            let p = o * 4;
            if !seen.insert(o) || p + 14 > table.len() {
                continue;
            }
            let left = u16::from_le_bytes([table[p], table[p + 1]]);
            let right = u16::from_le_bytes([table[p + 2], table[p + 3]]);
            if left == 0xFFFF {
                continue;
            }
            let (start, len, attr, name_len) = (u32_at(&table, p + 4)? as u64, u32_at(&table, p + 8)?, table[p + 12], table[p + 13] as usize);
            let name = String::from_utf8_lossy(table.get(p + 14..p + 14 + name_len)?).to_string();
            for next in [left, right] {
                if next != 0 {
                    stack.push(next as usize);
                }
            }
            let full = format!("{path}/{name}");
            if attr & 0x10 != 0 {
                if len != 0 {
                    dirs.push((start, len as usize, full));
                }
            } else if name.to_ascii_lowercase().ends_with(".umd") {
                out.push((full, base + start * SECTOR, len as u64));
            }
        }
    }
    Some(out)
}

/// The UMOD archives of an ISO 9660 image (PlayStation 2 discs).
fn iso9660_archives(f: &mut File) -> Option<Vec<(String, u64, u64)>> {
    let pvd = read_at(f, 16 * SECTOR, 2048)?;
    if &pvd[1..6] != b"CD001" {
        return None;
    }
    let mut out = Vec::new();
    let mut dirs = vec![(u32_at(&pvd, 156 + 2)? as u64, u32_at(&pvd, 156 + 10)? as usize, String::new(), 0)];
    while let Some((extent, size, path, depth)) = dirs.pop() {
        let table = read_at(f, extent * SECTOR, size)?;
        let mut p = 0;
        while p < table.len() {
            let len = table[p] as usize;
            if len == 0 {
                // Records do not cross sectors: go to the next one.
                p = (p / SECTOR as usize + 1) * SECTOR as usize;
                continue;
            }
            let record = table.get(p..p + len)?;
            let (start, bytes, flags, name_len) = (u32_at(record, 2)? as u64, u32_at(record, 10)? as u64, record[25], record[32] as usize);
            let raw = record.get(33..33 + name_len)?;
            p += len;
            if raw == [0] || raw == [1] {
                continue;
            }
            let name = String::from_utf8_lossy(raw).split(';').next().unwrap_or("").to_string();
            let full = format!("{path}/{name}");
            if flags & 2 != 0 {
                if depth < 8 {
                    dirs.push((start, bytes as usize, full, depth + 1));
                }
            } else if name.to_ascii_lowercase().ends_with(".umd") {
                out.push((full, start * SECTOR, bytes));
            }
        }
    }
    Some(out)
}

/// Unpacks a UMOD archive or the game archives of a disc image into `out`.
/// Returns a line per archive written.
pub fn unpack(input: &Path, out: &Path) -> Result<Vec<String>, String> {
    let mut f = File::open(input).map_err(|e| format!("{}: {e}", input.display()))?;
    let size = f.metadata().map_err(|e| e.to_string())?.len();
    let mut report = Vec::new();
    // A UMOD archive on its own.
    if size >= 20 && read_at(&mut f, size - 20, 4).and_then(|b| u32_at(&b, 0)) == Some(UMOD_MAGIC) {
        let data = std::fs::read(input).map_err(|e| format!("{}: {e}", input.display()))?;
        let n = unpack_umod(&data, out)?;
        report.push(format!("{}: {n} files", input.display()));
        return Ok(report);
    }
    let archives = xdvdfs_archives(&mut f).or_else(|| iso9660_archives(&mut f)).ok_or("neither a UMOD archive nor an Xbox or ISO 9660 disc image")?;
    // The game's own packages: the archive named "game" (xboxgame.umd, PSX2GAME.UMD), and the
    // PlayStation 2 maps' linear loading data is left aside (PSX2LINS.UMD).
    let wanted: Vec<_> = archives.iter().filter(|(name, _, _)| name.to_ascii_lowercase().contains("game")).collect();
    if wanted.is_empty() {
        return Err("no game archive (…game.umd) on this disc".into());
    }
    for (name, offset, len) in wanted {
        let data = read_at(&mut f, *offset, *len as usize).ok_or("read error on the disc image")?;
        let n = unpack_umod(&data, out)?;
        report.push(format!("{name}: {n} files"));
    }
    Ok(report)
}

/// Whether a file looks like something `unpack` reads (by its extension).
pub fn is_unpackable(path: &Path) -> bool {
    path.is_file() && path.extension().and_then(|e| e.to_str()).is_some_and(|e| ["umd", "iso", "bin", "xiso"].contains(&e.to_ascii_lowercase().as_str()))
}

pub fn command(input: &Path, args: &[String]) -> Result<(), String> {
    let out = args.first().ok_or("missing output folder")?;
    for line in unpack(input, Path::new(out))? {
        out!("{line}");
    }
    out!("Unpacked into {out}: open this folder as the game folder (browse, export --game).");
    Ok(())
}
