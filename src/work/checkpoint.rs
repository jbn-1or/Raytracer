use super::pixel::Pixel;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::Path;

// Little endian: versioned magic, render key, pixel count, then count/mean RGB/M2 RGB.
const MAGIC: &[u8; 8] = b"RTWELF01";
const HEADER: usize = 24;
const RECORD: usize = 4 + 6 * 8;

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn validate(pixel: &Pixel, max_samples: u32) -> io::Result<()> {
    if pixel.count > max_samples {
        return Err(invalid("checkpoint exceeds sample limit"));
    }
    for c in 0..3 {
        let (mean, m2) = (pixel.mean[c], pixel.m2[c]);
        if !mean.is_finite()
            || !m2.is_finite()
            || m2 < 0.
            || (pixel.count < 2 && m2 != 0.)
            || (pixel.count == 0 && mean != 0.)
        {
            return Err(invalid("invalid checkpoint pixel statistics"));
        }
    }
    Ok(())
}

fn decode(
    file: File,
    expected: Option<(u64, usize)>,
    max_samples: u32,
    mut accept: impl FnMut(Pixel),
) -> io::Result<()> {
    let len = file.metadata()?.len();
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    let mut header = [0; HEADER];
    reader.read_exact(&mut header)?;
    if &header[..8] != MAGIC {
        return Err(invalid("unknown checkpoint format"));
    }
    let key = u64::from_le_bytes(header[8..16].try_into().unwrap());
    let count = u64::from_le_bytes(header[16..].try_into().unwrap());
    if expected.is_some_and(|(k, n)| key != k || count != n as u64) {
        return Err(invalid("checkpoint render key or pixel count mismatch"));
    }
    if count.checked_mul(RECORD as u64) != len.checked_sub(HEADER as u64) {
        return Err(invalid("incorrect checkpoint length"));
    }

    let mut record = [0; RECORD];
    for _ in 0..count {
        reader.read_exact(&mut record)?;
        let mut pixel = Pixel {
            count: u32::from_le_bytes(record[..4].try_into().unwrap()),
            ..Pixel::default()
        };
        let mut fields = record[4..].chunks_exact(8);
        for color in [&mut pixel.mean, &mut pixel.m2] {
            for c in 0..3 {
                color[c] = f64::from_le_bytes(fields.next().unwrap().try_into().unwrap());
            }
        }
        validate(&pixel, max_samples)?;
        accept(pixel);
    }
    Ok(())
}

pub(super) fn load(
    path: &Path,
    pixels: &mut [Pixel],
    key: u64,
    max_samples: u32,
) -> io::Result<()> {
    // Stage the result so a corrupt final record cannot partially resume a render.
    let mut decoded = Vec::with_capacity(pixels.len());
    decode(
        File::open(path)?,
        Some((key, pixels.len())),
        max_samples,
        |p| decoded.push(p),
    )?;
    pixels.copy_from_slice(&decoded);
    Ok(())
}

fn encode(file: File, pixels: &[Pixel], key: u64) -> io::Result<()> {
    let mut writer = BufWriter::with_capacity(64 * 1024, file);
    writer.write_all(MAGIC)?;
    writer.write_all(&key.to_le_bytes())?;
    writer.write_all(&(pixels.len() as u64).to_le_bytes())?;
    let mut record = [0; RECORD];
    for pixel in pixels {
        validate(pixel, u32::MAX)?;
        record[..4].copy_from_slice(&pixel.count.to_le_bytes());
        let mut fields = record[4..].chunks_exact_mut(8);
        for color in [&pixel.mean, &pixel.m2] {
            for c in 0..3 {
                fields
                    .next()
                    .unwrap()
                    .copy_from_slice(&color[c].to_le_bytes());
            }
        }
        writer.write_all(&record)?;
    }
    writer.flush()?;
    writer.get_ref().sync_all()
}

pub(super) fn save(path: &Path, pixels: &[Pixel], key: u64) -> io::Result<()> {
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let temp = parent.join(format!(".rt-{:016x}.tmp", rand::random::<u64>()));
    let file = File::create_new(&temp)?;
    let result = encode(file, pixels, key).and_then(|()| {
        match fs::symlink_metadata(path) {
            // Publish without clobbering a file created concurrently.
            Err(e) if e.kind() == io::ErrorKind::NotFound => fs::hard_link(&temp, path),
            Err(e) => Err(e),
            Ok(meta) if !meta.is_file() => Err(invalid("not a regular checkpoint file")),
            Ok(_) => {
                // A prior render may have a different key or resolution.
                decode(File::open(path)?, None, u32::MAX, |_| {})?;
                fs::rename(&temp, path)
            }
        }
    });
    let _ = fs::remove_file(temp);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::color::Color;

    fn path() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("rt-checkpoint-{:016x}", rand::random::<u64>()))
    }

    fn sampled() -> Pixel {
        let mut p = Pixel::default();
        p.push(Color::new(1., 2., 3.));
        p.push(Color::new(4., 7., 11.));
        p
    }

    #[test]
    fn replaces_checkpoint_and_preserves_welford_state() {
        let path = path();
        save(&path, &[Pixel::default()], 1).unwrap();
        let p = sampled();
        save(&path, &[Pixel::default(), p], 2).unwrap();
        let mut out = [p, Pixel::default()];
        load(&path, &mut out, 2, 2).unwrap();
        assert_eq!((out[0].count, out[1].count), (0, 2));
        for c in 0..3 {
            assert_eq!(out[1].mean[c], p.mean[c]);
            assert_eq!(out[1].m2[c], p.m2[c]);
        }
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn rejects_mismatch_and_corruption_without_partial_load() {
        let path = path();
        save(&path, &[Pixel::default(), sampled()], 7).unwrap();
        let mut out = [sampled(); 2];
        assert!(load(&path, &mut out, 8, 2).is_err());
        assert!(load(&path, &mut out[..1], 7, 2).is_err());
        assert!(load(&path, &mut out, 7, 1).is_err());
        let bytes = fs::read(&path).unwrap();
        for offset in [HEADER + RECORD + 4, bytes.len() - 8] {
            let mut bad = bytes.clone();
            bad[offset..offset + 8].copy_from_slice(&f64::NAN.to_le_bytes());
            fs::write(&path, bad).unwrap();
            assert!(load(&path, &mut out, 7, 2).is_err());
        }
        for len in [0, HEADER - 1, bytes.len() - 1, bytes.len() + 1] {
            let mut bad = bytes.clone();
            bad.resize(len, 0);
            fs::write(&path, bad).unwrap();
            assert!(load(&path, &mut out, 7, 2).is_err());
        }
        assert_eq!(out[0].count, 2);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn failed_save_preserves_destination() {
        let path = path();
        save(&path, &[sampled()], 7).unwrap();
        let original = fs::read(&path).unwrap();
        let mut bad = sampled();
        bad.mean[1] = f64::INFINITY;
        assert!(save(&path, &[bad], 7).is_err());
        assert_eq!(fs::read(&path).unwrap(), original);
        for data in [b"unrelated file".as_slice(), &original[..HEADER]] {
            fs::write(&path, data).unwrap();
            assert!(save(&path, &[sampled()], 7).is_err());
            assert_eq!(fs::read(&path).unwrap(), data);
        }
        fs::remove_file(path).unwrap();
    }
}
