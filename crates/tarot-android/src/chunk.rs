//! Android's binary resource format: nested chunks with a type, a header and a
//! body, all little-endian. Files come from anywhere, so every read is checked.
use anyhow::{Context, Result, ensure};

pub const STRING_POOL: u16 = 0x0001;
pub const TABLE: u16 = 0x0002;
pub const XML: u16 = 0x0003;
pub const XML_START: u16 = 0x0102;
pub const XML_END: u16 = 0x0103;
pub const XML_RESOURCE_MAP: u16 = 0x0180;
pub const TABLE_PACKAGE: u16 = 0x0200;
pub const TABLE_TYPE: u16 = 0x0201;

pub fn u8_at(data: &[u8], at: usize) -> Result<u8> {
    data.get(at).copied().context("truncated resource data")
}
pub fn u16_at(data: &[u8], at: usize) -> Result<u16> {
    let bytes = at.checked_add(2).and_then(|end| data.get(at..end));
    Ok(u16::from_le_bytes(
        bytes.context("truncated resource data")?.try_into()?,
    ))
}
pub fn u32_at(data: &[u8], at: usize) -> Result<u32> {
    let bytes = at.checked_add(4).and_then(|end| data.get(at..end));
    Ok(u32::from_le_bytes(
        bytes.context("truncated resource data")?.try_into()?,
    ))
}

#[derive(Clone, Copy, Debug)]
pub struct Chunk<'a> {
    pub kind: u16,
    /// The whole chunk, header included; offsets in the format count from here.
    pub data: &'a [u8],
    pub header: usize,
}

impl<'a> Chunk<'a> {
    pub fn parse(data: &'a [u8]) -> Result<Self> {
        let header = usize::from(u16_at(data, 2)?);
        let size = u32_at(data, 4)? as usize;
        ensure!(
            header >= 8 && header <= size && size <= data.len(),
            "invalid resource chunk"
        );
        Ok(Self {
            kind: u16_at(data, 0)?,
            data: &data[..size],
            header,
        })
    }

    pub fn body(&self) -> &'a [u8] {
        &self.data[self.header..]
    }

    /// The chunks in this one's body. Stops at trailing padding.
    pub fn children(&self) -> Children<'a> {
        Children(self.body())
    }
}

pub struct Children<'a>(&'a [u8]);

impl<'a> Iterator for Children<'a> {
    type Item = Result<Chunk<'a>>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.0.len() < 8 {
            return None;
        }
        let chunk = Chunk::parse(self.0);
        // A chunk is at least its 8-byte header, so this always advances.
        self.0 = match &chunk {
            Ok(chunk) => &self.0[chunk.data.len()..],
            Err(_) => &[],
        };
        Some(chunk)
    }
}

/// Strings are decoded on demand: a resource table can hold a great many.
#[derive(Clone, Copy, Debug)]
pub struct StringPool<'a> {
    data: &'a [u8],
    count: usize,
    strings: usize,
    offsets: usize,
    utf8: bool,
}

const UTF8: u32 = 1 << 8;
const MAX_STRING: usize = 64 * 1024;

impl<'a> StringPool<'a> {
    pub fn parse(chunk: Chunk<'a>) -> Result<Self> {
        ensure!(chunk.kind == STRING_POOL, "expected a string pool");
        Ok(Self {
            data: chunk.data,
            count: u32_at(chunk.data, 8)? as usize,
            utf8: u32_at(chunk.data, 16)? & UTF8 != 0,
            strings: u32_at(chunk.data, 20)? as usize,
            offsets: chunk.header,
        })
    }

    pub fn get(&self, index: u32) -> Result<String> {
        let index = index as usize;
        ensure!(index < self.count, "string index out of range");
        let offset = u32_at(
            self.data,
            self.offsets.saturating_add(index.saturating_mul(4)),
        )?;
        let mut at = self.strings.saturating_add(offset as usize);
        // One or two units; the high bit of the first marks the longer form.
        let length = |at: &mut usize| -> Result<usize> {
            if self.utf8 {
                let first = usize::from(u8_at(self.data, *at)?);
                *at += 1;
                if first & 0x80 == 0 {
                    return Ok(first);
                }
                *at += 1;
                Ok((first & 0x7f) << 8 | usize::from(u8_at(self.data, *at - 1)?))
            } else {
                let first = usize::from(u16_at(self.data, *at)?);
                *at += 2;
                if first & 0x8000 == 0 {
                    return Ok(first);
                }
                *at += 2;
                Ok((first & 0x7fff) << 16 | usize::from(u16_at(self.data, *at - 2)?))
            }
        };
        if self.utf8 {
            length(&mut at)?; // in UTF-16 units
            let bytes = length(&mut at)?;
            let text = at.checked_add(bytes).and_then(|end| self.data.get(at..end));
            Ok(String::from_utf8_lossy(text.context("truncated string")?).into_owned())
        } else {
            let units = length(&mut at)?;
            ensure!(units <= MAX_STRING, "string too long");
            let text = self.data.get(at..at.saturating_add(units * 2));
            let units: Vec<u16> = text
                .context("truncated string")?
                .as_chunks()
                .0
                .iter()
                .map(|unit| u16::from_le_bytes(*unit))
                .collect();
            Ok(String::from_utf16_lossy(&units))
        }
    }
}

/// A typed value: a reference to a resource, a string, a number or a flag.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Value {
    Reference(u32),
    String(u32),
    Other(u32),
}

impl Value {
    pub fn parse(data: &[u8], at: usize) -> Result<Self> {
        let word = u32_at(data, at.saturating_add(4))?;
        Ok(match u8_at(data, at.saturating_add(3))? {
            0x01 => Self::Reference(word),
            0x03 => Self::String(word),
            _ => Self::Other(word),
        })
    }
}
