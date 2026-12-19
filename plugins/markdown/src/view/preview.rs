//! A native, passive reader. Nothing in a note can load an image, dispatch
//! a URL, execute a code fence or pass HTML to a browser.
use super::*;
use notes::preview::{bars, flow, formula, task_marker};
use std::ops::Range;

fn parse(source: &str) -> Option<Node> {
    // The editor and export retain the complete source even when a document
    // would create too many native layout elements for this reader.
    if source.len() > 128 * 1024
        || source.lines().count() > 1800
        || source
            .lines()
            .any(|s| s.matches('>').count() > 64 || s.matches('[').count() > 128)
    {
        return None;
    }
    let mut options = markdown_parser::ParseOptions::gfm();
    options.constructs.math_flow = true;
    options.constructs.math_text = true;
    let tree = markdown_parser::to_mdast(source, &options).ok()?;
    let mut stack = vec![(&tree, 0)];
    let mut count = 0;
    while let Some((node, depth)) = stack.pop() {
        count += 1;
        if count > 5000 || depth > 32 {
            return None;
        }
        if let Some(children) = node.children() {
            stack.extend(children.iter().map(|n| (n, depth + 1)));
        }
    }
    Some(tree)
}

#[derive(Default)]
struct Inline {
    text: String,
    highlights: Vec<(Range<usize>, HighlightStyle)>,
}
impl Inline {
    fn append(&mut self, text: &str, style: HighlightStyle) {
        let start = self.text.len();
        self.text.push_str(text);
        if start < self.text.len() && style != HighlightStyle::default() {
            self.highlights.push((start..self.text.len(), style));
        }
    }
    fn push(&mut self, node: &Node, mut style: HighlightStyle) {
        match node {
            Node::Strong(_) => style.font_weight = Some(FontWeight::BOLD),
            Node::Emphasis(_) => style.font_style = Some(FontStyle::Italic),
            Node::Delete(_) => {
                style.strikethrough = Some(StrikethroughStyle {
                    thickness: px(1.),
                    color: None,
                })
            }
            Node::Link(_) | Node::LinkReference(_) => {
                style.color = Some(rgb(0x007263).into());
                style.underline = Some(UnderlineStyle {
                    thickness: px(1.),
                    ..Default::default()
                });
            }
            Node::InlineCode(c) => {
                style.background_color = Some(rgb(0xeaf7f3).into());
                style.color = Some(rgb(0x007263).into());
                return self.append(&format!(" {} ", c.value), style);
            }
            Node::InlineMath(math) => return self.append(&formula(&math.value), style),
            Node::Break(_) => return self.append("\n", style),
            Node::Image(img) => return self.append(&format!("[{}]", img.alt), style),
            Node::ImageReference(img) => return self.append(&format!("[{}]", img.alt), style),
            _ => {}
        }
        if let Some(children) = node.children() {
            for child in children {
                self.push(child, style);
            }
            if let Node::Link(link) = node
                && link.url != node.to_string()
            {
                self.append(
                    &format!(" ({})", link.url),
                    HighlightStyle {
                        color: Some(rgb(0x637385).into()),
                        ..Default::default()
                    },
                );
            }
        } else {
            self.append(&node.to_string(), style);
        }
    }
    fn render(node: &Node) -> StyledText {
        let mut inline = Self::default();
        inline.push(node, HighlightStyle::default());
        StyledText::new(inline.text).with_highlights(inline.highlights)
    }
}

