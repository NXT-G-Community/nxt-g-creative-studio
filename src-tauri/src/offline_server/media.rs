//! Uploaded content: multipart bodies, image type and size from the file header, and font conversion.
//! The bytes decide what a file is; names and declared types come from outside and are not trusted.
use std::collections::HashMap;
use std::io::{Read, Write};

use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;

use super::fault::{Fault, Outcome};

pub const MAX_MEDIA_BYTES: usize = 100 * 1024 * 1024;
pub const MAX_FONT_BYTES: usize = 30 * 1024 * 1024;

// --- multipart/form-data

#[derive(Debug, Clone)]
pub struct Upload {
    pub filename: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Default)]
pub struct Form {
    pub fields: Vec<(String, String)>,
    pub files: HashMap<String, Upload>,
}

pub fn parse_multipart(content_type: &str, body: &[u8]) -> Outcome<Form> {
    let malformed = |hint: &str| Fault::validation("invalid-multipart", hint.to_owned());
    let boundary = content_type
        .split(';')
        .skip(1)
        .filter_map(|part| part.trim().split_once('='))
        .find(|(name, _)| name.eq_ignore_ascii_case("boundary"))
        .map(|(_, value)| value.trim_matches('"'))
        .filter(|value| !value.is_empty() && value.len() <= 200)
        .ok_or_else(|| malformed("the multipart boundary is missing"))?;
    let delimiter = format!("--{boundary}").into_bytes();
    let separator = [b"\r\n".as_slice(), &delimiter].concat();

    let mut form = Form::default();
    let mut rest = body.strip_prefix(delimiter.as_slice()).ok_or_else(|| malformed("the first boundary is missing"))?;
    loop {
        if rest.starts_with(b"--") {
            return Ok(form);
        }
        let part = rest.strip_prefix(b"\r\n").ok_or_else(|| malformed("unexpected text after a boundary"))?;
        let head_end = find(part, b"\r\n\r\n").ok_or_else(|| malformed("a part has no header"))?;
        let head = std::str::from_utf8(&part[..head_end]).map_err(|_| malformed("a part header is not UTF-8"))?;
        let content = &part[head_end + 4..];
        let end = find(content, &separator).ok_or_else(|| malformed("the last boundary is missing"))?;
        rest = &content[end + separator.len()..];

        let disposition = head
            .split("\r\n")
            .filter_map(|line| line.split_once(':'))
            .find(|(name, _)| name.eq_ignore_ascii_case("content-disposition"))
            .map(|(_, value)| value)
            .ok_or_else(|| malformed("a part has no content-disposition"))?;
        let name = parameter(disposition, "name").ok_or_else(|| malformed("a part has no name"))?;
        match parameter(disposition, "filename") {
            Some(filename) => {
                form.files.insert(name, Upload { filename, bytes: content[..end].to_vec() });
            }
            None => {
                let text = std::str::from_utf8(&content[..end]).map_err(|_| malformed("a field is not UTF-8"))?;
                form.fields.push((name, text.to_owned()));
            }
        }
    }
}

/// A quoted parameter. Browsers write `"` inside a name as `%22` and line breaks as `%0D%0A`.
fn parameter(disposition: &str, name: &str) -> Option<String> {
    let marker = format!("; {name}=\"");
    let start = disposition.find(&marker)? + marker.len();
    let value = &disposition[start..];
    let end = value.find('"')?;
    Some(value[..end].replace("%22", "\"").replace("%0D", "\r").replace("%0A", "\n"))
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    let first = *needle.first()?;
    let mut from = 0;
    while let Some(offset) = haystack[from..].iter().position(|byte| *byte == first) {
        let at = from + offset;
        if haystack[at..].starts_with(needle) {
            return Some(at);
        }
        from = at + 1;
    }
    None
}

// --- images

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageInfo {
    pub mtype: &'static str,
    pub width: i64,
    pub height: i64,
}

