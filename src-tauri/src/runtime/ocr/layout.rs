use windows::{Foundation::Rect, Media::Ocr::OcrLine};

fn wide(ch: char) -> bool {
    matches!(ch, '\u{2e80}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{ff01}'..='\u{ff60}' | '\u{20000}'..='\u{323af}')
}

fn space(left: char, right: char, gap: f32) -> bool {
    // 保留列间距。中文识别器在逐字切词时，即使相邻字框紧贴也会插空格。
    if gap >= 0.65 {
        return true;
    }
    if wide(left) || wide(right) {
        return false;
    }
    if matches!(left, '(' | '[' | '{')
        || matches!(right, ')' | ']' | '}' | ',' | '.' | ':' | ';' | '!' | '?')
    {
        return false;
    }
    if gap < 0.18 && (left.is_ascii_punctuation() || right.is_ascii_punctuation()) {
        return false;
    }
    gap >= 0.10 || !(left.is_ascii_digit() && right.is_ascii_digit())
}

#[derive(Default)]
struct Line {
    text: String,
    last: Option<Rect>,
}
impl Line {
    fn append(&mut self, word: &str, bounds: Rect) {
        let word = word.trim();
        let Some(first) = word.chars().next() else {
            return;
        };
        if let (Some(last), Some(left)) = (self.last, self.text.chars().next_back()) {
            let height = bounds.Height.max(last.Height).max(1.0);
            let gap = (bounds.X - last.X - last.Width) / height;
            if space(left, first, gap) {
                self.text.push(' ');
            }
        }
        self.text.push_str(word);
        self.last = Some(bounds);
    }
}

pub(super) fn line(line: &OcrLine, language: &str) -> windows::core::Result<String> {
    if !matches!(language.split('-').next(), Some("zh" | "ja")) {
        return Ok(line.Text()?.to_string());
    }
    let words = line.Words()?;
    let mut output = Line::default();
    for index in 0..words.Size()? {
        let word = words.GetAt(index)?;
        output.append(&word.Text()?.to_string(), word.BoundingRect()?);
    }
    Ok(output.text)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn respects_cjk_punctuation_and_real_gaps() {
        let mut line = Line::default();
        for (index, word) in [
            "每", "周", "5", "小", "时", "，", "12", "月", "13", "日", "GMT", "+", "8", ":", "12",
        ]
        .iter()
        .enumerate()
        {
            line.append(
                word,
                Rect {
                    X: index as f32 * 11.0,
                    Width: 10.0,
                    Height: 16.0,
                    Y: 0.0,
                },
            );
        }
        assert_eq!(line.text, "每周5小时，12月13日GMT+8:12");
        assert!(space('中', '文', 1.0));
        assert!(space('e', 'W', 0.23));
        assert!(!space('1', '2', 0.02));
    }
}
