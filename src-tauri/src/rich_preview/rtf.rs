//! 只读 RTF 正文和基本字符格式，忽略对象、域指令和外部资源。
use super::{
    style::{pixels, Style},
    Paragraph, Preview, MAX_HTML_BYTES,
};
use windows::Win32::Globalization::{MultiByteToWideChar, MB_ERR_INVALID_CHARS};

#[derive(Clone, Copy, Default)]
struct Group {
    style: Style,
    skip: bool,
    hidden: bool,
    colors: bool,
    fallback: usize,
    page: u32,
}

#[derive(Default)]
struct Reader {
    group: Group,
    stack: Vec<Group>,
    text: Paragraph,
    bytes: Vec<u8>,
    units: Vec<u16>,
    colors: Vec<Option<u32>>,
    rgb: Option<u32>,
    skip_chars: usize,
    truncated: bool,
}

pub(super) fn parse(input: &[u8]) -> Option<Preview> {
    if input.len() > MAX_HTML_BYTES || !input.starts_with(br"{\rtf1") {
        return None;
    }
    let mut reader = Reader::default();
    reader.group.fallback = 1;
    reader.group.page = 1252;
    let mut cursor = Cursor(input);
    while let Some(byte) = cursor.next() {
        reader.step(byte, &mut cursor)?;
        if reader.stack.is_empty() || reader.truncated {
            break;
        }
    }
    if !reader.truncated && !reader.stack.is_empty() {
        return None;
    }
    reader.flush()?;
    Some(Preview {
        links: Vec::new(),
        blocks: vec![reader.text.block()?],
        truncated: reader.truncated,
        linked_images: false,
    })
}

struct Cursor<'a>(&'a [u8]);
impl<'a> Cursor<'a> {
    fn next(&mut self) -> Option<u8> {
        let (&first, rest) = self.0.split_first()?;
        self.0 = rest;
        Some(first)
    }
    fn word(&mut self) -> Option<(&'a str, Option<i32>)> {
        let length = self
            .0
            .iter()
            .take_while(|b| b.is_ascii_alphabetic())
            .count();
        let word = std::str::from_utf8(self.0.get(..length)?).ok()?;
        self.0 = self.0.get(length..)?;
        let sign = usize::from(self.0.starts_with(b"-"));
        let digits = self.0[sign..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count();
        let value = if digits == 0 {
            None
        } else {
            let raw = std::str::from_utf8(&self.0[..sign + digits]).ok()?;
            self.0 = &self.0[sign + digits..];
            Some(raw.parse().ok()?)
        };
        self.0 = self.0.strip_prefix(b" ").unwrap_or(self.0);
        Some((word, value))
    }
}

impl Reader {
    fn step(&mut self, byte: u8, cursor: &mut Cursor<'_>) -> Option<()> {
        match byte {
            b'{' => {
                self.flush()?;
                if self.stack.len() >= 64 {
                    return None;
                }
                self.stack.push(self.group);
                self.skip_chars = 0;
            }
            b'}' => {
                self.flush()?;
                self.group = self.stack.pop()?;
                self.skip_chars = 0;
            }
            b'\\' => return self.control(cursor),
            b'\r' | b'\n' => {}
            b';' if self.group.colors && self.colors.len() < 256 => {
                self.colors.push(self.rgb.take())
            }
            ch => self.byte(ch),
        }
        Some(())
    }
    fn byte(&mut self, ch: u8) {
        if self.skip_chars != 0 {
            self.skip_chars -= 1;
            return;
        }
        if !self.group.skip && !self.group.hidden {
            self.bytes.push(ch);
        }
    }
    fn control(&mut self, cursor: &mut Cursor<'_>) -> Option<()> {
        if !cursor.0.first()?.is_ascii_alphabetic() {
            return self.symbol(cursor);
        }
        let (word, value) = cursor.word()?;
        if word == "bin" {
            cursor.0 = cursor.0.get(usize::try_from(value?).ok()?..)?;
            return Some(());
        }
        if self.group.colors {
            self.channel(word, value);
            return Some(());
        }
        if self.group.skip {
            return Some(());
        }
        if word == "u" {
            self.decode()?;
            if !self.group.hidden {
                self.units.push(value? as u16);
            }
            self.skip_chars = self.group.fallback;
            return Some(());
        }
        self.flush()?;
        self.apply(word, value);
        Some(())
    }
    fn symbol(&mut self, cursor: &mut Cursor<'_>) -> Option<()> {
        match cursor.next()? {
            b'\'' => {
                let hi = (cursor.next()? as char).to_digit(16)?;
                let lo = (cursor.next()? as char).to_digit(16)?;
                self.byte((hi * 16 + lo) as u8);
            }
            b'*' => {
                self.flush()?;
                self.group.skip = true;
            }
            ch @ (b'{' | b'}' | b'\\') => self.byte(ch),
            b'~' => self.byte(b' '),
            b'_' => self.byte(b'-'),
            _ => {}
        }
        Some(())
    }
    fn channel(&mut self, word: &str, value: Option<i32>) {
        let shift = match word {
            "red" => 16,
            "green" => 8,
            "blue" => 0,
            _ => return,
        };
        let component = value.unwrap_or_default().clamp(0, 255) as u32;
        *self.rgb.get_or_insert(0) |= component << shift;
    }
    fn apply(&mut self, word: &str, value: Option<i32>) {
        let n = value.unwrap_or(1);
        match word {
            "fonttbl" | "stylesheet" | "info" | "pict" | "object" | "fldinst" | "filetbl"
            | "listtable" | "listoverridetable" | "header" | "footer" | "generator"
            | "datastore" | "xmlnstbl" | "shp" | "annotation" | "datafield" | "themedata"
            | "nonshppict" => self.group.skip = true,
            "colortbl" => {
                self.group.skip = true;
                self.group.colors = true;
            }
            "ansicpg" => self.group.page = n as u32,
            "uc" => self.group.fallback = n.clamp(0, 255) as usize,
            "v" => self.group.hidden = n != 0,
            "plain" => {
                self.group.style = Style::default();
                self.group.hidden = false;
            }
            "b" => self.group.style.bold = n != 0,
            "i" => self.group.style.italic = n != 0,
            "ul" => self.group.style.underline = n != 0,
            "ulnone" => self.group.style.underline = false,
            "strike" => self.group.style.strike = n != 0,
            "fs" => self.group.style.size = pixels(n as f32 * 2.0 / 3.0),
            "cf" => self.group.style.color = self.colors.get(n as usize).copied().flatten(),
            "par" | "line" | "row" => self.byte(b'\n'),
            "tab" | "cell" => self.byte(b'\t'),
            _ => {}
        }
    }
    fn decode(&mut self) -> Option<()> {
        if self.bytes.is_empty() {
            return Some(());
        }
        let start = self.units.len();
        self.units.resize(start + self.bytes.len(), 0);
        let count = unsafe {
            MultiByteToWideChar(
                self.group.page,
                MB_ERR_INVALID_CHARS,
                &self.bytes,
                Some(&mut self.units[start..]),
            )
        };
        if count == 0 {
            return None;
        }
        self.units.truncate(start + count as usize);
        self.bytes.clear();
        Some(())
    }
    fn flush(&mut self) -> Option<()> {
        self.decode()?;
        if self.units.is_empty() {
            return Some(());
        }
        let text = String::from_utf16_lossy(&self.units);
        self.units.clear();
        self.truncated |= !self.text.push(&text, self.group.style);
        Some(())
    }
}
