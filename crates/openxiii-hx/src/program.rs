//! Sound program (`usnd::CProgramResData`): `CProgramHdr` header, code, named event
//! handlers ("hXIIIFootCar", "OnTimer"…), functions and table of tracked objects.
//!
//! Reading: `CProgramResData` vtable+8, symmetric write; standard handler table:.

use openxiii_assets::hx::Cuuid;
use std::collections::HashMap;

/// Named handler: 16-byte entry in the code (start, length, stack size, name).
#[derive(Debug, Clone)]
pub struct Handler {
    pub start: u32,
    pub len: u32,
    pub stack: u32,
    /// Offset of the name in the string table.
    pub name_offset: u32,
    pub name: String,
}

/// Function called by `call`: 12-byte entry (start, length, stack size).
#[derive(Debug, Clone, Copy)]
pub struct Function {
    pub start: u32,
    pub len: u32,
    pub stack: u32,
}

/// Standard messages (identifiers 0..0x20) and the name of their handler.
pub const STD_HANDLERS: [(usize, &str); 8] =
    [(0, "OnPlay"), (1, "OnStop"), (2, "OnPause"), (3, "OnResume"), (4, "OnIsPlaying"), (6, "OnSetVol"), (0xc, "OnSetPitch"), (0x16, "OnSet2DParams")];

#[derive(Debug, Clone)]
pub struct Program {
    pub cuuid: Cuuid,
    pub version: u32,
    /// Field read before the header then ignored (0x58 in XIII's banks).
    pub skipped: u32,
    /// `CProgramHdr` (object + 0x28): 24 words, see the accessors.
    pub hdr: [u32; 24],
    /// Object + 0x144: "is playing" mode (bits 0..2).
    pub play_mode: u32,
    /// Object + 0x18 and + 0x1C (versions ≥ 10 and ≥ 11).
    pub x18: u32,
    pub x1c: bool,
    pub code: Vec<u8>,
    /// Object + 0x24: offsets, in the object's variables, of the sub-objects to query.
    pub watched: Vec<u16>,
    pub links: Vec<Cuuid>,
    pub handlers: Vec<Handler>,
    pub functions: Vec<Function>,
    /// Header + 0x84: for each message 0..0x20, index of the standard handler or `None`.
    pub std_handler: [Option<u32>; 0x21],
}

impl Program {
    pub fn stack_init(&self) -> u32 {
        self.hdr[2]
    }
    pub fn stack_attach(&self) -> u32 {
        self.hdr[3]
    }
    pub fn stack_term(&self) -> u32 {
        self.hdr[4]
    }
    pub fn locals_size(&self) -> u32 {
        self.hdr[7]
    }
    pub fn strings_offset(&self) -> u32 {
        self.hdr[8]
    }
    pub fn strings_size(&self) -> u32 {
        self.hdr[9]
    }
    /// Block run on destruction (message 0x3EE): header + 0x28/0x2C.
    pub fn term_block(&self) -> (u32, u32) {
        (self.hdr[10], self.hdr[11])
    }
    /// Block run when attached to an actor: header + 0x30/0x34.
    pub fn attach_block(&self) -> (u32, u32) {
        (self.hdr[12], self.hdr[13])
    }
    /// Block run on message 0x20 after attachment: header + 0x38/0x3C.
    pub fn init_block(&self) -> (u32, u32) {
        (self.hdr[14], self.hdr[15])
    }
    pub fn table_offset(&self) -> u32 {
        self.hdr[16]
    }

    /// C string from the program's string table, at offset `offset`.
    pub fn string(&self, offset: u32) -> &[u8] {
        let start = self.strings_offset().wrapping_add(offset) as usize;
        let rest = self.code.get(start..).unwrap_or(&[]);
        let end = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
        &rest[..end]
    }

    /// Index of the named handler `name` (`CHdlrMgr` vtable+0).
    pub fn handler_index(&self, name: &[u8]) -> Option<usize> {
        self.handlers.iter().position(|h| self.string(h.name_offset) == name)
    }