fn code(text: &str) -> StyledText {
    // Small lexical highlighter for common Rust, JavaScript, Python and
    // JSON tokens. It never interprets or executes code.
    let mut spans = vec![];
    let mut cursor = text.char_indices().peekable();
    while let Some((start, c)) = cursor.next() {
        let color = match c {
            '"' | '\'' => {
                while let Some((_, next)) = cursor.next() {
                    if next == '\\' {
                        cursor.next();
                    } else if next == c || next == '\n' {
                        break;
                    }
                }
                0x087d70
            }
            '#' | '/' if c == '#' || text[start..].starts_with("//") => {
                while cursor.next_if(|(_, c)| *c != '\n').is_some() {}
                0x637385
            }
            x if x.is_ascii_digit() => {
                while cursor
                    .next_if(|(_, c)| c.is_ascii_digit() || *c == '.')
                    .is_some()
                {}
                0xa4451e
            }
            x if x.is_alphabetic() || x == '_' => {
                while cursor
                    .next_if(|(_, c)| c.is_alphanumeric() || *c == '_')
                    .is_some()
                {}
                let end = cursor.peek().map_or(text.len(), |p| p.0);
                if !matches!(
                    &text[start..end],
                    "fn" | "let"
                        | "mut"
                        | "pub"
                        | "impl"
                        | "const"
                        | "var"
                        | "function"
                        | "if"
                        | "else"
                        | "for"
                        | "in"
                        | "while"
                        | "return"
                        | "def"
                        | "import"
                        | "from"
                        | "class"
                        | "true"
                        | "false"
                        | "null"
                        | "async"
                        | "await"
                        | "use"
                        | "struct"
                ) {
                    continue;
                }
                0x6151be
            }
            _ => continue,
        };
        let end = cursor.peek().map_or(text.len(), |p| p.0);
        spans.push((
            start..end,
            HighlightStyle {
                color: Some(rgb(color).into()),
                ..Default::default()
            },
        ));
    }
    StyledText::new(text.to_owned()).with_highlights(spans)
}

fn figure(language: &str, source: &str) -> Option<Div> {
    if language == "mermaid" {
        let edges = flow(source)?;
        let label = |s| {
            div()
                .min_w_0()
                .flex_1()
                .px(px(8.))
                .py(px(6.))
                .rounded_md()
                .text_center()
                .bg(rgb(0xeaf7f3))
                .text_color(rgb(0x007263))
                .child(s)
        };
        return Some(
            div()
                .flex()
                .flex_col()
                .gap(px(5.))
                .children(edges.into_iter().map(|(a, b)| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .child(label(a))
                        .child(Icon::new(IconName::ArrowRight).with_size(px(17.)))
                        .child(label(b))
                })),
        );
    }
    if language == "echarts" {
        let data = bars(source)?;
        let max = data.iter().map(|v| v.1).fold(f64::EPSILON, f64::max);
        return Some(
            div()
                .flex()
                .w_full()
                .items_end()
                .gap(px(5.))
                .children(data.into_iter().map(|(label, value)| {
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(3.))
                        .text_size(px(12.))
                        .child(value.to_string())
                        .child(
                            div()
                                .w(relative(0.74))
                                .h(px(96. * (value / max) as f32))
                                .bg(rgb(0x087d70))
                                .rounded_sm(),
                        )
                        .child(div().max_w(relative(1.)).truncate().child(label))
                })),
        );
    }
    None
}

struct Reader<'a, 'app> {
    source: &'a str,
    font: f32,
    cx: &'a Context<'app, Notes>,
}

