//! `.glassrec` v1: a recorded NV12 clip for offline replay (Plan 08).
//!
//! Layout (little-endian): a 64-byte header, then `frames` tightly packed NV12 frames of
//! `frame_bytes` each (Y rows `width × height`, then CbCr rows `width × height/2`, no stride
//! padding: the `glass-probe --dump-nv12` layout, read by `glass_track::warp::Nv12::packed`).
//!
//! | off | size | field |
//! |----:|-----:|-------|
//! | 0   | 8    | magic `GLASSREC` |
//! | 8   | 4    | version = 1 |
//! | 12  | 4    | fourcc `NV12` |
//! | 16  | 4    | width |
//! | 20  | 4    | height |
//! | 24  | 4    | nominal fps × 1000 of the mode it was recorded in |
//! | 28  | 4    | frame_bytes = width × height × 3/2 |
//! | 32  | 8    | frames |
//! | 40  | 24   | zero |

use std::fs::File;
use std::io::{self, BufWriter, Seek, SeekFrom, Write};
use std::path::Path;

pub const MAGIC: [u8; 8] = *b"GLASSREC";
pub const VERSION: u32 = 1;
pub const HEADER_LEN: usize = 64;

/// What a clip holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecHeader {
    pub width: u32,
    pub height: u32,
    pub fps_milli: u32,
    pub frames: u64,
}

fn invalid(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.into())
}

impl RecHeader {
    /// Bytes per packed NV12 frame.
    pub fn frame_bytes(&self) -> usize {
        self.width as usize * self.height as usize * 3 / 2
    }

    pub fn encode(&self) -> [u8; HEADER_LEN] {
        let mut h = [0u8; HEADER_LEN];
        h[0..8].copy_from_slice(&MAGIC);
        h[8..12].copy_from_slice(&VERSION.to_le_bytes());
        h[12..16].copy_from_slice(b"NV12");
        h[16..20].copy_from_slice(&self.width.to_le_bytes());
        h[20..24].copy_from_slice(&self.height.to_le_bytes());
        h[24..28].copy_from_slice(&self.fps_milli.to_le_bytes());
        h[28..32].copy_from_slice(&(self.frame_bytes() as u32).to_le_bytes());
        h[32..40].copy_from_slice(&self.frames.to_le_bytes());
        h
    }

    pub fn decode(b: &[u8]) -> io::Result<Self> {
        let b = b
            .get(..HEADER_LEN)
            .ok_or_else(|| invalid("shorter than the 64-byte .glassrec header"))?;
        let u32_at = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
        if b[0..8] != MAGIC {
            return Err(invalid("not a .glassrec file (bad magic)"));
        }
        if u32_at(8) != VERSION {
            return Err(invalid(format!(".glassrec version {} (want 1)", u32_at(8))));
        }
        if &b[12..16] != b"NV12" {
            return Err(invalid("only NV12 clips are supported"));
        }
        let h = Self {
            width: u32_at(16),
            height: u32_at(20),
            fps_milli: u32_at(24),
            frames: u64::from_le_bytes(b[32..40].try_into().unwrap()),
        };
        if h.width == 0 || h.height == 0 || !h.height.is_multiple_of(2) {
            return Err(invalid(format!("bad size {}x{}", h.width, h.height)));
        }
        if u32_at(28) as usize != h.frame_bytes() {
            return Err(invalid("frame_bytes does not match width × height × 3/2"));
        }
        Ok(h)
    }

    /// Total file length this header implies.
    pub fn file_len(&self) -> u64 {
        HEADER_LEN as u64 + self.frames * self.frame_bytes() as u64
    }
}

/// A clip loaded fully into memory (so replay timing never touches the disk).
#[derive(Debug)]
pub struct Clip {
    pub header: RecHeader,
    data: Vec<u8>,
}

impl Clip {
    /// Read and validate a whole clip; `max_frames` keeps only the first N.
    pub fn load(path: &Path, max_frames: Option<u64>) -> io::Result<Self> {
        let mut data = std::fs::read(path)?;
        let mut header = RecHeader::decode(&data)?;
        if data.len() as u64 != header.file_len() {
            return Err(invalid(format!(
                "{} is {} bytes, the header implies {} (truncated or unfinished recording?)",
                path.display(),
                data.len(),
                header.file_len()
            )));
        }
        if header.frames == 0 {
            return Err(invalid("clip has no frames"));
        }
        if let Some(n) = max_frames.filter(|&n| n > 0 && n < header.frames) {
            header.frames = n;
            data.truncate(header.file_len() as usize);
            data.shrink_to_fit();
        }
        Ok(Self { header, data })
    }