    pub fn parse(data: &[u8], offset: usize) -> Result<Program, String> {
        let mut c = Reader { data, pos: offset };
        let class_len = c.u32()? as usize;
        c.pos += class_len;
        let cuuid = Cuuid(c.u32()?, c.u32()?);
        let version = c.u32()?;
        let mut p = Program {
            cuuid,
            version,
            skipped: 0,
            // CProgramHdr::Init; Read keeps this state before version 6.
            hdr: [
                0x18, 0x8, 0, 0, 0, 0, 0, 0,
                u32::MAX, 0, u32::MAX, 0, u32::MAX, 0, u32::MAX, 0,
                u32::MAX, 0, u32::MAX, 0, u32::MAX, 0, u32::MAX, 0,
            ],
            play_mode: 0,
            x18: 0,
            x1c: false,
            code: Vec::new(),
            watched: Vec::new(),
            links: Vec::new(),
            handlers: Vec::new(),
            functions: Vec::new(),
            std_handler: [None; 0x21],
        };
        if version <= 5 {
            return Ok(p);
        }
        p.skipped = c.u32()?;
        for h in p.hdr.iter_mut() {
            *h = c.u32()?;
        }
        p.play_mode = if version < 8 { 0 } else { c.u32()? };
        let watched_count = if version > 8 { c.u32()? } else { 0 };
        p.x18 = if version < 10 { 0 } else { c.u32()? };
        p.x1c = if version < 11 { false } else { c.u32()? != 0 };
        // Code size: header + 0x40 + header + 0x44, zero if there is no table.
        let size = if p.hdr[16] == u32::MAX { 0 } else { p.hdr[16].wrapping_add(p.hdr[17]) as usize };
        if size == 0 {
            return Ok(p);
        }
        p.code = c.bytes(size)?.to_vec();
        if version > 8 {
            for _ in 0..watched_count {
                p.watched.push(c.u16()?);
            }
        }
        let links = c.u32()?;
        for _ in 0..links {
            p.links.push(Cuuid(c.u32()?, c.u32()?));
        }
        p.build_tables();
        Ok(p)
    }

    /// A program of a PlayStation 2 bank (.hx2). Same container, same operations and operand
    /// tags as on PC, but every field is a 32-bit word: operation u32, operand = tag u32 +
    /// value u32 (two for a CUUID, tag 0x13), raw values u32. The code blocks (handlers,
    /// functions, destruction/attach/init blocks) are rewritten in the PC encoding, jumps
    /// moved to the new positions, then the strings and the table follow as before. The PS2
    /// code keeps every value on 4 bytes: its only short push (0x48) becomes an int push so
    /// the stack offsets it computed stay right.
    pub fn parse_ps2(data: &[u8], offset: usize) -> Result<Program, String> {
        let mut p = Self::parse(data, offset)?;
        if p.code.is_empty() {
            return Ok(p);
        }
        let old = std::mem::take(&mut p.code);
        let rd = |at: usize| -> u32 { old.get(at..at + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap())) };
        let table = p.hdr[16] as usize;
        // Code blocks: (start, length) pairs, with where each one's start/length is kept.
        enum Slot {
            Handler(usize),
            Function(usize),
            Hdr(usize),
        }
        let mut blocks: Vec<(u32, u32, Slot)> = Vec::new();
        for i in 0..p.hdr[5] as usize {
            blocks.push((rd(table + i * 16), rd(table + i * 16 + 4), Slot::Handler(i)));
        }
        let functions = table + p.hdr[5] as usize * 16;
        for i in 0..p.hdr[6] as usize {
            blocks.push((rd(functions + i * 12), rd(functions + i * 12 + 4), Slot::Function(i)));
        }
        for k in [10usize, 12, 14] {
            if p.hdr[k] != u32::MAX && p.hdr[k + 1] != 0 {
                blocks.push((p.hdr[k], p.hdr[k + 1], Slot::Hdr(k)));
            }
        }
        let mut code: Vec<u8> = Vec::new();
        let mut table_out = old.get(table..table + p.hdr[17] as usize).unwrap_or(&[]).to_vec();
        let mut hdr = p.hdr;
        for (start, len, slot) in blocks {
            let (new_start, new_len) = translate_ps2_block(&old, start as usize, len as usize, &mut code);
            let put = |t: &mut Vec<u8>, at: usize, v: u32| {
                if let Some(b) = t.get_mut(at..at + 4) {
                    b.copy_from_slice(&v.to_le_bytes());
                }
            };
            match slot {
                Slot::Handler(i) => {
                    put(&mut table_out, i * 16, new_start);
                    put(&mut table_out, i * 16 + 4, new_len);
                }
                Slot::Function(i) => {
                    let at = p.hdr[5] as usize * 16 + i * 12;
                    put(&mut table_out, at, new_start);
                    put(&mut table_out, at + 4, new_len);
                }
                Slot::Hdr(k) => {
                    hdr[k] = new_start;
                    hdr[k + 1] = new_len;
                }
            }
        }
        // Strings, then the table.
        if p.hdr[8] != u32::MAX {
            let s = p.hdr[8] as usize;
            hdr[8] = code.len() as u32;
            code.extend_from_slice(old.get(s..s + p.hdr[9] as usize).unwrap_or(&[]));
        }
        hdr[16] = code.len() as u32;
        hdr[17] = table_out.len() as u32;
        code.extend_from_slice(&table_out);
        p.hdr = hdr;
        p.code = code;
        p.handlers.clear();
        p.functions.clear();
        p.std_handler = [None; 0x21];
        p.build_tables();
        Ok(p)
    }

    fn build_tables(&mut self) {
        let table = self.hdr[16] as usize;
        let rd = |code: &[u8], at: usize| -> u32 { code.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).unwrap_or(0) };
        for i in 0..self.hdr[5] as usize {
            let at = table + i * 16;
            let name_offset = rd(&self.code, at + 12);
            let name = String::from_utf8_lossy(self.string(name_offset)).into_owned();
            self.handlers.push(Handler { start: rd(&self.code, at), len: rd(&self.code, at + 4), stack: rd(&self.code, at + 8), name_offset, name });
        }
        let functions = table + self.hdr[5] as usize * 16;
        for i in 0..self.hdr[6] as usize {
            let at = functions + i * 12;
            self.functions.push(Function { start: rd(&self.code, at), len: rd(&self.code, at + 4), stack: rd(&self.code, at + 8) });
        }
        for (id, name) in STD_HANDLERS {
            self.std_handler[id] = self.handler_index(name.as_bytes()).map(|i| i as u32);
        }
    }
}

