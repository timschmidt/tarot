//! The camera service's socket, as the Jelly Star's port offers it. Phones without it
//! have no camera here yet.
use anyhow::{Context, Result, bail};
use std::{
    io::{BufRead, BufReader, Read},
    os::unix::net::UnixStream,
    path::Path,
    time::{Duration, Instant},
};

pub const SOCKET: &str = "/run/jellystar-camera/socket";
pub const WIDTH: usize = 640;
pub const HEIGHT: usize = 480;
const FRAME: usize = WIDTH * HEIGHT * 3 / 2;

pub fn present() -> bool {
    Path::new(SOCKET).exists()
}

/// Ask once. The camera takes some seconds to let go after its last use.
fn request(line: &str) -> Result<(BufReader<UnixStream>, String)> {
    let start = Instant::now();
    loop {
        let stream =
            UnixStream::connect(SOCKET).context("This phone's camera service is not running")?;
        use std::io::Write;
        (&stream).write_all(format!("{line}\n").as_bytes())?;
        let mut reader = BufReader::new(stream);
        let mut answer = String::new();
        reader.read_line(&mut answer)?;
        let answer = answer.trim().to_owned();
        if answer == "ERROR The camera is in use" && start.elapsed() < Duration::from_secs(25) {
            std::thread::sleep(Duration::from_millis(500));
            continue;
        }
        if let Some(error) = answer.strip_prefix("ERROR ") {
            bail!("{error}");
        }
        return Ok((reader, answer));
    }
}

pub struct Preview {
    reader: BufReader<UnixStream>,
    buffer: Vec<u8>,
}

impl Preview {
    pub fn open(camera: &str) -> Result<Self> {
        let (reader, _) = request(&format!("preview {camera}"))?;
        Ok(Self {
            reader,
            buffer: vec![0; FRAME],
        })
    }

    /// The next frame, in I420.
    pub fn frame(&mut self) -> Result<&[u8]> {
        self.reader.read_exact(&mut self.buffer)?;
        Ok(&self.buffer)
    }
}

pub fn still(camera: &str, flash: bool) -> Result<Vec<u8>> {
    let mode = if flash { " flash" } else { "" };
    let (mut reader, answer) = request(&format!("still {camera}{mode}"))?;
    let size: usize = answer
        .strip_prefix("OK ")
        .and_then(|size| size.parse().ok())
        .context("The camera answered oddly")?;
    let mut picture = vec![0; size];
    reader.read_exact(&mut picture)?;
    Ok(picture)
}

/// Video, until the returned stream is dropped.
pub fn record(camera: &str) -> Result<BufReader<UnixStream>> {
    Ok(request(&format!("record {camera} audio"))?.0)
}

/// I420 to RGBA, turned by quarter turns clockwise and mirrored if asked.
pub fn picture(frame: &[u8], turns: u8, mirror: bool) -> eframe::egui::ColorImage {
    let (w, h) = (WIDTH, HEIGHT);
    let (out_w, out_h) = if turns % 2 == 1 { (h, w) } else { (w, h) };
    let mut pixels = vec![eframe::egui::Color32::BLACK; out_w * out_h];
    let (luma, rest) = frame.split_at(w * h);
    let (blue, red) = rest.split_at(w * h / 4);
    for y in 0..h {
        for x in 0..w {
            let l = f32::from(luma[y * w + x]) - 16.0;
            let at = (y / 2) * (w / 2) + x / 2;
            let (u, v) = (f32::from(blue[at]) - 128.0, f32::from(red[at]) - 128.0);
            let channel = |value: f32| value.clamp(0.0, 255.0) as u8;
            let color = eframe::egui::Color32::from_rgb(
                channel(1.164 * l + 1.596 * v),
                channel(1.164 * l - 0.392 * u - 0.813 * v),
                channel(1.164 * l + 2.017 * u),
            );
            let x = if mirror { w - 1 - x } else { x };
            let (tx, ty) = match turns % 4 {
                1 => (h - 1 - y, x),
                2 => (w - 1 - x, h - 1 - y),
                3 => (y, w - 1 - x),
                _ => (x, y),
            };
            pixels[ty * out_w + tx] = color;
        }
    }
    eframe::egui::ColorImage {
        size: [out_w, out_h],
        source_size: eframe::egui::vec2(out_w as f32, out_h as f32),
        pixels,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_turn_and_keep_their_colours() {
        let mut frame = vec![128; FRAME];
        frame[..WIDTH * HEIGHT].fill(16);
        // The top left corner is white.
        frame[0] = 235;
        let upright = picture(&frame, 0, false);
        assert_eq!(upright.size, [WIDTH, HEIGHT]);
        assert!(upright.pixels[0].r() > 250 && upright.pixels[1].r() < 5);
        let turned = picture(&frame, 1, false);
        assert_eq!(turned.size, [HEIGHT, WIDTH]);
        // A quarter turn clockwise moves the top left to the top right.
        assert!(turned.pixels[HEIGHT - 1].r() > 250);
        let mirrored = picture(&frame, 0, true);
        assert!(mirrored.pixels[WIDTH - 1].r() > 250);
    }
}