/// Type and displayed size of an image. PNG, JPEG, GIF, WebP and SVG, the types Penpot accepts.
pub fn inspect_image(bytes: &[u8]) -> Outcome<ImageInfo> {
    if bytes.len() > MAX_MEDIA_BYTES {
        return Err(Fault::new(400, "restriction", "media-max-file-size-reached", "the image is larger than 100 MB"));
    }
    let info = png(bytes).or_else(|| gif(bytes)).or_else(|| webp(bytes)).or_else(|| jpeg(bytes)).or_else(|| svg(bytes));
    info.filter(|info| info.width > 0 && info.height > 0).ok_or_else(|| {
        Fault::validation("media-type-not-allowed", "the file is not a PNG, JPEG, GIF, WebP or SVG image")
    })
}

fn be16(bytes: &[u8], at: usize) -> Option<i64> {
    bytes.get(at..at + 2).map(|b| i64::from(u16::from_be_bytes([b[0], b[1]])))
}

fn be32(bytes: &[u8], at: usize) -> Option<u32> {
    bytes.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

fn le16(bytes: &[u8], at: usize) -> Option<i64> {
    bytes.get(at..at + 2).map(|b| i64::from(u16::from_le_bytes([b[0], b[1]])))
}

fn le24(bytes: &[u8], at: usize) -> Option<i64> {
    bytes.get(at..at + 3).map(|b| i64::from(u32::from_le_bytes([b[0], b[1], b[2], 0])))
}

fn png(bytes: &[u8]) -> Option<ImageInfo> {
    let rest = bytes.strip_prefix(b"\x89PNG\r\n\x1a\n")?;
    (rest.get(4..8)? == b"IHDR").then_some(())?;
    Some(ImageInfo { mtype: "image/png", width: be32(rest, 8)?.into(), height: be32(rest, 12)?.into() })
}

fn gif(bytes: &[u8]) -> Option<ImageInfo> {
    (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")).then_some(())?;
    Some(ImageInfo { mtype: "image/gif", width: le16(bytes, 6)?, height: le16(bytes, 8)? })
}

fn webp(bytes: &[u8]) -> Option<ImageInfo> {
    (bytes.starts_with(b"RIFF") && bytes.get(8..12)? == b"WEBP").then_some(())?;
    let (width, height) = match bytes.get(12..16)? {
        b"VP8X" => (le24(bytes, 24)? + 1, le24(bytes, 27)? + 1),
        b"VP8L" => {
            let bits = bytes.get(21..25).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))?;
            (i64::from(bits & 0x3fff) + 1, i64::from((bits >> 14) & 0x3fff) + 1)
        }
        b"VP8 " => (le16(bytes, 26)? & 0x3fff, le16(bytes, 28)? & 0x3fff),
        _ => return None,
    };
    Some(ImageInfo { mtype: "image/webp", width, height })
}

fn jpeg(bytes: &[u8]) -> Option<ImageInfo> {
    bytes.starts_with(b"\xff\xd8\xff").then_some(())?;
    let (mut at, mut rotated) = (2, false);
    loop {
        while *bytes.get(at)? == 0xff && *bytes.get(at + 1)? == 0xff {
            at += 1;
        }
        (*bytes.get(at)? == 0xff).then_some(())?;
        let marker = *bytes.get(at + 1)?;
        // These two kinds stand alone, without a length.
        if matches!(marker, 0x01 | 0xd0..=0xd7) {
            at += 2;
            continue;
        }
        let length = usize::try_from(be16(bytes, at + 2)?).ok()?;
        match marker {
            // Start of frame; C4, C8 and CC in this range are other segments.
            0xc0..=0xcf if !matches!(marker, 0xc4 | 0xc8 | 0xcc) => {
                let (height, width) = (be16(bytes, at + 5)?, be16(bytes, at + 7)?);
                let (width, height) = if rotated { (height, width) } else { (width, height) };
                return Some(ImageInfo { mtype: "image/jpeg", width, height });
            }
            0xe1 => rotated = rotated || exif_is_rotated(bytes.get(at + 4..at + 2 + length)?).unwrap_or(false),
            _ => {}
        }
        at += 2 + length;
    }
}

/// EXIF orientations 5 to 8 turn the picture by 90 degrees, and browsers show it turned.
fn exif_is_rotated(segment: &[u8]) -> Option<bool> {
    let tiff = segment.strip_prefix(b"Exif\0\0")?;
    let little = tiff.starts_with(b"II");
    let u16_at = |at| if little { le16(tiff, at) } else { be16(tiff, at) };
    let directory = if little { be32(tiff, 4)?.swap_bytes() } else { be32(tiff, 4)? } as usize;
    let count = usize::try_from(u16_at(directory)?).ok()?;
    (0..count)
        .map(|index| directory + 2 + index * 12)
        // Ends with the segment: a file can claim 65535 entries in every one of millions of segments.
        .map_while(|entry| Some((entry, u16_at(entry)?)))
        .find(|(_, tag)| *tag == 0x0112)
        .and_then(|(entry, _)| u16_at(entry + 8))
        .map(|orientation| (5..=8).contains(&orientation))
}