impl Reader<'_, '_> {
    fn block(&self, node: &Node) -> Div {
        let body = div().w_full().flex_none();
        match node {
            Node::Heading(h) => {
                let size = self.font
                    * match h.depth {
                        1 => 1.82,
                        2 => 1.45,
                        3 => 1.22,
                        _ => 1.08,
                    };
                body.text_size(px(size))
                    .line_height(px(size * 1.35))
                    .font_weight(FontWeight::BOLD)
                    .when(h.depth <= 2, |d| {
                        d.pb(px(6.)).border_b_1().border_color(rgb(0xe5ebef))
                    })
                    .child(Inline::render(node))
            }
            Node::Blockquote(v) => body
                .flex()
                .flex_col()
                .gap(px(4.))
                .pl(px(13.))
                .pr(px(8.))
                .py(px(6.))
                .border_l_2()
                .border_color(rgb(0x087d70))
                .text_color(rgb(0x506071))
                .bg(rgb(0xf7f9fa))
                .children(v.children.iter().map(|child| self.block(child))),
            Node::Code(block) => {
                let language = block.lang.as_deref().unwrap_or_default();
                let panel = body
                    .bg(rgb(0xf3f5f6))
                    .p(px(13.))
                    .rounded_md()
                    .text_size(px(self.font * 0.91));
                if let Some(chart) = figure(language, &block.value) {
                    panel.child(chart)
                } else {
                    panel
                        .font_family(if cfg!(windows) {
                            "Consolas"
                        } else {
                            "monospace"
                        })
                        .child(code(&block.value))
                }
            }
            Node::Math(m) => body
                .py(px(6.))
                .text_center()
                .text_size(px(self.font * 1.35))
                .child(formula(&m.value)),
            Node::List(list) => {
                body.flex()
                    .flex_col()
                    .gap(px(5.))
                    .children(list.children.iter().enumerate().map(|(index, item)| {
                        let mut row = div().flex().gap(px(7.)).w_full().items_start();
                        let Node::ListItem(item) = item else {
                            return row;
                        };
                        if let Some(checked) = item.checked
                            && let Some(offset) = item
                                .position
                                .as_ref()
                                .and_then(|p| task_marker(self.source, p.start.offset))
                        {
                            row = row.child(
                                div()
                                    .id(("task", offset))
                                    .role(Role::Button)
                                    .aria_label(t("task_done"))
                                    .cursor_pointer()
                                    .text_color(rgb(0x087d70))
                                    .pt(px(3.))
                                    .child(
                                        editor_icon(if checked {
                                            IconName::SquareCheck
                                        } else {
                                            IconName::Square
                                        })
                                        .with_size(px(17.)),
                                    )
                                    .on_click(self.cx.listener(move |this, _, w, cx| {
                                        this.check(offset, checked, w, cx)
                                    })),
                            );
                        } else {
                            let marker = if list.ordered {
                                format!("{}.", list.start.unwrap_or(1) as usize + index)
                            } else {
                                "•".into()
                            };
                            row = row.child(
                                div()
                                    .min_w(px(17.))
                                    .text_center()
                                    .text_color(rgb(0x087d70))
                                    .child(marker),
                            );
                        }
                        row.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(4.))
                                .when(item.checked == Some(true), |d| {
                                    d.line_through().text_color(rgb(0x637385))
                                })
                                .children(item.children.iter().map(|child| self.block(child))),
                        )
                    }))
            }
            Node::ThematicBreak(_) => body.h(px(1.)).bg(rgb(0xe5ebef)),
            Node::Table(table) => body
                .flex()
                .flex_col()
                .border_1()
                .border_color(rgb(0xe5ebef))
                .rounded_md()
                .children(table.children.iter().enumerate().map(|(i, row)| {
                    let mut line = div()
                        .flex()
                        .w_full()
                        .when(i % 2 == 0, |d| d.bg(rgb(0xf7f9fa)))
                        .when(i == 0, |d| {
                            d.font_weight(FontWeight::SEMIBOLD).bg(rgb(0xeaf7f3))
                        })
                        .when(i > 0, |d| d.border_t_1().border_color(rgb(0xe5ebef)));
                    if let Some(cells) = row.children() {
                        line = line.children(cells.iter().enumerate().map(|(j, cell)| {
                            div()
                                .flex_1()
                                .min_w_0()
                                .px(px(8.))
                                .py(px(4.))
                                .when(j > 0, |d| d.border_l_1().border_color(rgb(0xe5ebef)))
                                .child(Inline::render(cell))
                        }));
                    }
                    line
                })),
            _ => body.child(Inline::render(node)),
        }
    }
}

impl Notes {
    pub(super) fn check(
        &mut self,
        offset: usize,
        checked: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.fields.body.update(cx, |s, cx| {
            let current = s.value();
            if !matches!(current.as_bytes().get(offset), Some(b' ' | b'x' | b'X')) {
                return;
            }
            let selection = s.selected_range();
            s.set_selected_range(offset..offset + 1, cx);
            s.replace(if checked { " " } else { "x" }, w, cx);
            s.set_selected_range(selection, cx);
        });
    }

    pub(super) fn reader(&mut self, cx: &Context<Self>) -> AnyElement {
        let source = self
            .book
            .current()
            .and_then(|e| e.body.as_deref())
            .unwrap_or_default();
        if self.document.is_none() {
            self.document = parse(source);
        }
        let font = self.book.font as f32;
        let reader = Reader { source, font, cx };
        let column = div()
            .mx_auto()
            .w_full()
            .max_w(px(780.))
            .flex()
            .flex_col()
            .px(px(21.))
            .pt(px(12.))
            .pb(px(45.))
            .gap(px(13.))
            .text_size(px(font))
            .line_height(px(font * 1.68))
            .text_color(rgb(0x223142));
        let column = match &self.document {
            Some(Node::Root(doc)) if !doc.children.is_empty() => {
                column.children(doc.children.iter().map(|node| reader.block(node)))
            }
            _ => column.child(t(if source.trim().is_empty() {
                "edit_prompt"
            } else {
                "source_only"
            })),
        };
        div()
            .id(("preview", self.book.active.unwrap_or_default()))
            .size_full()
            .overflow_y_scrollbar()
            .child(column)
            .into_any_element()
    }
}
