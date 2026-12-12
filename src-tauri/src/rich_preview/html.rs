use super::{style::Style, Block, Paragraph, Preview, MAX_BLOCKS, MAX_IMAGES};
use dom_query::{Document, NodeRef};
const MAX_NODES: usize = 20_000;
const MAX_DEPTH: usize = 64;
const MAX_CELLS: usize = 1024;
const MAX_LINKS: usize = 64;

pub(super) fn source_url(bytes: &[u8]) -> Option<tauri::Url> {
    let header = std::str::from_utf8(bytes).ok()?.split_once('<')?.0;
    let source = header
        .lines()
        .find_map(|line| line.strip_prefix("SourceURL:"))?;
    web_url(source, None)
}

fn web_url(raw: &str, base: Option<&tauri::Url>) -> Option<tauri::Url> {
    let raw = raw.trim();
    if raw.is_empty()
        || raw.starts_with('#')
        || raw.len() > 4096
        || raw.chars().any(char::is_control)
    {
        return None;
    }
    let url = match base {
        Some(base) => base.join(raw).ok()?,
        None if raw.starts_with("//") => tauri::Url::parse(&format!("https:{raw}")).ok()?,
        None => tauri::Url::parse(raw).ok()?,
    };
    (url.username().is_empty()
        && url.password().is_none()
        && crate::storage::is_link("text", url.as_str()))
    .then_some(url)
}

