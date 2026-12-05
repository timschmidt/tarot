//! Fetching from the web: feeds, pictures and downloads.
use anyhow::{Context, Result, ensure};
use std::{
    io::{Read, Write},
    time::Duration,
};

/// Says which program asks, and nothing about who.
pub const AGENT: &str = concat!("Tarot/", env!("CARGO_PKG_VERSION"));

fn agent(whole: Option<Duration>) -> ureq::Agent {
    ureq::Agent::config_builder()
        .user_agent(AGENT)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_global(whole)
        .build()
        .into()
}

/// A small document, such as a feed. More than `most` bytes is an error.
pub fn fetch(address: &str, most: u64) -> Result<Vec<u8>> {
    let mut response = agent(Some(Duration::from_secs(90))).get(address).call()?;
    let body = response.body_mut().with_config().limit(most).read_to_vec();
    body.with_context(|| format!("Cannot read {address}"))
}

/// Continue or start a download into `file`, which holds `have` bytes already.
/// `progress` gets the bytes so far and the whole size, and returns false to stop.
pub fn download(
    address: &str,
    file: &mut std::fs::File,
    have: u64,
    mut progress: impl FnMut(u64, Option<u64>) -> bool,
) -> Result<bool> {
    use std::io::Seek;
    let mut request = agent(None).get(address);
    if have > 0 {
        request = request.header("Range", format!("bytes={have}-"));
    }
    let response = request.call()?;
    let mut done = have;
    if response.status() != 206 {
        // The server starts over.
        file.set_len(0)?;
        file.rewind()?;
        done = 0;
    }
    let size = response.body().content_length().map(|rest| done + rest);
    let mut body = response.into_body().into_reader();
    let mut buffer = vec![0; 64 << 10];
    loop {
        let length = body.read(&mut buffer)?;
        if length == 0 {
            break;
        }
        file.write_all(&buffer[..length])?;
        done += length as u64;
        if !progress(done, size) {
            return Ok(false);
        }
    }
    ensure!(
        size.is_none_or(|size| size == done),
        "The connection ended early"
    );
    file.sync_all()?;
    Ok(true)
}
