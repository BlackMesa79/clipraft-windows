use dom_query::NodeRef;
use serde::Serialize;

#[derive(Clone, Copy, Default, Serialize, PartialEq, Eq)]
pub(crate) struct Style {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<usize>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub color: Option<u32>,
    pub size: Option<u8>,
}

pub(super) fn pixels(value: f32) -> Option<u8> {
    (value.is_finite() && value > 0.0).then(|| value.round().clamp(10.0, 32.0) as u8)
}

fn color(input: &str) -> Option<u32> {
    let hex = match input {
        "red" => "ff0000",
        "green" => "008000",
        "blue" => "0000ff",
        "black" => "000000",
        "white" => "ffffff",
        _ if input.starts_with("rgb(") => {
            let mut values = input.strip_prefix("rgb(")?.strip_suffix(')')?.split(',');
            let mut channel = || values.next()?.trim().parse::<u8>().ok();
            let rgb = u32::from_be_bytes([0, channel()?, channel()?, channel()?]);
            return values.next().is_none().then_some(rgb);
        }
        _ => input.strip_prefix('#')?,
    };
    if !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        6 => u32::from_str_radix(hex, 16).ok(),
        3 => u32::from_str_radix(&hex.chars().flat_map(|c| [c, c]).collect::<String>(), 16).ok(),
        _ => None,
    }
}

fn font_size(value: &str) -> Option<u8> {
    if let Some(number) = value.strip_suffix("pt") {
        return pixels(number.parse::<f32>().ok()? * 4.0 / 3.0);
    }
    pixels(value.strip_suffix("px")?.parse().ok()?)
}

impl Style {
    pub(super) fn child(mut self, node: NodeRef<'_>, name: &str) -> Self {
        match name {
            "b" | "strong" | "th" => self.bold = true,
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.bold = true;
                self.size = Some(30 - (name.as_bytes()[1] - b'1') * 3);
            }
            "em" | "i" => self.italic = true,
            "u" => self.underline = true,
            "s" | "strike" | "del" => self.strike = true,
            "font" => {
                self.color = node
                    .attr("color")
                    .and_then(|v| color(&v.to_ascii_lowercase()))
                    .or(self.color)
            }
            _ => {}
        }
        if let Some(css) = node.attr("style").filter(|css| css.len() <= 4096) {
            for (key, value) in css.split(';').filter_map(|s| s.split_once(':')) {
                self.declaration(
                    &key.trim().to_ascii_lowercase(),
                    &value.trim().to_ascii_lowercase(),
                );
            }
        }
        self
    }
    fn declaration(&mut self, key: &str, value: &str) {
        match key {
            "font-weight" => {
                self.bold = value == "bold" || value.parse::<u16>().is_ok_and(|n| n >= 600)
            }
            "font-style" => self.italic = matches!(value, "italic" | "oblique"),
            "text-decoration" | "text-decoration-line" => {
                self.underline = value.contains("underline");
                self.strike = value.contains("line-through");
            }
            "color" => self.color = color(value).or(self.color),
            "font-size" => self.size = font_size(value).or(self.size),
            _ => {}
        }
    }
}