fn svg(bytes: &[u8]) -> Option<ImageInfo> {
    let text = std::str::from_utf8(bytes).ok()?.trim_start_matches('\u{feff}').trim_start();
    text.starts_with('<').then_some(())?;
    let start = text.find("<svg")?;
    // Only a prolog, comments and a doctype may stand before the root element.
    let prolog = text[..start].trim_start();
    (prolog.is_empty() || prolog.starts_with("<?") || prolog.starts_with("<!")).then_some(())?;
    let root = &text[start + 4..];
    let root = &root[..root.find('>')?];
    let attribute = |name: &str| {
        let mut rest = root;
        loop {
            let at = rest.find(name)?;
            let boundary = rest[..at].chars().next_back().is_some_and(char::is_whitespace);
            rest = &rest[at + name.len()..];
            if let Some(value) = rest.trim_start().strip_prefix('=').filter(|_| boundary) {
                let value = value.trim_start();
                let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
                return value[1..].split(quote).next();
            }
        }
    };
    let length = |name| {
        let value = attribute(name)?;
        let number: f64 = value.trim().trim_end_matches("px").trim().parse().ok()?;
        (number.is_finite() && number > 0.0).then_some(number)
    };
    let view_box: Vec<f64> = attribute("viewBox")
        .map(|value| value.split([' ', ',', '\n', '\t']).filter_map(|part| part.parse().ok()).collect())
        .unwrap_or_default();
    let (box_width, box_height) = match view_box.as_slice() {
        [_, _, width, height] if *width > 0.0 && *height > 0.0 => (*width, *height),
        _ => (100.0, 100.0),
    };
    let (width, height) = match (length("width"), length("height")) {
        (Some(width), Some(height)) => (width, height),
        (Some(width), None) => (width, width * box_height / box_width),
        (None, Some(height)) => (height * box_width / box_height, height),
        (None, None) => (box_width, box_height),
    };
    let whole = |value: f64| value.round().clamp(1.0, 1e9) as i64;
    Some(ImageInfo { mtype: "image/svg+xml", width: whole(width), height: whole(height) })
}

// --- fonts

/// The formats of one font variant, `None` when it was not uploaded and cannot be made.
#[derive(Debug, Default)]
pub struct FontFiles {
    pub ttf: Option<Vec<u8>>,
    pub otf: Option<Vec<u8>>,
    pub woff1: Option<Vec<u8>>,
    pub woff2: Option<Vec<u8>>,
}

impl FontFiles {
    pub fn add(&mut self, bytes: Vec<u8>) -> Outcome<()> {
        if bytes.len() > MAX_FONT_BYTES {
            return Err(Fault::new(400, "restriction", "font-max-file-size-reached", "the font is larger than 30 MB"));
        }
        let slot = match bytes.get(..4) {
            Some(b"\0\x01\0\0" | b"true") => &mut self.ttf,
            Some(b"OTTO") => &mut self.otf,
            Some(b"wOFF") => &mut self.woff1,
            Some(b"wOF2") => &mut self.woff2,
            _ => return Err(Fault::validation("invalid-font-upload", "the file is not a TTF, OTF, WOFF or WOFF2 font")),
        };
        *slot = Some(bytes);
        Ok(())
    }

