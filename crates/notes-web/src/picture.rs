//! A picture of a page as the browser took it, made into one that may go to the model
//! (WEBSCRAPEPLAN §5.2): at most `SHOT_WIDTH` wide (scaled down), `SHOT_HEIGHT` tall (a
//! taller page is cut there, and said so), `SHOT_BYTES` large (PNG where that fits, else
//! JPEG, smaller until it fits). Done on a thread of its own (`Host`): a whole page is
//! tens of megabytes as pixels.
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat};
use notes_core::web::{Picture, SHOT_BYTES, SHOT_HEIGHT, SHOT_WIDTH};
use std::io::Cursor;

/// How good the JPEG is, where PNG is too large.
const QUALITY: u8 = 80;
/// The narrowest a picture is made to fit `SHOT_BYTES`: below it, there is none.
const NARROWEST: u32 = 320;

/// The picture `raw` (PNG, or any form `image` reads) within the bounds; or why there is
/// none, as a sentence's end ("it could not be read: …"). `whole`: it is of a whole page,
/// which the browser takes down to `WHOLE_MAX` pixels: one that tall may go on below.
pub fn fit(raw: &[u8], whole: bool) -> Result<Picture, String> {
    let taken = image::load_from_memory(raw)
        .map_err(|e| format!("what the browser gave could not be read as a picture ({e})"))?;
    let cut_off = whole && taken.height() >= crate::WHOLE_MAX;
    let mut shown = if taken.width() > SHOT_WIDTH {
        taken.resize(SHOT_WIDTH, u32::MAX, FilterType::Triangle)
    } else {
        taken
    };
    let mut note = None;
    if shown.height() > SHOT_HEIGHT {
        note = Some(format!(
            "The page is taller than the picture: it shows the top {SHOT_HEIGHT} of {} pixels.",
            shown.height()
        ));
        shown = shown.crop_imm(0, 0, shown.width(), SHOT_HEIGHT);
    } else if cut_off {
        note = Some(format!(
            "The page may go on below the picture: a whole page is taken down to {} pixels at most.",
            crate::WHOLE_MAX
        ));
    }
    let picture = |bytes: Vec<u8>, mime, shown: &DynamicImage, note: &Option<String>| Picture {
        bytes,
        mime,
        width: shown.width(),
        height: shown.height(),
        note: note.clone(),
    };
    let png = encode_png(&shown)?;
    if png.len() <= SHOT_BYTES {
        return Ok(picture(png, "image/png", &shown, &note));
    }
    // (no alpha in a JPEG: the page is drawn on white)
    let mut flat = DynamicImage::ImageRgb8(shown.to_rgb8());
    loop {
        let jpeg = encode_jpeg(&flat)?;
        if jpeg.len() <= SHOT_BYTES {
            return Ok(picture(jpeg, "image/jpeg", &flat, &note));
        }
        let narrower = flat.width() * 3 / 4;
        if narrower < NARROWEST {
            return Err(format!(
                "the picture is larger than {} kB even at {} pixels wide",
                SHOT_BYTES / 1000,
                flat.width()
            ));
        }
        flat = flat.resize(narrower, u32::MAX, FilterType::Triangle);
    }
}

fn encode_png(image: &DynamicImage) -> Result<Vec<u8>, String> {
    let mut out = Cursor::new(vec![]);
    image
        .write_to(&mut out, ImageFormat::Png)
        .map_err(|e| format!("the picture could not be written ({e})"))?;
    Ok(out.into_inner())
}

fn encode_jpeg(image: &DynamicImage) -> Result<Vec<u8>, String> {
    let mut out = vec![];
    JpegEncoder::new_with_quality(&mut out, QUALITY)
        .encode_image(image)
        .map_err(|e| format!("the picture could not be written ({e})"))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage, Rgba, RgbaImage};

    fn png_of(image: DynamicImage) -> Vec<u8> {
        encode_png(&image).unwrap()
    }

    /// A small picture goes as it is, as PNG; a wide one is scaled to the width; a tall one
    /// is cut at the height, and said so; what is no picture says why.
    #[test]
    fn a_picture_is_brought_within_the_bounds() {
        let small = png_of(DynamicImage::ImageRgba8(RgbaImage::from_pixel(
            100,
            50,
            Rgba([10, 20, 30, 255]),
        )));
        let fitted = fit(&small, false).unwrap();
        assert_eq!(
            (fitted.mime, fitted.width, fitted.height, fitted.note),
            ("image/png", 100, 50, None)
        );
        let wide = png_of(DynamicImage::ImageRgb8(RgbImage::from_pixel(
            2560,
            1600,
            Rgb([255, 255, 255]),
        )));
        let fitted = fit(&wide, false).unwrap();
        assert_eq!((fitted.width, fitted.height), (SHOT_WIDTH, 800));
        assert!(fitted.note.is_none());
        let tall = png_of(DynamicImage::ImageRgb8(RgbImage::from_pixel(
            1280,
            9000,
            Rgb([255, 255, 255]),
        )));
        let fitted = fit(&tall, true).unwrap();
        assert_eq!((fitted.width, fitted.height), (1280, SHOT_HEIGHT));
        assert_eq!(
            fitted.note.as_deref(),
            Some("The page is taller than the picture: it shows the top 8000 of 9000 pixels.")
        );
        assert_eq!(
            image::load_from_memory(&fitted.bytes).unwrap().height(),
            SHOT_HEIGHT
        );
        // (a whole page as tall as the browser takes it: it may go on below)
        let capped = png_of(DynamicImage::ImageRgb8(RgbImage::from_pixel(
            1280,
            crate::WHOLE_MAX,
            Rgb([255, 255, 255]),
        )));
        let fitted = fit(&capped, true).unwrap();
        assert_eq!((fitted.width, fitted.height), (1280, SHOT_HEIGHT));
        assert_eq!(
            fitted.note.as_deref(),
            Some(
                "The page may go on below the picture: a whole page is taken down to 8000 pixels at most."
            )
        );
        assert_eq!(fit(&capped, false).unwrap().note, None);
        let not = fit(b"hi", false).unwrap_err();
        assert!(
            not.starts_with("what the browser gave could not be read"),
            "{not}"
        );
    }

    /// A picture whose PNG is too large goes as JPEG, scaled down as far as that takes.
    #[test]
    fn a_large_picture_is_made_small_enough() {
        // (noise: PNG cannot make it small)
        let mut seed = 7u32;
        let noisy = RgbImage::from_fn(1280, 2000, |_, _| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let b = seed.to_le_bytes();
            Rgb([b[1], b[2], b[3]])
        });
        let raw = png_of(DynamicImage::ImageRgb8(noisy));
        assert!(raw.len() > SHOT_BYTES);
        let fitted = fit(&raw, false).unwrap();
        assert_eq!(fitted.mime, "image/jpeg");
        assert!(fitted.bytes.len() <= SHOT_BYTES, "{}", fitted.bytes.len());
        let read = image::load_from_memory(&fitted.bytes).unwrap();
        assert_eq!((read.width(), read.height()), (fitted.width, fitted.height));
        assert!(fitted.width < 1280 && fitted.width >= NARROWEST);
        assert!(fitted.height.abs_diff(fitted.width * 2000 / 1280) <= 1);
    }
}