pub(super) fn fragment(bytes: &[u8]) -> Option<&str> {
    let bytes = bytes.strip_suffix(&[0]).unwrap_or(bytes);
    let text = std::str::from_utf8(bytes).ok()?;
    let header_end = text.find('<').unwrap_or(text.len());
    let header = &text[..header_end];
    let range = match (
        offset(header, "StartFragment:"),
        offset(header, "EndFragment:"),
    ) {
        (Some(start), Some(end)) => Some((start, end)),
        _ => None,
    };
    if let Some((start, end)) = range {
        if start <= end && start >= header_end {
            return text.get(start..end);
        }
        return None;
    }
    if let Some(start) = text.find("<!--StartFragment-->") {
        let start = start + "<!--StartFragment-->".len();
        let end = text[start..].find("<!--EndFragment-->")? + start;
        return text.get(start..end);
    }
    if header.contains("StartFragment:") || header.contains("EndFragment:") {
        return None;
    }
    if header.starts_with("Version:") {
        return text.get(header_end..);
    }
    Some(text)
}
fn offset(header: &str, key: &str) -> Option<usize> {
    header.lines().find_map(|line| {
        line.strip_prefix(key)
            .and_then(|value| value.trim().parse().ok())
    })
}
struct Builder {
    base: Option<tauri::Url>,
    preview: Preview,
    text: Paragraph,
    lists: Vec<Option<u32>>,
    new_row: bool,
    new_table: bool,
    cells: usize,
    images: usize,
}
impl Builder {
    fn link(&mut self, node: NodeRef<'_>) -> Option<usize> {
        let links = &mut self.preview.links;
        if links.len() >= MAX_LINKS {
            return None;
        }
        let url = web_url(&node.attr("href")?, self.base.as_ref())?;
        links.push(url.into());
        Some(links.len() - 1)
    }
    fn append(&mut self, text: &str, style: Style) {
        if !self.text.push(text, style) {
            self.preview.truncated = true;
        }
    }
    fn newline(&mut self) {
        if let Some(last) = self
            .text
            .runs
            .last()
            .filter(|run| !run.text.ends_with('\n'))
        {
            self.append("\n", last.style);
        }
    }
    fn flush(&mut self) {
        if let Some(block) = self.text.block() {
            self.preview.blocks.push(block);
        }
    }
    fn cell(&mut self) {
        if self.cells >= MAX_CELLS {
            self.preview.truncated = true;
            return;
        }
        self.cells += 1;
        if self.new_table || !matches!(self.preview.blocks.last(), Some(Block::Table { .. })) {
            self.preview.blocks.push(Block::Table { rows: Vec::new() });
            self.new_table = false;
        }
        let Some(Block::Table { rows }) = self.preview.blocks.last_mut() else {
            return;
        };
        if self.new_row || rows.is_empty() {
            rows.push(Vec::new());
        }
        self.new_row = false;
        if let Some(row) = rows.last_mut() {
            row.push(self.text.take());
        }
    }
    fn marker(&mut self) {
        let prefix = match self.lists.last_mut() {
            Some(Some(index)) => {
                let label = format!("{index}. ");
                *index = index.saturating_add(1);
                label
            }
            _ => "• ".into(),
        };
        self.append(&prefix, Style::default());
    }
    fn image(&mut self, node: NodeRef<'_>) {
        self.flush();
        if self.images >= MAX_IMAGES {
            self.preview.truncated = true;
            return;
        }
        self.images += 1;
        let source = node.attr("src").map(|src| src.to_string());
        self.preview.blocks.push(Block::Image {
            src: None,
            message: source.is_none().then(|| "图片缺少资源地址".into()),
            pending: source,
        });
    }
}
fn excluded(node: NodeRef<'_>, name: &str) -> bool {
    node.attr("hidden").is_some()
        || matches!(
            name,
            "script"
                | "style"
                | "head"
                | "iframe"
                | "object"
                | "embed"
                | "svg"
                | "math"
                | "template"
                | "noscript"
        )
}
fn block_element(name: &str) -> bool {
    matches!(
        name,
        "p" | "div"
            | "section"
            | "article"
            | "li"
            | "tr"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "blockquote"
            | "pre"
            | "hr"
    )
}
pub(super) fn parse(fragment: &str, base: Option<tauri::Url>) -> Preview {
    let document = Document::from(fragment);
    let mut builder = Builder {
        base,
        preview: Preview {
            links: Vec::new(),
            blocks: Vec::new(),
            truncated: false,
            linked_images: false,
        },
        text: Paragraph::default(),
        lists: Vec::new(),
        new_row: false,
        new_table: false,
        cells: 0,
        images: 0,
    };
    let mut stack = vec![Visit {
        node: document.root(),
        depth: 0,
        closing: false,
        style: Style::default(),
    }];
    let mut visited = 0;
    while let Some(visit_state) = stack.pop() {
        if visited >= MAX_NODES
            || builder.preview.blocks.len() >= MAX_BLOCKS - 2
            || builder.preview.truncated
        {
            builder.preview.truncated = true;
            break;
        }
        visited += 1;
        visit(&mut builder, visit_state, &mut stack);
    }
    builder.flush();
    builder.preview
}
struct Visit<'a> {
    node: NodeRef<'a>,
    depth: usize,
    closing: bool,
    style: Style,
}
fn visit<'a>(builder: &mut Builder, state: Visit<'a>, stack: &mut Vec<Visit<'a>>) {
    let Visit {
        node,
        depth,
        closing,
        style,
    } = state;
    let name = node.node_name().unwrap_or_default();
    if closing {
        match name.as_ref() {
            "ol" | "ul" => {
                builder.lists.pop();
                builder.newline();
            }
            "td" | "th" => builder.cell(),
            _ => builder.newline(),
        }
        return;
    }
    if excluded(node, &name) {
        return;
    }
    if node.is_text() {
        builder.append(&node.text(), style);
        return;
    }
    match name.as_ref() {
        "img" => {
            builder.image(node);
            return;
        }
        "br" => {
            builder.newline();
            return;
        }
        _ => {}
    }
    if depth >= MAX_DEPTH {
        builder.preview.truncated = true;
        return;
    }
    let mut style = style.child(node, &name);
    if name.as_ref() == "a" {
        style.link = builder.link(node);
    }
    enter(builder, node, &name);
    if block_element(&name) || matches!(name.as_ref(), "ol" | "ul" | "td" | "th") {
        if name.as_ref() != "li" {
            builder.newline();
        }
        stack.push(Visit {
            node,
            depth,
            closing: true,
            style,
        });
    }
    let children = node
        .children_it(true)
        .take(MAX_NODES.saturating_sub(stack.len()));
    for child in children {
        stack.push(Visit {
            node: child,
            depth: depth + 1,
            closing: false,
            style,
        });
    }
}
fn enter(builder: &mut Builder, node: NodeRef<'_>, name: &str) {
    match name {
        "ul" => builder.lists.push(None),
        "ol" => builder.lists.push(Some(
            node.attr("start").and_then(|s| s.parse().ok()).unwrap_or(1),
        )),
        "li" => {
            builder.newline();
            builder.marker();
        }
        "table" => {
            builder.flush();
            builder.new_table = true;
        }
        "tr" => builder.new_row = true,
        _ => {}
    }
}
