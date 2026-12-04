//! The resource table: a resource ID names one value per device configuration.
use crate::chunk::{
    Chunk, STRING_POOL, StringPool, TABLE, TABLE_PACKAGE, TABLE_TYPE, Value, u8_at, u16_at, u32_at,
};
use anyhow::{Context, Result, ensure};

#[derive(Debug)]
pub struct Table<'a> {
    strings: StringPool<'a>,
    /// Package ID, and its types' value tables.
    types: Vec<(u32, Chunk<'a>)>,
}

#[derive(Debug, PartialEq)]
pub struct Candidate {
    pub value: String,
    pub language: [u8; 2],
    pub density: u16,
}

/// Density of resources for every screen, normally drawables in XML.
pub const ANY_DENSITY: u16 = 0xfffe;
const SPARSE: u8 = 0x01;
const COMPLEX: u16 = 0x0001;
const COMPACT: u16 = 0x0008;
const NO_ENTRY: u32 = 0xffff_ffff;

impl<'a> Table<'a> {
    pub fn parse(data: &'a [u8]) -> Result<Self> {
        let table = Chunk::parse(data)?;
        ensure!(table.kind == TABLE, "not a resource table");
        let mut strings = None;
        let mut types = Vec::new();
        for chunk in table.children() {
            let chunk = chunk?;
            match chunk.kind {
                STRING_POOL if strings.is_none() => strings = Some(StringPool::parse(chunk)?),
                TABLE_PACKAGE => {
                    let package = u32_at(chunk.data, 8)?;
                    for child in chunk.children() {
                        let child = child?;
                        if child.kind == TABLE_TYPE {
                            types.push((package, child));
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(Self {
            strings: strings.context("resource table without strings")?,
            types,
        })
    }

    /// Every configuration's string for a resource, following references.
    pub fn strings(&self, id: u32) -> Result<Vec<Candidate>> {
        let mut found = Vec::new();
        self.collect(id, 0, &mut found)?;
        Ok(found)
    }

    /// A resource's number, such as a colour, following references.
    pub fn number(&self, mut id: u32) -> Result<Option<u32>> {
        for _ in 0..6 {
            let (package, kind, entry) = (id >> 24, (id >> 16) as u8, id as u16);
            let mut next = None;
            for (owner, chunk) in &self.types {
                if *owner != package || u8_at(chunk.data, 8)? != kind {
                    continue;
                }
                // The first configuration is the default one.
                match entry_value(chunk, entry)? {
                    Some(Value::Other(number)) => return Ok(Some(number)),
                    Some(Value::Reference(other)) => next = next.or(Some(other)),
                    _ => {}
                }
            }
            match next {
                Some(other) => id = other,
                None => return Ok(None),
            }
        }
        Ok(None)
    }

    fn collect(&self, id: u32, depth: u32, found: &mut Vec<Candidate>) -> Result<()> {
        // References can form a cycle.
        if depth > 6 || found.len() > 512 {
            return Ok(());
        }
        let (package, kind, entry) = (id >> 24, (id >> 16) as u8, id as u16);
        for (owner, chunk) in &self.types {
            if *owner != package || u8_at(chunk.data, 8)? != kind {
                continue;
            }
            let Some(value) = entry_value(chunk, entry)? else {
                continue;
            };
            match value {
                Value::Reference(next) if next != id => self.collect(next, depth + 1, found)?,
                Value::String(index) => found.push(Candidate {
                    value: self.strings.get(index)?,
                    // ResTable_config follows the 20-byte type header.
                    language: [u8_at(chunk.data, 28)?, u8_at(chunk.data, 29)?],
                    density: u16_at(chunk.data, 34)?,
                }),
                _ => {}
            }
        }
        Ok(())
    }
}

fn entry_value(chunk: &Chunk<'_>, entry: u16) -> Result<Option<Value>> {
    let data = chunk.data;
    let flags = u8_at(data, 9)?;
    let count = u32_at(data, 12)? as usize;
    let start = u32_at(data, 16)? as usize;
    let offset = if flags & SPARSE != 0 {
        // Sorted pairs of entry index and offset in words.
        let mut offset = None;
        for index in 0..count.min(0x1_0000) {
            let at = chunk.header + index * 4;
            if u16_at(data, at)? == entry {
                offset = Some(u32::from(u16_at(data, at + 2)?) * 4);
                break;
            }
        }
        match offset {
            Some(offset) => offset,
            None => return Ok(None),
        }
    } else {
        let entry = usize::from(entry);
        if entry >= count {
            return Ok(None);
        }
        // Newer tables may use 16-bit offsets in words.
        if flags & 0x02 != 0 {
            match u16_at(data, chunk.header + entry * 2)? {
                0xffff => return Ok(None),
                words => u32::from(words) * 4,
            }
        } else {
            u32_at(data, chunk.header + entry * 4)?
        }
    };
    if offset == NO_ENTRY {
        return Ok(None);
    }
    let at = start.saturating_add(offset as usize);
    let size = u16_at(data, at)?;
    let flags = u16_at(data, at.saturating_add(2))?;
    if flags & COMPACT != 0 {
        // The value is stored in the entry itself, its type in the high byte.
        let word = u32_at(data, at.saturating_add(4))?;
        return Ok(match flags >> 8 {
            0x01 => Some(Value::Reference(word)),
            0x03 => Some(Value::String(word)),
            _ => Some(Value::Other(word)),
        });
    }
    if flags & COMPLEX != 0 {
        return Ok(None);
    }
    Value::parse(data, at.saturating_add(usize::from(size))).map(Some)
}
