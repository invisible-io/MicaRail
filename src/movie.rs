//! A single PipeWire stream supplies both the still preview and the encoder.
//! Keep raw frames on the worker. Only the small preview crosses to Slint.
use crate::Result;
use slint::{Rgb8Pixel, SharedPixelBuffer};
use std::{
    fs::{self, OpenOptions},
    io::{BufRead, BufReader, Read, Write},
    os::unix::{fs::OpenOptionsExt, net::UnixStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size(pub usize, pub usize);

impl Size {
    fn parse(header: &str) -> Result<Self> {
        let mut fields = header.split_ascii_whitespace();
        if fields.next() != Some("YUV4MPEG2") {
            return Err("Expected YUV video".into());
        }
        let mut size = Self(0, 0);
        for field in fields {
            if let Some(w) = field.strip_prefix('W') {
                size.0 = w.parse()?;
            }
            if let Some(h) = field.strip_prefix('H') {
                size.1 = h.parse()?;
            }
            if field.starts_with('C') && !field.starts_with("C420") {
                return Err("Unsupported video format".into());
            }
        }
        if size.0 < 2 || size.1 < 2 || size.0.saturating_mul(size.1) > 33_554_432 {
            return Err("Unsupported source size".into());
        }
        Ok(size)
    }

    fn length(self) -> usize {
        self.0 * self.1 + 2 * self.0.div_ceil(2) * self.1.div_ceil(2)
    }

    fn crop(self, region: [f32; 4]) -> Result<String> {
        let edge = |n: f32, limit: usize| (n.clamp(0., 1.) * limit as f32) as usize & !1;
        let [l, t, r, b] = region;
        let start = |n: f32, limit: usize| {
            ((n.clamp(0., 1.) * limit as f32).ceil() as usize).next_multiple_of(2)
        };
        let (x, y) = (start(l, self.0), start(t, self.1));
        let w = edge(r, self.0).saturating_sub(x);
        let h = edge(b, self.1).saturating_sub(y);
        if w < 2 || h < 2 {
            return Err("Select a larger area".into());
        }
        Ok(format!("crop={w}:{h}:{x}:{y}"))
    }

    pub fn preview(self, frame: &[u8]) -> SharedPixelBuffer<Rgb8Pixel> {
        let step = self.0.div_ceil(960).max(self.1.div_ceil(600));
        let (width, height) = (self.0.div_ceil(step), self.1.div_ceil(step));
        let mut pixels = SharedPixelBuffer::<Rgb8Pixel>::new(width as u32, height as u32);
        let plane = self.0 * self.1;
        let chroma = self.0.div_ceil(2) * self.1.div_ceil(2);
        for (i, pixel) in pixels.make_mut_slice().iter_mut().enumerate() {
            let (x, y) = (i % width * step, i / width * step);
            let j = plane + y / 2 * self.0.div_ceil(2) + x / 2;
            let l = 298 * (i32::from(frame[y * self.0 + x]) - 16);
            let u = i32::from(frame[j]) - 128;
            let v = i32::from(frame[j + chroma]) - 128;
            let channel = |offset: i32| ((l + offset + 128) >> 8).clamp(0, 255) as u8;
            *pixel = Rgb8Pixel::new(
                channel(409 * v),
                channel(-100 * u - 208 * v),
                channel(516 * u),
            );
        }
        pixels
    }
}

struct Source(Child);
impl Drop for Source {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub fn stream(
    mut pipeline: Command,
    mut process: impl FnMut(Size, &[u8]) -> Result<bool>,
    stopped: impl Fn() -> bool,
) -> Result<()> {
    let (reader, writer) = UnixStream::pair()?;
    reader.set_read_timeout(Some(Duration::from_millis(200)))?;
    let out: std::os::fd::OwnedFd = writer.into();
    let _source = Source(
        pipeline
            .args([
                "!",
                "videoconvert",
                "!",
                "video/x-raw,format=I420",
                "!",
                "y4menc",
                "!",
                "fdsink",
                "fd=1",
                "sync=false",
            ])
            .stdout(Stdio::from(out))
            .stderr(Stdio::null())
            .spawn()?,
    );
    drop(pipeline);
    let mut input = BufReader::new(reader);
    let mut frame = Vec::new();
    let mut header = String::new();
    let mut size = None;
    let mut filled = 0;
    let mut reading = false;
    let mut last = Instant::now();
    while !stopped() {
        let result = if reading {
            input.read(&mut frame[filled..])
        } else {
            (&mut input).take(512).read_line(&mut header)
        };
        let count = match result {
            Ok(0) => return Err("The video source closed".into()),
            Ok(n) => n,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) && last.elapsed() < Duration::from_secs(12) =>
            {
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        if !reading {
            if !header.ends_with('\n') || header.len() > 512 {
                return Err("Invalid frame header".into());
            }
            if header.starts_with("FRAME") && size.is_some() {
                reading = true;
            } else {
                let dimensions = Size::parse(&header)?;
                if size.is_some_and(|s| s != dimensions) {
                    return Err("Source size changed".into());
                }
                size = Some(dimensions);
                frame.resize(dimensions.length(), 0);
            }
            header.clear();
        } else {
            filled += count;
            if filled == frame.len() {
                if !process(size.ok_or("Missing video header")?, &frame)? {
                    break;
                }
                filled = 0;
                reading = false;
                last = Instant::now();
            }
        }
    }
    Ok(())
}

pub struct Movie {
    encoder: Child,
    path: PathBuf,
    saved: bool,
}
impl Movie {
    pub fn create(folder: &Path, size: Size, region: [f32; 4]) -> Result<Self> {
        if !folder.is_absolute() || !folder.is_dir() {
            return Err("Choose an existing folder".into());
        }
        let crop = size.crop(region)?;
        let name = chrono::Local::now()
            .format("MicaRail-%Y%m%d-%H%M%S-%3f.mkv")
            .to_string();
        let path = folder.join(name);
        let file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&path)?;
        let result = Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-loglevel",
                "error",
                "-f",
                "rawvideo",
                "-pixel_format",
                "yuv420p",
                "-video_size",
                &format!("{}x{}", size.0, size.1),
                "-framerate",
                "30",
                "-use_wallclock_as_timestamps",
                "1",
                "-i",
                "pipe:0",
                "-vf",
                &crop,
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-threads",
                "2",
                "-crf",
                "20",
                "-fps_mode",
                "vfr",
                "-f",
                "matroska",
                "pipe:1",
            ])
            .stdin(Stdio::piped())
            .stdout(file)
            .stderr(Stdio::null())
            .spawn();
        match result {
            Ok(encoder) => Ok(Self {
                encoder,
                path,
                saved: false,
            }),
            Err(e) => {
                let _ = fs::remove_file(path);
                Err(e.into())
            }
        }
    }
    pub fn write(&mut self, frame: &[u8]) -> Result<()> {
        self.encoder
            .stdin
            .as_mut()
            .ok_or("Encoder closed")?
            .write_all(frame)?;
        Ok(())
    }
    pub fn finish(mut self) -> Result<PathBuf> {
        self.encoder.stdin.take();
        if !self.encoder.wait()?.success() || self.path.metadata()?.len() == 0 {
            return Err("Video encoding failed".into());
        }
        self.saved = true;
        Ok(self.path.clone())
    }
}
impl Drop for Movie {
    fn drop(&mut self) {
        if !self.saved {
            let _ = self.encoder.kill();
            let _ = self.encoder.wait();
            let _ = fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_bad_frames_and_rounds_crop_inwards() {
        assert_eq!(
            Size(100, 100).crop([0.125, 0., 0.875, 1.]).unwrap(),
            "crop=72:100:14:0"
        );
        assert!(Size::parse("YUV4MPEG2 W100000 H60000").is_err());
        assert!(Size::parse("YUV4MPEG2 W320 H240 C444").is_err());
        assert_eq!(
            Size(641, 481).crop([0., 0., 1., 1.]).unwrap(),
            "crop=640:480:0:0"
        );
        assert!(Size(640, 480).crop([0.5, 0.2, 0.5, 0.9]).is_err());
    }
    #[test]
    #[ignore = "requires GStreamer and FFmpeg with libx264"]
    fn encode_a_synthetic_clip() {
        let mut pipeline = Command::new("gst-launch-1.0");
        pipeline.args([
            "-q",
            "videotestsrc",
            "is-live=true",
            "num-buffers=20",
            "!",
            "video/x-raw,width=640,height=360",
        ]);
        let mut movie = None;
        let mut count = 0;
        stream(
            pipeline,
            |size, frame| {
                if movie.is_none() {
                    assert_eq!(size.preview(frame).width(), 640);
                    movie = Some(Movie::create(
                        &std::env::current_dir()?.join("target"),
                        size,
                        [0.25, 0., 0.75, 1.],
                    )?);
                }
                movie.as_mut().unwrap().write(frame)?;
                count += 1;
                Ok(count < 15)
            },
            || false,
        )
        .unwrap();
        let path = movie.unwrap().finish().unwrap();
        let info = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-show_entries",
                "stream=width,height",
                "-of",
                "csv=p=0",
            ])
            .arg(&path)
            .output()
            .unwrap();
        fs::remove_file(path).unwrap();
        assert_eq!(info.stdout, b"320,360\n");
    }
}
