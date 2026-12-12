use crate::{model::Clip, storage::crypto::MAX_PLAIN_BYTES};
use anyhow::{anyhow, bail, Result};
use serde::Deserialize;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TextTransform {
    Uppercase,
    Lowercase,
    Trim,
    RemoveNewlines,
}

impl TextTransform {
    pub(super) fn apply(self, clip: Clip) -> Result<Clip> {
        let mut text = (clip.kind() == "text")
            .then(|| clip.text())
            .flatten()
            .ok_or_else(|| anyhow!("此记录不支持转换后粘贴"))?;
        drop(clip);
        match self {
            Self::Uppercase => text = text.to_uppercase(),
            Self::Lowercase => text = text.to_lowercase(),
            Self::Trim => return output(text.trim(), MAX_PLAIN_BYTES),
            Self::RemoveNewlines => {
                text.retain(|c| !matches!(c, '\r' | '\n' | '\u{85}' | '\u{2028}' | '\u{2029}'))
            }
        }
        output(&text, MAX_PLAIN_BYTES)
    }
}

fn output(text: &str, byte_limit: usize) -> Result<Clip> {
    if text.is_empty() {
        bail!("转换后内容为空，已取消粘贴");
    }
    // 大小写映射可能增加字符数，按含终止符的 Windows UTF-16 载荷检查。
    if text.encode_utf16().count() >= byte_limit / 2 {
        bail!("转换后内容超出大小限制");
    }
    Ok(Clip::from_text(text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::FormatData;

    #[test]
    fn only_plain_text_is_emitted_for_each_transform() {
        for (name, expected) in [
            ("uppercase", " \tSTRASSE中文🙂\r\nZ\u{3000}"),
            ("lowercase", " \tstraße中文🙂\r\nz\u{3000}"),
            ("trim", "Straße中文🙂\r\nZ"),
            ("remove_newlines", " \tStraße中文🙂Z\u{3000}"),
        ] {
            let transform: TextTransform = serde_json::from_value(name.into()).unwrap();
            let mut source = Clip::from_text(" \tStraße中文🙂\r\nZ\u{3000}");
            source.formats[0].bytes.extend([65, 0]);
            for format in ["HTML Format", "Rich Text Format"] {
                source.formats.push(FormatData {
                    name: format.into(),
                    bytes: vec![42],
                });
            }
            let result = transform.apply(source).unwrap();
            assert_eq!(result.formats, Clip::from_text(expected).formats);
            assert_eq!(result.text().as_deref(), Some(expected));
        }
    }

    #[test]
    fn removes_line_breaks_without_changing_spaces_or_truncating_long_text() {
        let prefix = "a".repeat(70_000);
        let source = Clip::from_text(&format!("{prefix}\n\r\n\r中 \u{85}\u{2028}\u{2029}文"));
        let result = TextTransform::RemoveNewlines.apply(source).unwrap();
        assert_eq!(result.text().unwrap(), format!("{prefix}中 文"));
    }

    #[test]
    fn rejects_files_images_missing_text_and_empty_output() {
        for format in ["CF_HDROP", "PNG", "CF_DIB"] {
            let mut source = Clip::from_text("fallback");
            source.formats.push(FormatData {
                name: format.into(),
                bytes: vec![42],
            });
            assert!(TextTransform::Trim.apply(source).is_err());
        }
        assert!(TextTransform::Uppercase.apply(Clip::default()).is_err());
        assert!(TextTransform::Trim
            .apply(Clip::from_text(" \t\r\n"))
            .is_err());
        assert!(TextTransform::RemoveNewlines
            .apply(Clip::from_text("\n"))
            .is_err());
    }

    #[test]
    fn output_limit_counts_surrogate_pairs_and_terminator() {
        assert!(output("🙂", 6).is_ok());
        assert!(output("🙂", 5).is_err());
    }
}