    /// The canvas reads the plain font (`ttf`) and the interface reads the WOFF file, so both must exist.
    pub fn complete(mut self) -> Outcome<Self> {
        if self.ttf.is_none() && self.otf.is_none() {
            let Some(woff) = &self.woff1 else {
                let hint = "WOFF2 fonts cannot be converted offline; upload the TTF, OTF or WOFF file of this font";
                return Err(Fault::validation("invalid-font-upload", hint));
            };
            let plain = woff_to_sfnt(woff).ok_or_else(|| {
                Fault::validation("invalid-font-upload", "the WOFF file is damaged")
            })?;
            if plain.starts_with(b"OTTO") {
                self.otf = Some(plain);
            } else {
                self.ttf = Some(plain);
            }
        }
        if self.woff1.is_none() {
            let plain = self.ttf.as_ref().or(self.otf.as_ref()).map(Vec::as_slice).unwrap_or_default();
            let woff = sfnt_to_woff(plain)
                .ok_or_else(|| Fault::validation("invalid-font-upload", "the font file is damaged"))?;
            self.woff1 = Some(woff);
        }
        Ok(self)
    }
}

struct Table<'a> {
    tag: [u8; 4],
    checksum: u32,
    data: std::borrow::Cow<'a, [u8]>,
}

fn align4(length: usize) -> usize {
    length.div_ceil(4) * 4
}

fn sfnt_to_woff(font: &[u8]) -> Option<Vec<u8>> {
    let count = usize::try_from(be16(font, 4)?).ok()?;
    let mut directory = Vec::new();
    let mut body = Vec::new();
    let mut plain_size = 12 + 16 * count;
    let body_start = 44 + 20 * count;
    for index in 0..count {
        let entry = 12 + 16 * index;
        let (checksum, offset, length) = (be32(font, entry + 4)?, be32(font, entry + 8)?, be32(font, entry + 12)?);
        let data = font.get(offset as usize..(offset as usize).checked_add(length as usize)?)?;
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(data).ok()?;
        let packed = encoder.finish().ok()?;
        let stored = if packed.len() < data.len() { packed.as_slice() } else { data };
        directory.extend_from_slice(font.get(entry..entry + 4)?);
        for value in [u32::try_from(body_start + body.len()).ok()?, stored.len() as u32, length, checksum] {
            directory.extend_from_slice(&value.to_be_bytes());
        }
        body.extend_from_slice(stored);
        body.resize(align4(body.len()), 0);
        plain_size += align4(data.len());
    }
    let mut woff = b"wOFF".to_vec();
    woff.extend_from_slice(font.get(..4)?);
    woff.extend_from_slice(&u32::try_from(body_start + body.len()).ok()?.to_be_bytes());
    woff.extend_from_slice(&u16::try_from(count).ok()?.to_be_bytes());
    woff.extend_from_slice(&[0, 0]);
    woff.extend_from_slice(&u32::try_from(plain_size).ok()?.to_be_bytes());
    woff.extend_from_slice(&[0, 1, 0, 0]);
    woff.extend_from_slice(&[0; 20]);
    woff.extend_from_slice(&directory);
    woff.extend_from_slice(&body);
    Some(woff)
}

