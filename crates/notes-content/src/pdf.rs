//! The pages of a PDF as pictures, for a frontend that draws them: how large each page is,
//! and its pixels at a scale. Rendering a page takes a while; a frontend does it on a thread
//! of its own, and only for the pages in sight.
use hayro::hayro_syntax::page::Pages;

/// A PDF that was opened.
pub struct Pdf(hayro::hayro_syntax::Pdf);

/// The picture of a page: `width` × `height` pixels of red, green, blue and alpha, the
/// colours multiplied by their alpha, on white.
pub struct Pixels {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

impl Pdf {
    /// The PDF these bytes are; none where they are none that can be read.
    pub fn open(data: Vec<u8>) -> Option<Pdf> {
        hayro::hayro_syntax::Pdf::new(data).ok().map(Pdf)
    }

    /// The sizes of its pages as they are shown (turned as the page says), in PDF points.
    pub fn sizes(&self) -> Vec<(f32, f32)> {
        self.0
            .pages()
            .iter()
            .map(|p| p.render_dimensions())
            .collect()
    }

    /// What renders its pages. Kept for all of them: what one page read of the fonts and
    /// pictures of the file is there for the next.
    pub fn renderer(&self) -> Renderer<'_> {
        Renderer {
            pages: self.0.pages(),
            cache: hayro::RenderCache::new(),
        }
    }
}

/// The pages of a `Pdf`, rendered one at a time.
pub struct Renderer<'a> {
    pages: &'a Pages<'a>,
    cache: hayro::RenderCache<'a>,
}

impl Renderer<'_> {
    /// The picture of page `i` (from 0), `scale` pixels to a PDF point. None: no such page.
    pub fn page(&self, i: usize, scale: f32) -> Option<Pixels> {
        let page = self.pages.get(i)?;
        let settings = hayro::PixmapSettings {
            x_scale: scale,
            y_scale: scale,
            bg_color: hayro::vello_cpu::color::palette::css::WHITE,
        };
        let pm = hayro::render(
            page,
            &self.cache,
            &hayro::hayro_interpret::InterpreterSettings::default(),
            &hayro::RenderSettings::default(),
            &settings,
        );
        Some(Pixels {
            width: usize::from(pm.width()),
            height: usize::from(pm.height()),
            rgba: pm.data_as_u8_slice().to_vec(),
        })
    }
}
