//! 仅向 WebView 传递结构化文字、白名单样式和重新编码的图片。
mod html;
mod images;
mod rtf;
mod style;
#[cfg(test)]
mod tests;
use crate::model::Clip;
use serde::Serialize;

const MAX_HTML_BYTES: usize = 4 * 1024 * 1024;
const MAX_TEXT_CHARS: usize = 20_000;
const MAX_IMAGES: usize = 12;
const MAX_BLOCKS: usize = 128;
const MAX_RUNS: usize = 2048;
#[derive(Clone, Serialize)]
pub(crate) struct Preview {
    pub links: Vec<String>,
    pub blocks: Vec<Block>,
    pub truncated: bool,
    pub linked_images: bool,
}
#[derive(Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Block {
    Styled {
        runs: Vec<Run>,
    },
    Table {
        rows: Vec<Vec<Vec<Run>>>,
    },
    Text {
        text: String,
    },
    Image {
        src: Option<String>,
        message: Option<String>,
        #[serde(skip)]
        pending: Option<String>,
    },
}
#[derive(Clone, Serialize)]
pub(crate) struct Run {
    text: String,
    style: style::Style,
}

#[derive(Default)]
struct Paragraph {
    runs: Vec<Run>,
    count: usize,
}
impl Paragraph {
    fn push(&mut self, text: &str, style: style::Style) -> bool {
        if text.is_empty() {
            return true;
        }
        if self.runs.last().is_none_or(|last| last.style != style) {
            if self.runs.len() >= MAX_RUNS {
                return false;
            }
            self.runs.push(Run {
                text: String::new(),
                style,
            });
        }
        let Some(run) = self.runs.last_mut() else {
            return false;
        };
        for ch in text.chars() {
            if self.count >= MAX_TEXT_CHARS {
                return false;
            }
            run.text.push(ch);
            self.count += 1;
        }
        true
    }
    fn take(&mut self) -> Vec<Run> {
        let mut runs = std::mem::take(&mut self.runs);
        if let Some(first) = runs.first_mut() {
            first.text = first.text.trim_start().to_owned();
        }
        if let Some(last) = runs.last_mut() {
            last.text.truncate(last.text.trim_end().len());
        }
        runs.retain(|run| !run.text.is_empty());
        runs
    }
    fn block(&mut self) -> Option<Block> {
        let mut runs = self.take();
        if runs.len() == 1 && runs[0].style == style::Style::default() {
            return Some(Block::Text {
                text: runs.remove(0).text,
            });
        }
        (!runs.is_empty()).then_some(Block::Styled { runs })
    }
}
pub(crate) fn from_clip(clip: &Clip) -> Option<Preview> {
    if !matches!(clip.kind(), "text" | "rich") {
        return None;
    }
    let fallback = || clip.get("Rich Text Format").and_then(rtf::parse);
    let Some(bytes) = clip.get("HTML Format") else {
        return fallback();
    };
    if bytes.len() > MAX_HTML_BYTES {
        return fallback().or_else(|| Some(unavailable("图文内容过大，当前只显示纯文本", clip)));
    }
    let Some(fragment) = html::fragment(bytes) else {
        return fallback()
            .or_else(|| Some(unavailable("图文片段无法解析，当前只显示纯文本", clip)));
    };
    let preview = html::parse(fragment, html::source_url(bytes));
    if preview.blocks.is_empty() && !preview.truncated {
        return fallback();
    }
    Some(preview)
}
fn unavailable(message: &str, clip: &Clip) -> Preview {
    Preview {
        links: Vec::new(),
        blocks: vec![
            Block::Text {
                text: clip
                    .text()
                    .unwrap_or_default()
                    .chars()
                    .take(MAX_TEXT_CHARS)
                    .collect(),
            },
            Block::Image {
                src: None,
                message: Some(message.into()),
                pending: None,
            },
        ],
        truncated: true,
        linked_images: false,
    }
}
impl Preview {
    pub fn resolve_images(&mut self) {
        let mut budget = images::Budget::default();
        for block in &mut self.blocks {
            resolve_block(block, &mut budget, &mut self.linked_images);
        }
    }
}
fn resolve_block(block: &mut Block, budget: &mut images::Budget, linked: &mut bool) {
    let Block::Image {
        src,
        message,
        pending,
    } = block
    else {
        return;
    };
    let Some(source) = pending.take() else {
        return;
    };
    *linked |= source.starts_with("file:");
    match images::load(&source, budget) {
        Ok(image) => *src = Some(image),
        Err(reason) => *message = Some(reason.into()),
    }
}
