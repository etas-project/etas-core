use super::{Error, V, Value, dimensions, id, record};
use std::collections::HashMap;
use tiny_skia::Pixmap;

const MAX_IMAGE_BYTES: usize = 128 << 20;
const MAX_IMAGES: usize = 65536;

#[derive(Default)]
pub(super) struct Images {
    // A closed entry is a tombstone for idempotent close. Unknown endpoints
    // were never issued by this application, even if another app owns them.
    images: HashMap<u64, Option<Pixmap>>,
    used: usize,
}

pub(super) fn pixel_rect(value: &V, image: &Pixmap) -> Result<(u32, u32, u32, u32), Error> {
    let x = u32::try_from(value.field("x")?.uint()?).map_err(|_| Error::InvalidInput)?;
    let y = u32::try_from(value.field("y")?.uint()?).map_err(|_| Error::InvalidInput)?;
    let (w, h) = dimensions(value.field("size")?)?;
    if x.checked_add(w).is_none_or(|r| r > image.width())
        || y.checked_add(h).is_none_or(|b| b > image.height())
    {
        return Err(Error::InvalidInput);
    }
    Ok((x, y, w, h))
}

fn pixels(value: &V) -> Result<(u32, u32, &[u8]), Error> {
    let (width, height) = dimensions(value.field("size")?)?;
    let V::Bytes(bytes) = value.field("rgba")? else {
        return Err(Error::InvalidInput);
    };
    if width as usize * height as usize * 4 != bytes.len() {
        return Err(Error::InvalidInput);
    }
    Ok((width, height, bytes))
}

fn copy_rgba(image: &mut Pixmap, x: u32, y: u32, width: u32, bytes: &[u8]) {
    let stride = image.width() as usize * 4;
    for (row, source) in bytes.chunks_exact(width as usize * 4).enumerate() {
        let start = (row + y as usize) * stride + x as usize * 4;
        let dest = &mut image.data_mut()[start..start + source.len()];
        for (rgba, pixel) in source.chunks_exact(4).zip(dest.chunks_exact_mut(4)) {
            for c in 0..3 {
                pixel[c] = ((u16::from(rgba[c]) * u16::from(rgba[3]) + 127) / 255) as u8;
            }
            pixel[3] = rgba[3];
        }
    }
}

impl Images {
    pub(super) fn get(&self, handle: &V) -> Result<&Pixmap, Error> {
        self.images
            .get(&handle.endpoint()?)
            .ok_or(Error::WrongOwner)?
            .as_ref()
            .ok_or(Error::Closed)
    }

    pub(super) fn create(&mut self, data: &V) -> Result<V, Error> {
        let (w, h, rgba) = pixels(data)?;
        if self.images.len() >= MAX_IMAGES || self.used + rgba.len() > MAX_IMAGE_BYTES {
            return Err(Error::LimitExceeded);
        }
        let mut image = Pixmap::new(w, h).ok_or(Error::LimitExceeded)?;
        copy_rgba(&mut image, 0, 0, w, rgba);
        self.used += rgba.len();
        let key = id();
        self.images.insert(key, Some(image));
        Ok(record([("endpoint", V::UInt(key.into()))]))
    }

    pub(super) fn update(&mut self, handle: &V, region: &V, data: &V) -> Result<V, Error> {
        let image = self
            .images
            .get_mut(&handle.endpoint()?)
            .ok_or(Error::WrongOwner)?
            .as_mut()
            .ok_or(Error::Closed)?;
        let (x, y, w, h) = pixel_rect(region, image)?;
        let (width, height, rgba) = pixels(data)?;
        if (width, height) != (w, h) {
            return Err(Error::InvalidInput);
        }
        copy_rgba(image, x, y, w, rgba);
        Ok(V::Unit)
    }

    pub(super) fn close(&mut self, handle: &V) -> Result<V, Error> {
        if let Some(image) = self
            .images
            .get_mut(&handle.endpoint()?)
            .ok_or(Error::WrongOwner)?
            .take()
        {
            self.used -= image.data().len();
        }
        Ok(V::Unit)
    }
}
