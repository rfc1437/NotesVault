//! A file that is a package of files (a zip archive, as the office programs write their
//! documents): its parts by name, each read up to a bound, so that a small file that
//! unpacks to a huge one costs no more than that.
use std::io::{Cursor, Read};

pub(crate) struct Pack(zip::ZipArchive<Cursor<Vec<u8>>>);

impl Pack {
    /// The package whose file holds `bytes`. None: no zip archive.
    pub(crate) fn open(bytes: Vec<u8>) -> Option<Pack> {
        zip::ZipArchive::new(Cursor::new(bytes)).ok().map(Pack)
    }

    /// The part named `name`, where it is there and has `max` bytes at most.
    pub(crate) fn bytes(&mut self, name: &str, max: usize) -> Option<Vec<u8>> {
        let part = self.0.by_name(name).ok()?;
        // (what the archive says of its size is not trusted: no more than `max` is read)
        let mut out = Vec::with_capacity((part.size() as usize).min(max).min(1 << 20));
        part.take(max as u64 + 1).read_to_end(&mut out).ok()?;
        (out.len() <= max).then_some(out)
    }

    /// The part named `name` as text (UTF-8, as the office formats write their XML).
    pub(crate) fn text(&mut self, name: &str, max: usize) -> Option<String> {
        let bytes = self.bytes(name, max)?;
        let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
        String::from_utf8(bytes.to_vec()).ok()
    }
}
