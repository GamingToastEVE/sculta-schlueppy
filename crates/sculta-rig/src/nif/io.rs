//! Little-endian byte reader and writer for NIF streams.

use crate::RigError;

pub struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    #[must_use]
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    #[must_use]
    pub fn pos(&self) -> usize {
        self.pos
    }

    #[must_use]
    pub fn remaining(&self) -> usize {
        self.buf.len().saturating_sub(self.pos)
    }

    pub fn bytes(&mut self, n: usize) -> Result<&'a [u8], RigError> {
        let end = self
            .pos
            .checked_add(n)
            .filter(|&e| e <= self.buf.len())
            .ok_or_else(|| {
                RigError::Nif(format!(
                    "unexpected end of data at byte {} (wanted {n}, {} left)",
                    self.pos,
                    self.remaining()
                ))
            })?;
        let s = &self.buf[self.pos..end];
        self.pos = end;
        Ok(s)
    }

    fn arr<const N: usize>(&mut self) -> Result<[u8; N], RigError> {
        let mut a = [0u8; N];
        a.copy_from_slice(self.bytes(N)?);
        Ok(a)
    }

    pub fn u8(&mut self) -> Result<u8, RigError> {
        Ok(self.arr::<1>()?[0])
    }

    pub fn u16(&mut self) -> Result<u16, RigError> {
        Ok(u16::from_le_bytes(self.arr()?))
    }

    pub fn u32(&mut self) -> Result<u32, RigError> {
        Ok(u32::from_le_bytes(self.arr()?))
    }

    pub fn i32(&mut self) -> Result<i32, RigError> {
        Ok(i32::from_le_bytes(self.arr()?))
    }

    pub fn u64(&mut self) -> Result<u64, RigError> {
        Ok(u64::from_le_bytes(self.arr()?))
    }

    pub fn f32(&mut self) -> Result<f32, RigError> {
        Ok(f32::from_le_bytes(self.arr()?))
    }

    pub fn vec3(&mut self) -> Result<[f32; 3], RigError> {
        Ok([self.f32()?, self.f32()?, self.f32()?])
    }

    pub fn mat3(&mut self) -> Result<[[f32; 3]; 3], RigError> {
        Ok([self.vec3()?, self.vec3()?, self.vec3()?])
    }

    /// Count-prefixed list of `i32` block references, with a sanity limit.
    pub fn refs_u32(&mut self) -> Result<Vec<i32>, RigError> {
        let n = self.count(4)?;
        (0..n).map(|_| self.i32()).collect()
    }

    /// Reads a `u32` element count and checks that `n * elem_size` bytes can follow.
    pub fn count(&mut self, elem_size: usize) -> Result<usize, RigError> {
        let n = self.u32()? as usize;
        self.check_len(n, elem_size)?;
        Ok(n)
    }

    pub fn check_len(&self, n: usize, elem_size: usize) -> Result<(), RigError> {
        if n.saturating_mul(elem_size) > self.remaining() {
            return Err(RigError::Nif(format!(
                "count {n} at byte {} exceeds the remaining {} bytes",
                self.pos,
                self.remaining()
            )));
        }
        Ok(())
    }

    /// `u32` length + bytes (header block type names and string table entries).
    pub fn sized_string(&mut self) -> Result<String, RigError> {
        let n = self.count(1)?;
        Ok(latin1(self.bytes(n)?))
    }

    /// `u8` length (including a trailing NUL) + bytes (header author / script strings).
    pub fn export_string(&mut self) -> Result<String, RigError> {
        let n = self.u8()? as usize;
        let b = self.bytes(n)?;
        let b = b.strip_suffix(&[0]).unwrap_or(b);
        Ok(latin1(b))
    }

    /// Reads up to and including `\n`.
    pub fn line(&mut self) -> Result<String, RigError> {
        let start = self.pos;
        let rel = self.buf[start..]
            .iter()
            .take(128)
            .position(|&b| b == b'\n')
            .ok_or_else(|| RigError::Nif("not a NIF file (no header line)".into()))?;
        let s = latin1(&self.buf[start..start + rel]);
        self.pos = start + rel + 1;
        Ok(s)
    }
}

/// NIF strings are single-byte (Windows-1252); decode bytes ≥ 0x80 as Latin-1 so they
/// survive a round trip unchanged.
#[must_use]
pub fn latin1(b: &[u8]) -> String {
    b.iter().map(|&c| char::from(c)).collect()
}

#[must_use]
pub fn latin1_bytes(s: &str) -> Vec<u8> {
    s.chars()
        .map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?'))
        .collect()
}

#[derive(Default)]
pub struct Writer {
    pub buf: Vec<u8>,
}

impl Writer {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn bytes(&mut self, b: &[u8]) {
        self.buf.extend_from_slice(b);
    }

    pub fn u8(&mut self, v: u8) {
        self.buf.push(v);
    }

    pub fn u16(&mut self, v: u16) {
        self.bytes(&v.to_le_bytes());
    }

    pub fn u32(&mut self, v: u32) {
        self.bytes(&v.to_le_bytes());
    }

    pub fn i32(&mut self, v: i32) {
        self.bytes(&v.to_le_bytes());
    }

    pub fn u64(&mut self, v: u64) {
        self.bytes(&v.to_le_bytes());
    }

    pub fn f32(&mut self, v: f32) {
        self.bytes(&v.to_le_bytes());
    }

    pub fn vec3(&mut self, v: [f32; 3]) {
        for c in v {
            self.f32(c);
        }
    }

    pub fn mat3(&mut self, m: [[f32; 3]; 3]) {
        for r in m {
            self.vec3(r);
        }
    }

    pub fn len_u32(&mut self, n: usize) -> Result<(), RigError> {
        let v =
            u32::try_from(n).map_err(|_| RigError::Nif(format!("count {n} does not fit a u32")))?;
        self.u32(v);
        Ok(())
    }

    pub fn refs_u32(&mut self, refs: &[i32]) -> Result<(), RigError> {
        self.len_u32(refs.len())?;
        for &r in refs {
            self.i32(r);
        }
        Ok(())
    }

    pub fn sized_string(&mut self, s: &str) -> Result<(), RigError> {
        let b = latin1_bytes(s);
        self.len_u32(b.len())?;
        self.bytes(&b);
        Ok(())
    }

    pub fn export_string(&mut self, s: &str) -> Result<(), RigError> {
        let b = latin1_bytes(s);
        let n = u8::try_from(b.len() + 1)
            .map_err(|_| RigError::Nif(format!("header string '{s}' is longer than 254 bytes")))?;
        self.u8(n);
        self.bytes(&b);
        self.u8(0);
        Ok(())
    }
}

/// IEEE 754 half float → f32.
#[must_use]
pub fn half_to_f32(h: u16) -> f32 {
    let sign = if h & 0x8000 != 0 { -1.0f32 } else { 1.0 };
    let exp = i32::from((h >> 10) & 0x1F);
    let frac = f32::from(h & 0x3FF);
    match exp {
        0 => sign * frac * 2f32.powi(-24),
        31 => {
            if frac == 0.0 {
                sign * f32::INFINITY
            } else {
                f32::NAN
            }
        }
        e => sign * (1.0 + frac / 1024.0) * 2f32.powi(e - 15),
    }
}
