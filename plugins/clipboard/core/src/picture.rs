//! Plain 24/32-bit Windows DIB input. Never dereference arbitrary offsets or
//! interpret clipboard metadata as a file/URL. Store sanitized RGB PNG only.
use super::{Error, Result};
use image::{
    ExtendedColorType, ImageEncoder, ImageFormat, ImageReader, RgbImage,
    codecs::png::{CompressionType, FilterType, PngEncoder},
};
use serde::{Deserialize, Serialize};
use std::io::Cursor;

const MAX_PNG: usize = 4 * 1024 * 1024;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    #[serde(with = "encoded")]
    pub(super) png: Vec<u8>,
}

mod encoded {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use serde::{Deserialize, Deserializer, Serializer, de::Error};
    pub fn serialize<S: Serializer>(bytes: &[u8], ser: S) -> Result<S::Ok, S::Error> {
        ser.serialize_str(&STANDARD.encode(bytes))
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(de: D) -> Result<Vec<u8>, D::Error> {
        STANDARD
            .decode(String::deserialize(de)?)
            .map_err(D::Error::custom)
    }
}

fn bounds(w: u32, h: u32) -> Result<()> {
    if w == 0 || h == 0 || w > 8192 || h > 8192 || w * h > 9_000_000 {
        Err(Error::TooLarge)
    } else {
        Ok(())
    }
}

fn encode(image: &RgbImage) -> Result<Vec<u8>> {
    let mut bytes = vec![];
    PngEncoder::new_with_quality(&mut bytes, CompressionType::Fast, FilterType::NoFilter)
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            ExtendedColorType::Rgb8,
        )
        .map_err(|_| Error::Invalid)?;
    Ok(bytes)
}

impl Picture {
    pub(super) fn validate(&self) -> Result<()> {
        bounds(self.width, self.height)?;
        if self.png.len() > MAX_PNG {
            return Err(Error::TooLarge);
        }
        let size = ImageReader::with_format(Cursor::new(&self.png), ImageFormat::Png)
            .into_dimensions()
            .map_err(|_| Error::Invalid)?;
        if size != (self.width, self.height) {
            return Err(Error::Invalid);
        }
        Ok(())
    }

    pub fn from_dib(data: &[u8]) -> Result<Self> {
        if data.len() < 40 {
            return Err(Error::Invalid);
        }
        let number = |i: usize| u32::from_le_bytes(data[i..i + 4].try_into().unwrap());
        let offset = number(0) as usize;
        let width = number(4);
        let signed = number(8) as i32;
        let height = signed.unsigned_abs();
        bounds(width, height)?;
        let bits = number(12) >> 16;
        if !matches!(offset, 40 | 108 | 124)
            || !matches!(bits, 24 | 32)
            || number(12) & 0xffff != 1
            || number(16) != 0
            || number(32) != 0
        {
            return Err(Error::Invalid);
        }
        let step = (bits / 8) as usize;
        let stride = (width as usize * step).next_multiple_of(4);
        let pixels = data
            .get(offset..offset + stride * height as usize)
            .ok_or(Error::Invalid)?;
        let img = RgbImage::from_fn(width, height, |x, y| {
            let row = if signed < 0 { y } else { height - 1 - y };
            let i = row as usize * stride + x as usize * step;
            image::Rgb([pixels[i + 2], pixels[i + 1], pixels[i]])
        });
        let png = encode(&img)?;
        if png.len() > MAX_PNG {
            return Err(Error::TooLarge);
        }
        Ok(Self { width, height, png })
    }

    fn decode(&self) -> Result<RgbImage> {
        self.validate()?;
        image::load_from_memory_with_format(&self.png, ImageFormat::Png)
            .map(|img| img.into_rgb8())
            .map_err(|_| Error::Invalid)
    }

    pub fn thumbnail(&self, width: u32, height: u32) -> Result<Vec<u8>> {
        let image = self.decode()?;
        if image.width() <= width && image.height() <= height {
            return Ok(self.png.clone());
        }
        let scale =
            (width as f32 / image.width() as f32).min(height as f32 / image.height() as f32);
        encode(&image::imageops::thumbnail(
            &image,
            (image.width() as f32 * scale).max(1.) as u32,
            (image.height() as f32 * scale).max(1.) as u32,
        ))
    }

    pub fn to_dib(&self) -> Result<Vec<u8>> {
        let img = self.decode()?;
        let mut data = vec![0; 40];
        data[0..4].copy_from_slice(&40u32.to_le_bytes());
        data[4..8].copy_from_slice(&self.width.to_le_bytes());
        data[8..12].copy_from_slice(&self.height.to_le_bytes());
        data[12] = 1;
        data[14] = 32;
        for y in (0..self.height).rev() {
            for x in 0..self.width {
                let [r, g, b] = img.get_pixel(x, y).0;
                data.extend([b, g, r, 255]);
            }
        }
        Ok(data)
    }
}
