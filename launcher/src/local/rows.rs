use super::*;
use gpui_kit::{component::tooltip::Tooltip, prelude::*};
const GRID_ROW: f32 = 92.;
const FILE_ROW: f32 = 48.;
const FILE_HEADING: f32 = 32.;
const SECTION: f32 = 28.;

fn compact_parent(w: &Window, path: &str) -> String {
    let parent = Path::new(path)
        .parent()
        .unwrap_or(Path::new(path))
        .to_string_lossy()
        .replace(['\n', '\r'], " ");
    let budget = w.viewport_size().width - px(164.);
    let line = w.text_system().shape_line(
        parent.clone().into(),
        px(12.),
        &[w.text_style().to_run(parent.len())],
        None,
    );
    if line.width <= budget {
        return parent;
    }
    let head = budget * 0.36;
    let start = line.index_for_x(head).unwrap_or_default();
    let end = line
        .index_for_x(line.width - (budget - head - px(27.)))
        .unwrap_or(parent.len());
    if start >= end {
        return parent;
    }
    format!("{}…{}", &parent[..start], &parent[end..])
}

fn display_path(path: &Path) -> String {
    #[cfg(test)]
    if let Some(name) = path.file_name()
        && path
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|n| n == "samples")
    {
        return format!(r"C:\KeyWake Test\samples\{}", name.to_string_lossy());
    }
    path.display().to_string()
}
impl Launcher {
    pub(crate) fn search_row(&self, cols: usize, cx: &App) -> usize {
        let before = self.locations.count();
        let apps = self.local.matched.len();
        let files = self.local.files.len();
        let first_file = before + apps + self.results(cx).len();
        let i = self.selected;
        if i == 0 || i < before {
            return i;
        }
        if i < before + apps {
            return before + 1 + (i - before) / cols;
        }
        let grid = usize::from(apps > 0) + apps.div_ceil(cols);
        i - apps
            + grid
            + usize::from(files > 0 && i >= first_file)
            + usize::from(i >= first_file + files && !self.handlers(cx).is_empty())
    }
    pub(crate) fn search_height(&self, w: &Window, cx: &App) -> f32 {
        let n = self.local.matched.len();
        let files = self.local.files.len();
        let handlers = self.handlers(cx).len();
        if n + files + handlers == 0 {
            return list_height(self.result_count(cx));
        }
        let grid = if n == 0 {
            0.
        } else {
            SECTION + n.div_ceil(home::columns(w.viewport_size().width.into())) as f32 * GRID_ROW
        };
        let base =
            // Header 56, footer 38, top inset 8, minimum clearance 6.
            108. + grid + self.result_count(cx).saturating_sub(n + files + handlers) as f32 * 64.;
        let file_area = if files == 0 {
            0.
        } else {
            FILE_HEADING + files as f32 * FILE_ROW
        };
        let actions = if handlers == 0 {
            0.
        } else {
            SECTION + handlers as f32 * 64.
        };
        let height = base + file_area + actions;
        if height > 640.
            && files > 0
            && base + FILE_HEADING + FILE_ROW <= 640.
            && base + file_area > 640.
        {
            let start = base + FILE_HEADING;
            start + ((640. - start) / FILE_ROW).floor() * FILE_ROW
        } else {
            height.min(640.)
        }
    }
    pub(crate) fn activate_result(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let i = self.selected;
        let n = self.locations.count();
        if self.content.editor.is_some() {
            return;
        }
        if self.home_visible(cx) {
            let id = [0, 1, 2]
                .into_iter()
                .flat_map(|g| self.group_tiles(g, self.expanded[g]).0)
                .nth(i)
                .map(|t| t.id);
            if let Some(id) = id {
                self.launch_tile(&id, w, cx)
            }
            return;
        }
        if let Some((url, _)) = self.url(cx) {
            self.open_url(url, w, cx);
            return;
        }
        if i < n {
            self.open_location(i, w, cx);
            return;
        }
        if self.content.text.is_none()
            && let Some(to) = keywake_catalog::destination(&self.search.read(cx).value())
        {
            self.open_page(to, cx);
            return;
        }
        if let Some((id, _)) = &self.preview
            && let Some(p) = self.plugins.iter().find(|p| &p.id == id)
        {
            self.open_preview(p.clone(), w, cx);
            return;
        }
        let start = n + self.local.matched.len();
        if i < start {
            self.activate_local(false, w, cx);
            return;
        }
        let results = self.results(cx);
        let files = start + results.len();
        if let Some(p) = results.get(i - start) {
            self.open((*p).clone(), w, cx);
            return;
        }
        if i < files + self.local.files.len() {
            self.activate_local(false, w, cx);
            return;
        }
        if i == 0 && self.local.lookup.is_some() && self.content.text.is_none() {
            self.local.pending = true;
        } else if let Some(p) = self.handlers(cx).get(i - files - self.local.files.len()) {
            self.send_content((*p).clone(), w, cx);
        } else if self.local.lookup.is_some() {
            self.local.pending = true
        }
    }
    pub(crate) fn grid(&self, w: &Window, cx: &Context<Self>) -> Vec<AnyElement> {
        let mut rows = vec![];
        if self.local.matched.is_empty() {
            return rows;
        }
        let cols = home::columns(w.viewport_size().width.into());
        let mut i = self.locations.count();
        let total = self.local.total;
        rows.push(
            div()
                .flex()
                .justify_between()
                .items_center()
                .h(px(SECTION))
                .px_2()
                .text_size(px(12.))
                .text_color(ui::rgb(0x637385))
                .child(self.lang.text("app_results"))
                .when(total > 16, |d| {
                    d.child(
                        div()
                            .id("more-apps")
                            .cursor_pointer()
                            .text_color(ui::rgb(0x087d70))
                            .child(format!(
                                "{} ({total})",
                                self.lang.text(if self.local.expanded {
                                    "collapse"
                                } else {
                                    "show_all"
                                })
                            ))
                            .on_click(cx.listener(|a, _, w, cx| {
                                a.local.expanded = !a.local.expanded;
                                a.local.find(&a.search.read(cx).value());
                                a.selected = 0;
                                a.scroll.scroll_to_item(0);
                                a.present(w, cx);
                            })),
                    )
                })
                .into_any_element(),
        );
        for chunk in self.local.matched.chunks(cols) {
            let mut row = div().flex().h(px(GRID_ROW)).pb(px(4.)).w_full();
            for idx in chunk {
                let app = &self.local.apps[*idx];
                let tile = self.tile(&format!("app:{}", app.id)).unwrap();
                row = row.child(self.home_item(&tile, i, cols, w, cx));
                i += 1;
            }
            rows.push(row.into_any_element());
        }
        rows
    }
    pub(crate) fn tail_rows(&self, w: &Window, cx: &Context<Self>) -> Vec<AnyElement> {
        let mut rows = Vec::new();
        let mut i = self.locations.count() + self.results(cx).len() + self.local.matched.len();
        if !self.local.files.is_empty() {
            rows.push(
                div()
                    .h(px(FILE_HEADING))
                    .flex()
                    .items_center()
                    .px_2()
                    .text_size(px(12.))
                    .text_color(ui::rgb(0x637385))
                    .child(self.lang.text("file_results"))
                    .child(div().ml(px(12.)).flex_1().h(px(1.)).bg(ui::rgb(0xe5ebef)))
                    .into_any_element(),
            );
        }
        for hit in &self.local.files {
            let title = hit
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            let path = display_path(&hit.path);
            let open = hit.clone();
            let peek = hit.clone();
            let index = i;
            rows.push(
                div()
                    .id(("file", i))
                    .flex()
                    .gap_3()
                    .items_center()
                    .h(px(FILE_ROW))
                    .rounded_lg()
                    .px_3()
                    .cursor_pointer()
                    .when(i == self.selected, |d| d.bg(ui::rgb(0xeaf7f3)))
                    .hover(|s| s.bg(ui::rgb(0xe2f2ed)))
                    .child(ui::location_icon(
                        if hit.dir { "folder" } else { "file" },
                        30.,
                    ))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .items_center()
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(14.))
                                            .line_height(px(19.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(title),
                                    )
                                    .child(
                                        div()
                                            .flex_none()
                                            .text_size(px(11.))
                                            .text_color(ui::rgb(0x087d70))
                                            .child(self.lang.text(if hit.dir {
                                                "local_dir"
                                            } else {
                                                "local_file"
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(ui::rgb(0x5f7183))
                                    .line_height(px(16.))
                                    .child(compact_parent(w, &path)),
                            ),
                    )
                    .tooltip(move |w, cx| Tooltip::new(path.clone()).build(w, cx))
                    .child(
                        div()
                            .id(("peek", i))
                            .flex_none()
                            .px_2()
                            .py_1()
                            .text_color(ui::rgb(0x087d70))
                            .text_size(px(12.))
                            .child(self.lang.text("file_preview"))
                            .on_click(cx.listener(move |a, _, w, cx| {
                                cx.stop_propagation();
                                a.selected = index;
                                a.peek_file(peek.clone(), w, cx);
                            })),
                    )
                    .on_click(cx.listener(move |a, _, w, cx| {
                        a.launch_local(None, Some(open.clone()), false, w, cx)
                    }))
                    .into_any_element(),
            );
            i += 1;
        }
        let handlers = self.handlers(cx);
        if !handlers.is_empty() {
            rows.push(
                div()
                    .h(px(SECTION))
                    .flex()
                    .items_center()
                    .px_2()
                    .text_size(px(12.))
                    .text_color(ui::rgb(0x637385))
                    .child(self.lang.text("handlers"))
                    .into_any_element(),
            );
            for p in handlers {
                let p = p.clone();
                rows.push(
                    div()
                        .id(("action", i))
                        .h(px(64.))
                        .flex()
                        .items_center()
                        .gap_3()
                        .px_3()
                        .rounded_lg()
                        .cursor_pointer()
                        .when(i == self.selected, |d| d.bg(ui::rgb(0xeaf7f3)))
                        .hover(|d| d.bg(ui::rgb(0xe2f2ed)))
                        .child(ui::plugin_icon(&p.icon, 36.))
                        .child(p.name.clone())
                        .child(
                            div()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(ui::rgb(0x5f7183))
                                .child(p.id.clone()),
                        )
                        .on_click(cx.listener(move |a, _, w, cx| a.send_content(p.clone(), w, cx)))
                        .into_any_element(),
                );
                i += 1;
            }
        }
        rows
    }
    pub(crate) fn preview_body(&self, cx: &Context<Self>) -> AnyElement {
        let (path, data) = self.local.peek.as_ref().unwrap();
        div()
            .flex_1()
            .min_h_0()
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .truncate()
                            .flex_1()
                            .text_size(px(13.))
                            .child(display_path(path)),
                    )
                    .child(
                        div()
                            .id("close-preview")
                            .cursor_pointer()
                            .child("×")
                            .on_click(cx.listener(|a, _, w, cx| {
                                a.local.clear_peek();
                                a.present(w, cx);
                            })),
                    ),
            )
            .child(
                div()
                    .id("file-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .text_size(px(14.))
                    .child(match data {
                        Preview::Text(s) | Preview::Info(s) => {
                            div().child(s.clone()).into_any_element()
                        }
                        Preview::Image(bytes) => {
                            img(Arc::new(Image::from_bytes(ImageFormat::Png, bytes.clone())))
                                .object_fit(ObjectFit::Contain)
                                .w_full()
                                .h(px(274.))
                                .into_any_element()
                        }
                    }),
            )
            .into_any_element()
    }
}