fn woff_to_sfnt(woff: &[u8]) -> Option<Vec<u8>> {
    let count = usize::try_from(be16(woff, 12)?).ok()?;
    let mut tables = Vec::with_capacity(count);
    let mut total = 0;
    for index in 0..count {
        let entry = 44 + 20 * index;
        let tag: [u8; 4] = woff.get(entry..entry + 4)?.try_into().ok()?;
        let offset = be32(woff, entry + 4)? as usize;
        let (stored, length) = (be32(woff, entry + 8)? as usize, be32(woff, entry + 12)? as usize);
        total += length;
        (total <= 4 * MAX_FONT_BYTES).then_some(())?;
        let raw = woff.get(offset..offset.checked_add(stored)?)?;
        let data = if stored == length {
            raw.into()
        } else {
            let mut plain = Vec::with_capacity(length);
            ZlibDecoder::new(raw).take(length as u64 + 1).read_to_end(&mut plain).ok()?;
            (plain.len() == length).then_some(())?;
            plain.into()
        };
        tables.push(Table { tag, checksum: be32(woff, entry + 16)?, data });
    }
    let entries = u16::try_from(count).ok().filter(|count| *count > 0)?;
    let selector = entries.ilog2() as u16;
    let range = 16u16 << selector;
    let mut font = woff.get(4..8)?.to_vec();
    for value in [entries, range, selector, (16 * entries).checked_sub(range)?] {
        font.extend_from_slice(&value.to_be_bytes());
    }
    let mut offset = 12 + 16 * count;
    for table in &tables {
        font.extend_from_slice(&table.tag);
        for value in [table.checksum, u32::try_from(offset).ok()?, table.data.len() as u32] {
            font.extend_from_slice(&value.to_be_bytes());
        }
        offset += align4(table.data.len());
    }
    for table in &tables {
        font.extend_from_slice(&table.data);
        font.resize(align4(font.len()), 0);
    }
    Some(font)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_multipart_fields_and_files() {
        let body = b"--XX\r\nContent-Disposition: form-data; name=\"id\"\r\n\r\n42\r\n--XX\r\nContent-Disposition: \
            form-data; name=\"content\"; filename=\"a%22b.png\"\r\nContent-Type: image/png\r\n\r\n\r\n--X\r\ndata\r\n--XX--\r\n";
        let form = parse_multipart("multipart/form-data; boundary=XX", body).unwrap();
        assert_eq!(form.fields, [("id".to_owned(), "42".to_owned())]);
        let upload = &form.files["content"];
        assert_eq!((upload.filename.as_str(), upload.bytes.as_slice()), ("a\"b.png", b"\r\n--X\r\ndata".as_slice()));
        assert!(parse_multipart("multipart/form-data; boundary=XX", b"--XX\r\nno header").is_err());
        assert!(parse_multipart("multipart/form-data", body).is_err());
    }

    #[test]
    fn reads_image_headers() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        png.extend_from_slice(&[0, 0, 1, 0, 0, 0, 0, 32, 8, 6]);
        assert_eq!(inspect_image(&png).unwrap(), ImageInfo { mtype: "image/png", width: 256, height: 32 });
        let gif = b"GIF89a\x05\0\x07\0\0";
        assert_eq!(inspect_image(gif).unwrap(), ImageInfo { mtype: "image/gif", width: 5, height: 7 });

        // Orientation 6 (turned by 90 degrees), then a frame of 100 by 50.
        let mut jpeg = b"\xff\xd8\xff\xe1\0\x22Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0".to_vec();
        jpeg.extend_from_slice(&[0, 0, 0, 0]);
        jpeg.extend_from_slice(b"\xff\xc0\0\x11\x08\0\x32\0\x64\x03");
        assert_eq!(inspect_image(&jpeg).unwrap(), ImageInfo { mtype: "image/jpeg", width: 50, height: 100 });
        let alone = b"\xff\xd8\xff\x01\xff\xd0\xff\xc0\0\x0b\x08\0\x05\0\x06\x03";
        assert_eq!(inspect_image(alone).unwrap(), ImageInfo { mtype: "image/jpeg", width: 6, height: 5 });

        let svg = |text: &str| inspect_image(text.as_bytes()).map(|info| (info.width, info.height)).ok();
        assert_eq!(svg("<?xml version='1.0'?><svg viewBox='0 0 24 12'></svg>"), Some((24, 12)));
        assert_eq!(svg("<svg stroke-width=\"3\" width=\"48px\" viewBox=\"0 0 24 12\"/>"), Some((48, 24)));
        assert_eq!(svg("<html><svg></svg></html>"), None);
        assert!(inspect_image(b"MZ\x90\0").is_err());
    }

    #[test]
    fn converts_fonts_both_ways() {
        let table = [b"abcd".repeat(50), b"xyz".to_vec()];
        let mut font = b"\0\x01\0\0\0\x02\0\x20\0\x01\0\0".to_vec();
        for (tag, offset, data) in [(b"aaaa", 44u32, &table[0]), (b"bbbb", 244, &table[1])] {
            font.extend_from_slice(tag);
            for value in [7, offset, data.len() as u32] {
                font.extend_from_slice(&value.to_be_bytes());
            }
        }
        font.extend_from_slice(&table[0]);
        font.extend_from_slice(&table[1]);
        font.push(0);
        let woff = sfnt_to_woff(&font).unwrap();
        assert!(woff.starts_with(b"wOFF") && woff.len() < font.len());
        assert_eq!(woff_to_sfnt(&woff).unwrap(), font);

        let mut files = FontFiles::default();
        files.add(woff.clone()).unwrap();
        assert_eq!(files.complete().unwrap().ttf.unwrap(), font);
        let mut files = FontFiles::default();
        files.add(b"wOF2....".to_vec()).unwrap();
        assert!(files.complete().is_err());
        assert!(woff_to_sfnt(&woff[..60]).is_none());
    }
}