    /// Packed NV12 bytes of frame `i` (< `header.frames`).
    pub fn frame(&self, i: u64) -> &[u8] {
        let n = self.header.frame_bytes();
        let off = HEADER_LEN + i as usize * n;
        &self.data[off..off + n]
    }

    pub fn len(&self) -> u64 {
        self.header.frames
    }

    pub fn is_empty(&self) -> bool {
        self.header.frames == 0
    }

    /// Bytes held in memory.
    pub fn bytes(&self) -> usize {
        self.data.len()
    }
}

/// Streams frames into a `.glassrec`; [`RecWriter::finish`] writes the final frame count.
#[derive(Debug)]
pub struct RecWriter {
    out: BufWriter<File>,
    header: RecHeader,
}

impl RecWriter {
    pub fn create(path: &Path, width: u32, height: u32, fps_milli: u32) -> io::Result<Self> {
        let header = RecHeader {
            width,
            height,
            fps_milli,
            frames: 0,
        };
        if width == 0 || height == 0 || !height.is_multiple_of(2) {
            return Err(invalid(format!("bad size {width}x{height}")));
        }
        let mut out = BufWriter::with_capacity(4 << 20, File::create(path)?);
        out.write_all(&header.encode())?;
        Ok(Self { out, header })
    }

    /// Append one packed NV12 frame (exactly `frame_bytes` long).
    pub fn push(&mut self, packed: &[u8]) -> io::Result<()> {
        if packed.len() != self.header.frame_bytes() {
            return Err(invalid(format!(
                "frame is {} bytes, want {}",
                packed.len(),
                self.header.frame_bytes()
            )));
        }
        self.out.write_all(packed)?;
        self.header.frames += 1;
        Ok(())
    }

    /// Flush, patch the frame count into the header, sync. Returns the final header.
    pub fn finish(mut self) -> io::Result<RecHeader> {
        self.out.flush()?;
        let mut f = self.out.into_inner().map_err(|e| e.into_error())?;
        f.seek(SeekFrom::Start(0))?;
        f.write_all(&self.header.encode())?;
        f.sync_all()?;
        Ok(self.header)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("glass-rec-{}-{name}", std::process::id()))
    }

    const H: RecHeader = RecHeader {
        width: 4,
        height: 2,
        fps_milli: 30_000,
        frames: 3,
    };

    #[test]
    fn rec_header_round_trip() {
        let b = H.encode();
        assert_eq!(&b[..8], b"GLASSREC");
        assert_eq!(RecHeader::decode(&b).unwrap(), H);
        assert_eq!(H.frame_bytes(), 12);
        assert_eq!(H.file_len(), 64 + 36);
    }

    #[test]
    fn rec_rejects_bad_magic_version_and_short() {
        let mut b = H.encode();
        b[0] = b'X';
        assert!(RecHeader::decode(&b).is_err());
        let mut b = H.encode();
        b[8] = 2;
        assert!(RecHeader::decode(&b).is_err());
        assert!(RecHeader::decode(&H.encode()[..40]).is_err());
    }

    #[test]
    fn rec_write_then_load() {
        let p = tmp("ok.glassrec");
        let mut w = RecWriter::create(&p, 4, 2, 30_000).unwrap();
        for i in 0..3u8 {
            w.push(&[i; 12]).unwrap();
        }
        assert!(
            w.push(&[0; 11]).is_err(),
            "wrong frame size must be refused"
        );
        assert_eq!(w.finish().unwrap(), H);
        let c = Clip::load(&p, None).unwrap();
        assert_eq!((c.header, c.len()), (H, 3));
        assert_eq!(c.frame(2), &[2u8; 12]);
        let c2 = Clip::load(&p, Some(2)).unwrap();
        assert_eq!((c2.len(), c2.bytes()), (2, 64 + 24));
        std::fs::remove_file(&p).unwrap();
    }

    #[test]
    fn rec_load_rejects_truncated_file() {
        let p = tmp("trunc.glassrec");
        let mut b = H.encode().to_vec();
        b.extend_from_slice(&[0; 30]); // 3 frames need 36
        std::fs::write(&p, &b).unwrap();
        let e = Clip::load(&p, None).unwrap_err();
        assert!(e.to_string().contains("truncated"), "{e}");
        std::fs::remove_file(&p).unwrap();
    }
}
