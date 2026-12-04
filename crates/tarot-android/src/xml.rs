//! Compiled XML, read as a flat stream of elements.
use crate::chunk::{
    Chunk, STRING_POOL, StringPool, Value, XML, XML_END, XML_RESOURCE_MAP, XML_START, u16_at,
    u32_at,
};
use anyhow::{Context, Result, ensure};

#[derive(Debug)]
pub struct Attribute {
    /// Framework resource ID of the attribute's name, or zero.
    pub id: u32,
    pub name: String,
    pub value: Value,
    /// The text as written, or as stored for a string value.
    pub text: Option<String>,
}

#[derive(Debug)]
pub enum Event {
    Start(String, Vec<Attribute>),
    End,
}

const MAX_ELEMENTS: usize = 100_000;
const NONE: u32 = 0xffff_ffff;

pub fn events(data: &[u8]) -> Result<Vec<Event>> {
    let root = Chunk::parse(data)?;
    ensure!(root.kind == XML, "not compiled XML");
    let mut strings = None;
    let mut ids: &[u8] = &[];
    let mut events = Vec::new();
    for chunk in root.children() {
        let chunk = chunk?;
        match chunk.kind {
            STRING_POOL => strings = Some(StringPool::parse(chunk)?),
            XML_RESOURCE_MAP => ids = chunk.body(),
            XML_START => {
                ensure!(events.len() < MAX_ELEMENTS, "too many XML elements");
                let strings = strings.as_ref().context("XML without strings")?;
                events.push(start(chunk, strings, ids)?);
            }
            XML_END => events.push(Event::End),
            _ => {}
        }
    }
    Ok(events)
}

fn start(chunk: Chunk<'_>, strings: &StringPool<'_>, ids: &[u8]) -> Result<Event> {
    let body = chunk.body();
    let name = strings.get(u32_at(body, 4)?)?;
    let first = usize::from(u16_at(body, 8)?);
    let size = usize::from(u16_at(body, 10)?);
    let count = usize::from(u16_at(body, 12)?);
    ensure!(size >= 20, "invalid XML attribute");
    let mut attributes = Vec::new();
    for index in 0..count {
        let at = first + index * size;
        let key = u32_at(body, at + 4)?;
        let raw = u32_at(body, at + 8)?;
        let value = Value::parse(body, at + 12)?;
        let text = match (value, raw) {
            (Value::String(index), _) => Some(strings.get(index)?),
            (_, NONE) => None,
            (_, raw) => Some(strings.get(raw)?),
        };
        attributes.push(Attribute {
            id: u32_at(ids, (key as usize).saturating_mul(4)).unwrap_or(0),
            name: strings.get(key)?,
            value,
            text,
        });
    }
    Ok(Event::Start(name, attributes))
}