/// Fields of each operation after its code (interp.rs `step`): 'o' tagged operand, 'u' raw
/// 32-bit value, 'c' two raw 32-bit values; `None` for the operations that end a block.
fn op_fields(op: u32) -> Option<&'static str> {
    Some(match op {
        3 | 0x46..=0x4e | 0x60 | 0x61 | 0x64..=0x66 | 0x6f | 0x76 | 0x77 | 0x96 => "o",
        4 | 5 | 6..=0xe | 0x10..=0x13 | 0x5e | 0x5f | 0x62 | 0x6e | 0x70..=0x75 | 0x78..=0x7e | 0x8c | 0x90 | 0x93..=0x95 => "oo",
        0x14..=0x3e | 0x55..=0x5d | 0x91 | 0x92 => "ooo",
        0x45 => "uu",
        0x63 | 0x88 | 0x89 | 0x8a => "ou",
        0x6b..=0x6d | 0x7f | 0x81..=0x83 => "u",
        0x8b => "oc",
        _ => return None,
    })
}

/// One PS2 block rewritten at the end of `out` in the PC encoding; returns its new start and
/// length. Natives (0x76/0x77) other than 3, 11 and 12 also read a destination operand.
fn translate_ps2_block(old: &[u8], start: usize, len: usize, out: &mut Vec<u8>) -> (u32, u32) {
    let rd = |at: usize| -> u32 { old.get(at..at + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap())) };
    let new_start = out.len();
    let end = (start + len).min(old.len());
    // PS2 instruction start -> PC position; jumps to patch: (PC position of the value, PS2
    // instruction start, PS2 relative target).
    let mut map: HashMap<usize, usize> = HashMap::new();
    let mut jumps: Vec<(usize, usize, i32)> = Vec::new();
    let mut p = start;
    while p < end {
        let at = p;
        let op = rd(p);
        p += 4;
        map.insert(at, out.len());
        let Some(fields) = op_fields(op) else {
            out.extend_from_slice(&(op as u16).to_le_bytes());
            continue;
        };
        // The PS2 short push (4 bytes on the stack) becomes an int push.
        let pc_op = if op == 0x48 { 0x47 } else { op };
        out.extend_from_slice(&(pc_op as u16).to_le_bytes());
        let mut extra = 0;
        if (op == 0x76 || op == 0x77) && rd(p) == 1 && !matches!(rd(p + 4), 3 | 11 | 12) {
            extra = 1;
        }
        for (k, f) in fields.chars().chain(std::iter::repeat_n('o', extra)).enumerate() {
            match f {
                'o' => {
                    let mut tag = rd(p);
                    let v = rd(p + 4);
                    if op == 0x48 && tag == 5 {
                        tag = 1;
                    }
                    if k == 0 && matches!(op, 3..=5) && tag == 1 {
                        jumps.push((out.len() + 2, at, v as i32));
                    }
                    out.extend_from_slice(&(tag as u16).to_le_bytes());
                    match tag {
                        3 | 4 => out.push(v as u8),
                        5 => out.extend_from_slice(&(v as u16).to_le_bytes()),
                        0x13 => {
                            out.extend_from_slice(&v.to_le_bytes());
                            out.extend_from_slice(&rd(p + 8).to_le_bytes());
                            p += 4;
                        }
                        _ => out.extend_from_slice(&v.to_le_bytes()),
                    }
                    p += 8;
                }
                'c' => {
                    out.extend_from_slice(&rd(p).to_le_bytes());
                    out.extend_from_slice(&rd(p + 4).to_le_bytes());
                    p += 8;
                }
                _ => {
                    out.extend_from_slice(&rd(p).to_le_bytes());
                    p += 4;
                }
            }
        }
    }
    map.insert(end, out.len());
    for (pos, at, rel) in jumps {
        let target = (at as i64 + rel as i64) as usize;
        if let (Some(&to), Some(&from)) = (map.get(&target), map.get(&at)) {
            let v = (to as i64 - from as i64) as i32 as u32;
            out[pos..pos + 4].copy_from_slice(&v.to_le_bytes());
        }
    }
    let new_start_rel = new_start as u32;
    (new_start_rel, (out.len() - new_start) as u32)
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn bytes(&mut self, n: usize) -> Result<&'a [u8], String> {
        let b = self.data.get(self.pos..self.pos + n).ok_or_else(|| format!("program truncated at 0x{:X}", self.pos))?;
        self.pos += n;
        Ok(b)
    }
    fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.bytes(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }
}

