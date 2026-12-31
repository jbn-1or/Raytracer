use image::{Rgb32FImage, RgbImage};
use minifb::{Window, WindowOptions};
use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::process::Command;
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};
use std::thread;

pub(super) struct Preview {
    size: (u32, u32),
    frames: SyncSender<(Vec<u32>, u32)>,
    status: Receiver<Result<(), String>>,
}

impl Preview {
    pub(super) fn new(width: u32, height: u32) -> Result<Self, String> {
        if width == 0 || height == 0 {
            return Err("Preview dimensions must be positive".into());
        }
        let (frames, incoming) = mpsc::sync_channel::<(Vec<u32>, u32)>(0);
        let (report, status) = mpsc::channel();
        let (w, h) = (width as usize, height as usize);
        thread::Builder::new()
            .name("preview".into())
            .spawn(move || {
                let mut window = match Window::new("Raytracer", w, h, WindowOptions::default()) {
                    Ok(window) => window,
                    Err(e) => {
                        let _ = report.send(Err(format!("Cannot open X11 preview: {e}")));
                        return;
                    }
                };
                window.set_target_fps(30);
                let mut pixels = vec![0; w * h];
                let _ = report.send(Ok(()));
                while window.is_open() {
                    let changed = match incoming.try_recv() {
                        Ok((frame, spp)) => {
                            pixels = frame;
                            window.set_title(&format!("Raytracer - {spp} spp"));
                            true
                        }
                        Err(TryRecvError::Empty) => false,
                        Err(TryRecvError::Disconnected) => break,
                    };
                    if let Err(e) = window.update_with_buffer(&pixels, w, h) {
                        let _ = report.send(Err(format!("Preview failed: {e}")));
                        break;
                    }
                    if changed {
                        let _ = report.send(Ok(()));
                    }
                }
            })
            .map_err(|e| format!("Cannot start preview thread: {e}"))?;
        status.recv().map_err(|_| "Preview thread stopped")??;
        Ok(Self {
            size: (width, height),
            frames,
            status,
        })
    }

    pub(super) fn show(&mut self, img: &RgbImage, spp: u32) -> Result<(), String> {
        if img.dimensions() != self.size {
            return Err("Image dimensions do not match preview".into());
        }
        let pixels = img
            .pixels()
            .map(|p| u32::from_be_bytes([0, p[0], p[1], p[2]]))
            .collect();
        self.frames
            .send((pixels, spp))
            .map_err(|_| "Preview closed")?;
        self.status.recv().map_err(|_| "Preview thread stopped")?
    }
}

pub(super) fn denoise(img: &Rgb32FImage) -> Result<Rgb32FImage, String> {
    let dir = tempfile::tempdir().map_err(|e| format!("Cannot create OIDN temp directory: {e}"))?;
    let input = dir.path().join("input.pfm");
    let output = dir.path().join("output.pfm");
    File::create(&input)
        .and_then(|file| write_pfm(BufWriter::new(file), img))
        .map_err(|e| format!("Cannot write OIDN input: {e}"))?;
    let result = Command::new("oidnDenoise")
        .arg("-hdr")
        .arg(input)
        .arg("-o")
        .arg(&output)
        .output()
        .map_err(|e| {
            format!("Cannot run oidnDenoise; install Open Image Denoise and check PATH: {e}")
        })?;
    if !result.status.success() {
        return Err(format!(
            "oidnDenoise failed ({}): {} {}",
            result.status,
            String::from_utf8_lossy(&result.stderr).trim(),
            String::from_utf8_lossy(&result.stdout).trim()
        ));
    }
    File::open(output)
        .and_then(|file| read_pfm(BufReader::new(file), img.dimensions()))
        .map_err(|e| format!("Cannot read OIDN output: {e}"))
}

fn write_pfm(mut out: impl Write, img: &Rgb32FImage) -> io::Result<()> {
    writeln!(out, "PF\n{} {}\n-1.0", img.width(), img.height())?;
    // PFM stores scanlines bottom first; negative scale indicates little endian.
    for row in img.rows().rev() {
        for pixel in row {
            for channel in pixel.0 {
                out.write_all(&channel.to_le_bytes())?;
            }
        }
    }
    out.flush()
}

fn read_pfm(mut input: impl BufRead, size: (u32, u32)) -> io::Result<Rgb32FImage> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "Invalid RGB PFM header or size");
    let mut line = String::new();
    input.read_line(&mut line)?;
    if line.trim() != "PF" {
        return Err(invalid());
    }
    line.clear();
    input.read_line(&mut line)?;
    if !line
        .split_whitespace()
        .map(str::parse::<u32>)
        .eq([Ok(size.0), Ok(size.1)])
    {
        return Err(invalid());
    }
    line.clear();
    input.read_line(&mut line)?;
    let scale: f32 = line.trim().parse().map_err(|_| invalid())?;
    if scale == 0.0 || !scale.is_finite() {
        return Err(invalid());
    }
    let decode = if scale < 0.0 {
        f32::from_le_bytes
    } else {
        f32::from_be_bytes
    };
    let mut img = Rgb32FImage::new(size.0, size.1);
    for y in (0..size.1).rev() {
        for x in 0..size.0 {
            for channel in &mut img.get_pixel_mut(x, y).0 {
                let mut bytes = [0; 4];
                input.read_exact(&mut bytes)?;
                *channel = decode(bytes) * scale.abs();
            }
        }
    }
    Ok(img)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pfm_roundtrip_preserves_hdr_and_row_order() {
        let img = Rgb32FImage::from_fn(3, 2, |x, y| image::Rgb([x as f32, y as f32, 4.25]));
        let mut bytes = Vec::new();
        write_pfm(&mut bytes, &img).unwrap();
        let header = b"PF\n3 2\n-1.0\n";
        assert!(bytes.starts_with(header));
        assert_eq!(
            &bytes[header.len() + 4..header.len() + 8],
            &1f32.to_le_bytes()
        );
        assert_eq!(read_pfm(&bytes[..], img.dimensions()).unwrap(), img);
        assert!(read_pfm(&bytes[..], (2, 3)).is_err());
        bytes.pop();
        assert!(read_pfm(&bytes[..], img.dimensions()).is_err());
    }

    #[test]
    fn pfm_reads_big_endian_scale() {
        let mut bytes = b"PF\n1 1\n2.0\n".to_vec();
        bytes.extend([0.25f32, 1.0, 2.0].into_iter().flat_map(f32::to_be_bytes));
        assert_eq!(
            read_pfm(&bytes[..], (1, 1)).unwrap().as_raw(),
            &[0.5, 2.0, 4.0]
        );
    }
}
