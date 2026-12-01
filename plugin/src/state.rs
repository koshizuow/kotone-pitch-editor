//! What the host keeps in its project for the plug-in: the captured take (where it starts on the song, its rate, the
//! samples), its f0 (so opening the project does not analyse again) and the editor's project (notes, bumps, key) as
//! JSON. Little-endian: "PEP1", then u32 rate, u64 start, u64 n + n f32, u64 m + m f64 (f0), u64 k + k bytes of JSON.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Saved {
    pub rate: u32,
    pub at: u64,
    pub take: Vec<f32>,
    pub f0: Vec<f64>,
    pub project: String,
}

const MAGIC: &[u8; 4] = b"PEP1";

impl Saved {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(32 + self.take.len() * 4 + self.f0.len() * 8 + self.project.len());
        b.extend_from_slice(MAGIC);
        b.extend_from_slice(&self.rate.to_le_bytes());
        b.extend_from_slice(&self.at.to_le_bytes());
        b.extend_from_slice(&(self.take.len() as u64).to_le_bytes());
        self.take.iter().for_each(|v| b.extend_from_slice(&v.to_le_bytes()));
        b.extend_from_slice(&(self.f0.len() as u64).to_le_bytes());
        self.f0.iter().for_each(|v| b.extend_from_slice(&v.to_le_bytes()));
        b.extend_from_slice(&(self.project.len() as u64).to_le_bytes());
        b.extend_from_slice(self.project.as_bytes());
        b
    }

    pub fn from_bytes(b: &[u8]) -> Option<Saved> {
        let mut at = 0usize;
        let mut take = |n: usize| -> Option<&[u8]> {
            let s = b.get(at..at.checked_add(n)?)?;
            at += n;
            Some(s)
        };
        if take(4)? != MAGIC {
            return None;
        }
        let rate = u32::from_le_bytes(take(4)?.try_into().ok()?);
        let start = u64::from_le_bytes(take(8)?.try_into().ok()?);
        let n = u64::from_le_bytes(take(8)?.try_into().ok()?) as usize;
        let samples = take(n.checked_mul(4)?)?.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
        let m = u64::from_le_bytes(take(8)?.try_into().ok()?) as usize;
        let f0 = take(m.checked_mul(8)?)?.chunks_exact(8).map(|c| f64::from_le_bytes(c.try_into().unwrap())).collect();
        let k = u64::from_le_bytes(take(8)?.try_into().ok()?) as usize;
        let project = String::from_utf8(take(k)?.to_vec()).ok()?;
        Some(Saved { rate, at: start, take: samples, f0, project })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn written_and_read_again() {
        let s = Saved { rate: 48000, at: 96000, take: vec![0.5, -0.25, 1e-7], f0: vec![0.0, 220.5], project: "{\"notes\":[],\"scale\":\"C major\"}".into() };
        let b = s.to_bytes();
        assert_eq!(Saved::from_bytes(&b), Some(s.clone()));
        // anything cut short or not ours: nothing
        for n in 0..b.len() {
            assert_eq!(Saved::from_bytes(&b[..n]), None, "cut at {n}");
        }
        assert_eq!(Saved::from_bytes(b"XXXX"), None);
        assert_eq!(Saved::from_bytes(&Saved::default().to_bytes()), Some(Saved::default()));
    }
}
