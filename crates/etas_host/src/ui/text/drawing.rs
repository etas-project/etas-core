//! Drawing state belongs to the opaque guest endpoint. A bounded cache
//! allows ordinary frames to submit just its ID. A cold reference carries
//! the exact original placement, even if fallback fonts changed meanwhile.
use super::{Error, Fonts, PhysicalGlyph, V, Value, fontdb, record};
use cosmic_text::{CacheKey, CacheKeyFlags, SubpixelBin};
use ring::hmac;
use std::collections::{HashMap, VecDeque};

const MAX_CACHED: usize = 128;
const MAX_BYTES: usize = 4 << 20;
const GLYPH: usize = 30;
const TAG: usize = 32;
type Drawing = (Box<[PhysicalGlyph]>, [u8; 4]);

#[derive(Default)]
pub(super) struct Drawings {
    signer: Option<hmac::Key>,
    entries: HashMap<u64, Drawing>,
    fifo: VecDeque<u64>,
    bytes: usize,
}

pub(super) fn key(layout: &V) -> Result<u64, Error> {
    let endpoint = layout.field("endpoint")?;
    match endpoint {
        V::UInt(_) => endpoint.uint(),
        _ => endpoint.field("slot")?.uint(),
    }
}

impl Drawings {
    pub(super) fn get(&self, key: u64) -> Option<&Drawing> {
        self.entries.get(&key)
    }

    pub(super) fn admit(
        &mut self,
        key: u64,
        drawing: Drawing,
        first: &mut usize,
        pinned: impl Fn(u64) -> bool,
    ) {
        let bytes = std::mem::size_of_val(&*drawing.0);
        if bytes > MAX_BYTES {
            return;
        }
        while self.entries.len() >= MAX_CACHED || self.bytes + bytes > MAX_BYTES {
            // A full working set can exceed the cache. Do not cycle through
            // entries needed by this frame just to admit a cold layout.
            // The pinned prefix stays fixed during this frame. Inspect
            // each slot once even when every resident entry is in use.
            while self.fifo.get(*first).is_some_and(|&slot| pinned(slot)) {
                *first += 1;
            }
            let Some(old) = self.fifo.remove(*first) else {
                return;
            };
            let (glyphs, _) = self.entries.remove(&old).unwrap();
            self.bytes -= std::mem::size_of_val(&*glyphs);
        }
        self.bytes += bytes;
        self.entries.insert(key, drawing);
        self.fifo.push_back(key);
    }
}

impl Fonts {
    pub(super) fn seal(&mut self, slot: u64, drawing: Drawing) -> Result<V, Error> {
        let (glyphs, color) = &drawing;
        if self.drawings.signer.is_none() {
            self.drawings.signer = Some(
                hmac::Key::generate(hmac::HMAC_SHA256, &ring::rand::SystemRandom::new())
                    .map_err(|_| Error::Platform)?,
            );
        }
        let mut data = Vec::with_capacity(12 + GLYPH * glyphs.len() + TAG);
        data.extend(slot.to_le_bytes());
        data.extend(color);
        for g in glyphs {
            let k = g.cache_key;
            data.extend(self.handles[&k.font_id].to_le_bytes());
            data.extend(k.glyph_id.to_le_bytes());
            data.extend(k.font_size_bits.to_le_bytes());
            data.extend([k.x_bin as u8, k.y_bin as u8]);
            data.extend(k.font_weight.0.to_le_bytes());
            data.extend(k.flags.bits().to_le_bytes());
            data.extend(g.x.to_le_bytes());
            data.extend(g.y.to_le_bytes());
        }
        let tag = hmac::sign(self.drawings.signer.as_ref().unwrap(), &data);
        data.extend(tag.as_ref());
        self.drawings.admit(slot, drawing, &mut 0, |_| false);
        Ok(record([
            ("slot", V::UInt(slot.into())),
            ("drawing", V::Bytes(data)),
        ]))
    }

    // Authenticate before interpreting any guest-supplied offsets or font IDs.
    pub(super) fn restore(&self, layout: &V, key: u64) -> Result<Drawing, Error> {
        let V::Bytes(data) = layout
            .field("endpoint")?
            .field("drawing")
            .map_err(|_| Error::WrongOwner)?
        else {
            return Err(Error::WrongOwner);
        };
        let (body, tag) = data.split_at(data.len().saturating_sub(TAG));
        let signer = self.drawings.signer.as_ref().ok_or(Error::WrongOwner)?;
        hmac::verify(signer, body, tag).map_err(|_| Error::WrongOwner)?;
        if !body.starts_with(&key.to_le_bytes()) {
            return Err(Error::WrongOwner);
        }
        let bins = [
            SubpixelBin::Zero,
            SubpixelBin::One,
            SubpixelBin::Two,
            SubpixelBin::Three,
        ];
        let glyphs = body[12..]
            .chunks_exact(GLYPH)
            .map(|b| PhysicalGlyph {
                cache_key: CacheKey {
                    font_id: self.faces[&u64::from_le_bytes(b[..8].try_into().unwrap())],
                    glyph_id: u16::from_le_bytes(b[8..10].try_into().unwrap()),
                    font_size_bits: u32::from_le_bytes(b[10..14].try_into().unwrap()),
                    x_bin: bins[b[14] as usize],
                    y_bin: bins[b[15] as usize],
                    font_weight: fontdb::Weight(u16::from_le_bytes(b[16..18].try_into().unwrap())),
                    flags: CacheKeyFlags::from_bits_retain(u32::from_le_bytes(
                        b[18..22].try_into().unwrap(),
                    )),
                },
                x: i32::from_le_bytes(b[22..26].try_into().unwrap()),
                y: i32::from_le_bytes(b[26..30].try_into().unwrap()),
            })
            .collect();
        Ok((glyphs, body[8..12].try_into().unwrap()))
    }
}
