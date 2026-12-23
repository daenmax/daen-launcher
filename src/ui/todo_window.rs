//! 待办窗口。

use chrono::{Datelike, Local, NaiveDate, TimeZone, Weekday};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::InteractiveElement as _;
use gpui_kit::StatefulInteractiveElement as _;
use gpui_kit::*;
use windows::Win32::Foundation::HWND;

use crate::{
    app::spawn_geometry_watcher,
    i18n::{t, tf},
    models::{TodoColors, TodoData, TodoItem},
    platform,
    state::{Host, HostEvent},
    ui,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum TodoTab {
    All,
    Today,
    Important,
    Completed,
}

fn today() -> NaiveDate {
    Local::now().date_naive()
}

struct TodoDialog {
    edit_id: Option<String>,
    content: Entity<TextareaState>,
    notes: Entity<TextareaState>,
    due: Option<NaiveDate>,
    color: String,
}

pub struct TodoWindow {
    host: Host,
    hwnd: HWND,
    tab: TodoTab,
    color_filter: String,
    quick_input: Entity<InputState>,
    dialog: Option<TodoDialog>,
    menu: Option<(Point<Pixels>, String, bool)>,
    error_dismissed: bool,
    sync_success: bool,
    pending_clear_quick: bool,
    focus_handle: FocusHandle,
    _subs: Vec<Subscription>,
}

impl TodoWindow {
    pub fn new(host: Host, hwnd: HWND, window: &mut Window, cx: &mut Context<Self>) -> Self {
        ui::install_destroy_on_close(window, cx, crate::app::WindowKind::Todo);
        window.set_window_title(&format!("{} {}", crate::state::display_title(), t("Main.Todo")));
        let quick_input = ui::new_input(window, cx, &t("Todo.QuickAddHint"), "");
        let focus_handle = cx.focus_handle();
        let subs = vec![cx.subscribe(&quick_input, |this, _, event: &InputEvent, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.quick_add(cx);
            } else {
                cx.notify();
            }
        })];
        let this = Self {
            host: host.clone(),
            hwnd,
            tab: TodoTab::All,
            color_filter: String::new(),
            quick_input,
            dialog: None,
            menu: None,
            error_dismissed: false,
            sync_success: false,
            pending_clear_quick: false,
            focus_handle,
            _subs: subs,
        };
        ui::apply_theme_and_backdrop(window, cx);
        let rx = host.subscribe();
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = rx.recv().await {
                if this
                    .update_in(cx, |this, window, cx| {
                        match &event {
                            HostEvent::SettingsChanged | HostEvent::LanguageChanged => {
                                ui::apply_theme_and_backdrop(window, cx);
                            }
                            HostEvent::TodoChanged => {
                                this.error_dismissed = false;
                            }
                            HostEvent::TodoSyncError(_) => {
                                this.error_dismissed = false;
                                this.sync_success = false;
                            }
                            _ => {}
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        spawn_geometry_watcher(crate::app::WindowKind::Todo, hwnd, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            smol::Timer::after(std::time::Duration::from_millis(60)).await;
            let _ = this.update_in(cx, |this, window, cx| {
                window.focus(&this.focus_handle, cx);
            });
        })
        .detach();
        this
    }

    fn quick_add(&mut self, cx: &mut Context<Self>) {
        let text = self.quick_input.read(cx).value().trim().to_string();
        if text.is_empty() {
            return;
        }
        let color = self.color_filter.clone();
        let host = self.host.clone();
        let _ = host.todo_mutate(|data| {
            data.items.push(
                TodoItem {
                    text: text.clone(),
                    color: color.clone(),
                    created_at: Local::now(),
                    ..Default::default()
                },
            );
        });
        self.pending_clear_quick = true;
        cx.notify();
    }

    fn open_dialog(&mut self, item: Option<&TodoItem>, window: &mut Window, cx: &mut Context<Self>) {
        let content_text = item.map(|i| i.text.clone()).unwrap_or_default();
        let notes_text = item.map(|i| i.notes.clone()).unwrap_or_default();
        let color = item
            .map(|i| i.color.clone())
            .unwrap_or_else(|| self.color_filter.clone());
        let due = item.and_then(|i| i.due_date.map(|d| d.date_naive()));
        let content = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx).placeholder(t("Todo.Content"));
            if !content_text.is_empty() {
                state.set_value(content_text.clone(), window, cx);
            }
            state
        });
        let notes = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx).placeholder(t("Todo.Notes"));
            if !notes_text.is_empty() {
                state.set_value(notes_text.clone(), window, cx);
            }
            state
        });
        self.dialog = Some(TodoDialog {
            edit_id: item.map(|i| i.id.clone()),
            content,
            notes,
            due,
            color,
        });
        cx.notify();
    }

    fn save_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.dialog.take() else {
            return;
        };
        let text = dialog.content.read(cx).value().trim().to_string();
        let notes = dialog.notes.read(cx).value().trim().to_string();
        let due_dt = dialog
            .due
            .and_then(|d| d.and_hms_opt(0, 0, 0))
            .and_then(|dt| Local.from_local_datetime(&dt).earliest());
        let color = TodoColors::normalize(&dialog.color);
        if let Some(id) = dialog.edit_id {
            let _ = self.host.todo_mutate(|data| {
                if let Some(item) = data.items.iter_mut().find(|i| i.id == id) {
                    if !text.is_empty() {
                        item.text = text.clone();
                    }
                    item.notes = notes.clone();
                    item.color = color.clone();
                    item.due_date = due_dt;
                }
            });
        } else if !text.is_empty() {
            let _ = self.host.todo_mutate(|data| {
                data.items.push(
                    TodoItem {
                        text: text.clone(),
                        notes: notes.clone(),
                        color: color.clone(),
                        due_date: due_dt,
                        created_at: Local::now(),
                        ..Default::default()
                    },
                );
            });
        }
        cx.notify();
    }

    fn toggle_completed(&mut self, id: &str, cx: &mut Context<Self>) {
        let _ = self.host.todo_mutate(|data| {
            if let Some(item) = data.items.iter_mut().find(|i| i.id == id) {
                item.is_completed = !item.is_completed;
                item.completed_at = if item.is_completed {
                    Some(Local::now())
                } else {
                    None
                };
            }
        });
        cx.notify();
    }

    fn toggle_important(&mut self, id: &str, cx: &mut Context<Self>) {
        let _ = self.host.todo_mutate(|data| {
            if let Some(item) = data.items.iter_mut().find(|i| i.id == id) {
                item.is_important = !item.is_important;
            }
        });
        cx.notify();
    }

    fn delete_item(&mut self, id: &str, cx: &mut Context<Self>) {
        let _ = self
            .host
            .todo_mutate(|data| data.items.retain(|i| i.id != id));
        cx.notify();
    }

    fn clear_completed(&mut self, cx: &mut Context<Self>) {
        let _ = self
            .host
            .todo_mutate(|data| data.items.retain(|i| !i.is_completed));
        cx.notify();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            if self.menu.is_some() {
                self.menu = None;
                cx.notify();
            } else if self.dialog.is_some() {
                self.dialog = None;
                cx.notify();
            } else {
                platform::request_close_window(self.hwnd);
            }
        }
    }

    fn render_dialog(&self, cx: &Context<Self>) -> AnyElement {
        let colors = cx.theme().colors;
        let Some(dialog) = &self.dialog else {
            return div().into_any_element();
        };
        let is_edit = dialog.edit_id.is_some();
        let mut color_row = div().flex().flex_row().flex_wrap().gap(px(4.));
        for marker in TodoColors::ALL {
            let selected = dialog.color == marker;
            let marker_s = marker.to_string();
            let bg = if marker.is_empty() {
                colors.group_box
            } else {
                ui::hsla_u32(parse_hex_rgba(TodoColors::hex(marker), 0.85))
            };
            color_row = color_row.child(
                div()
                    .id(format!("todo-dlg-color-{}", marker))
                    .w(px(28.))
                    .h(px(22.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(if selected { colors.primary } else { colors.border })
                    .bg(bg)
                    .text_size(px(11.))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                        if let Some(d) = &mut this.dialog {
                            d.color = marker_s.clone();
                        }
                        cx.notify();
                    }))
                    .child(if marker.is_empty() { t("Todo.Color.None") } else { String::new() }),
            );
        }
        let today_d = today();
        let quick_dates: [(&str, NaiveDate); 4] = [
            ("Todo.Due.Quick.Today", today_d),
            ("Todo.Due.Quick.Tomorrow", today_d + chrono::Duration::days(1)),
            (
                "Todo.Due.Quick.Saturday",
                today_d + chrono::Duration::days(((6 - today_d.weekday().num_days_from_monday() as i64) + 7) % 7),
            ),
            (
                "Todo.Due.Quick.Monday",
                today_d + chrono::Duration::days(((7 - today_d.weekday().num_days_from_monday() as i64) % 7).max(1)),
            ),
        ];
        let mut quick_row = div().flex().flex_row().gap(px(4.)).flex_wrap();
        for (key, date) in quick_dates {
            quick_row = quick_row.child(
                ui::button(format!("due-{}", key), t(key), ui::ButtonKind::Secondary, cx).on_click(cx.listener(
                    move |this, _: &ClickEvent, _w, cx| {
                        if let Some(d) = &mut this.dialog {
                            d.due = Some(date);
                        }
                        cx.notify();
                    },
                )),
            );
        }
        let due_display = dialog
            .due
            .map(|d| d.format("%Y-%m-%d").to_string())
            .unwrap_or_else(|| t("Todo.DueDate"));
        quick_row = quick_row
            .child(ui::button("due-clear", t("Todo.DueDate.Clear"), ui::ButtonKind::Ghost, cx).on_click(cx.listener(
                |this, _: &ClickEvent, _w, cx| {
                    if let Some(d) = &mut this.dialog {
                        d.due = None;
                    }
                    cx.notify();
                },
            )))
            .child(div().text_size(px(12.)).text_color(colors.muted_foreground).child(due_display));
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(ui::section_title(if is_edit { t("Todo.EditTitle") } else { t("Todo.AddDialogTitle") }, cx))
            .child(ui::text_label(t("Todo.Content"), 12.0, 0.8, cx))
            .child(Textarea::new(&dialog.content).h(px(80.)))
            .child(ui::text_label(t("Todo.Notes"), 12.0, 0.8, cx))
            .child(Textarea::new(&dialog.notes).h(px(80.)))
            .child(ui::text_label(t("Todo.DueDate"), 12.0, 0.8, cx))
            .child(quick_row)
            .child(ui::text_label(t("Todo.Color"), 12.0, 0.8, cx))
            .child(color_row)
            .child(
                div().flex().flex_row().justify_end().gap(px(8.))
                    .child(ui::button("todo-dlg-cancel", t("Dialog.Cancel"), ui::ButtonKind::Secondary, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                        this.dialog = None;
                        cx.notify();
                    })))
                    .child(ui::button("todo-dlg-save", t("Dialog.Save"), ui::ButtonKind::Primary, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                        this.save_dialog(cx);
                    }))),
            )
            .into_any_element()
    }
}

impl Render for TodoWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.pending_clear_quick {
            self.pending_clear_quick = false;
            self.quick_input.update(cx, |state, cx| state.set_value("", window, cx));
        }
        let colors = cx.theme().colors;
        let viewport = window.viewport_size();
        let settings = self.host.settings_snapshot();
        let (data, cloud_enabled, cloud_available, sync_error) = self.host.todo_view();
        let today_d = today();
        let filtered: Vec<TodoItem> = data
            .items
            .iter()
            .filter(|item| {
                let tab_ok = match self.tab {
                    TodoTab::All => !item.is_completed,
                    TodoTab::Today => {
                        !item.is_completed
                            && item.due_date.map(|d| d.date_naive() <= today_d).unwrap_or(false)
                    }
                    TodoTab::Important => !item.is_completed && item.is_important,
                    TodoTab::Completed => item.is_completed,
                };
                let color_ok = self.color_filter.is_empty() || item.color == self.color_filter;
                tab_ok && color_ok
            })
            .cloned()
            .collect();

        let title = format!("{} {}", crate::state::display_title(), t("Main.Todo"));
        let mut root = div()
            .id("todo-root")
            .flex()
            .flex_col()
            .size_full()
            .bg(ui::window_bg(cx))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _w, cx| this.on_key_down(event, cx)))
            .children(ui::frame_layer(cx))
            .child(ui::title_bar(&title, ui::TitleButtons::Full, cx));

        let mut body = div()
            .id("todo-body")
            .flex()
            .flex_col()
            .gap(px(6.))
            .flex_1()
            .min_h(px(0.))
            .m(px(8.))
            .rounded(px(8.))
            .bg(ui::paper_bg(cx))
            .p(px(12.));
        // 云同步错误条
        if let Some(err) = &sync_error {
            if !self.error_dismissed {
                body = body.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.))
                        .p(px(6.))
                        .rounded(px(6.))
                        .bg(ui::hsla_u32(0x7a1f1f99))
                        .child(div().flex_1().text_size(px(12.)).child(format!("{}\n{}", t("Todo.SyncFailed"), err)))
                        .child(div().id("todo-err-close").cursor_pointer().on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                            this.error_dismissed = true;
                            cx.notify();
                        })).child("✕")),
                );
            }
        }
        // 标签页
        let mut tabs = div().flex().flex_row().gap(px(4.));
        for (tab, key) in [
            (TodoTab::All, "Todo.Tab.All"),
            (TodoTab::Today, "Todo.Tab.Today"),
            (TodoTab::Important, "Todo.Tab.Important"),
            (TodoTab::Completed, "Todo.Tab.Completed"),
        ] {
            let selected = self.tab == tab;
            tabs = tabs.child(
                div()
                    .id(format!("todo-tab-{}", key))
                    .px(px(12.))
                    .py(px(5.))
                    .rounded(px(6.))
                    .text_size(px(13.))
                    .cursor_pointer()
                    .when(selected, |d| d.bg(colors.secondary).font_weight(FontWeight::SEMIBOLD))
                    .hover(|s| s.bg(colors.list_hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                        this.tab = tab;
                        cx.notify();
                    }))
                    .child(t(key)),
            );
        }
        body = body.child(tabs);
        // 颜色筛选
        let mut color_row = div().flex().flex_row().gap(px(3.));
        for marker in TodoColors::ALL {
            let selected = self.color_filter == marker;
            let marker_s = marker.to_string();
            let bg = if marker.is_empty() {
                colors.group_box
            } else {
                ui::hsla_u32(parse_hex_rgba(TodoColors::hex(marker), 1.0))
            };
            color_row = color_row.child(
                div()
                    .id(format!("todo-filter-{}", marker))
                    .w(px(26.))
                    .h(px(22.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(5.))
                    .border_1()
                    .border_color(if selected { colors.primary } else { colors.border })
                    .bg(bg)
                    .text_size(px(9.))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                        if this.color_filter == marker_s {
                            this.color_filter.clear();
                        } else {
                            this.color_filter = marker_s.clone();
                        }
                        cx.notify();
                    }))
                    .child(if marker.is_empty() { "∅" } else { "" }),
            );
        }
        body = body.child(color_row);
        // 快速添加
        body = body.child(
            div()
                .id("todo-quick-input")
                .child(Input::new(&self.quick_input).w_full()),
        );
        // 列表
        let mut list = div().id("todo-list").flex().flex_col().gap(px(5.)).flex_1().min_h(px(0.));
        if filtered.is_empty() {
            list = list.child(
                div()
                    .p(px(24.))
                    .text_color(colors.muted_foreground)
                    .child(t("Todo.Empty")),
            );
        }
        let important_color = settings.todo_important_color.clone();
        for item in &filtered {
            let id = item.id.clone();
            let bg = if item.is_important && !important_color.is_empty() {
                ui::hsla_u32(parse_hex_rgba(TodoColors::hex(&important_color), 0.14))
            } else {
                colors.secondary.opacity(0.55)
            };
            let due_text = if let Some(due) = item.due_date {
                if item.is_completed {
                    None
                } else {
                    let dd = due.date_naive();
                    if dd == today_d {
                        Some((t("Todo.Due.Today"), ui::hsla_u32(0xff6b6bff)))
                    } else if dd < today_d {
                        Some((t("Todo.Due.Overdue"), ui::hsla_u32(0xff6b6bff)))
                    } else {
                        Some((tf("Todo.Due.On", &[&dd.format("%Y/%-m/%-d").to_string()]), colors.muted_foreground))
                    }
                }
            } else {
                None
            };
            let completed = item.is_completed;
            let important = item.is_important;
            let text_color = if completed {
                colors.foreground.opacity(0.55)
            } else {
                colors.foreground
            };
            let mut content_col = div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.))
                .child(
                    div()
                        .text_size(px(14.))
                        .text_color(text_color)
                        .when(completed, |d| d.line_through())
                        .child(item.text.clone()),
                );
            if let Some((due_label, due_color)) = due_text {
                content_col = content_col.child(
                    div().text_size(px(11.)).text_color(due_color).child(due_label),
                );
            }
            if !item.notes.trim().is_empty() {
                content_col = content_col.child(
                    div()
                        .text_size(px(11.))
                        .text_color(colors.muted_foreground)
                        .child(item.notes.clone()),
                );
            }
            let mut row = div()
                .id(format!("todo-row-{}", item.id))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .p(px(8.))
                .rounded(px(6.))
                .bg(bg)
                .border_1()
                .border_color(colors.border.opacity(0.5))
                .on_mouse_down(MouseButton::Right, cx.listener({
                    let id = id.clone();
                    let important = item.is_important;
                    move |this, event: &MouseDownEvent, _w, cx| {
                        if event.button == MouseButton::Right {
                            cx.stop_propagation();
                            this.menu = Some((event.position, id.clone(), important));
                            cx.notify();
                        }
                    }
                }))
                .child(
                    div()
                        .id(format!("todo-check-{}", item.id))
                        .w(px(22.))
                        .h(px(22.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.))
                        .border_1()
                        .border_color(colors.border)
                        .cursor_pointer()
                        .on_click(cx.listener({
                            let id = id.clone();
                            move |this, _: &ClickEvent, _w, cx| this.toggle_completed(&id, cx)
                        }))
                        .child(if completed { "✓" } else { "" }),
                );
            if !item.color.is_empty() {
                row = row.child(
                    div()
                        .w(px(3.))
                        .h(px(20.))
                        .rounded(px(1.5))
                        .bg(ui::hsla_u32(parse_hex_rgba(TodoColors::hex(&item.color), 1.0))),
                );
            }
            row = row
                .child(content_col)
                .child(
                    div()
                        .id(format!("todo-star-{}", item.id))
                        .px(px(5.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .cursor_pointer()
                        .hover(|s| s.bg(colors.list_hover))
                        .on_click(cx.listener({
                            let id = id.clone();
                            move |this, _: &ClickEvent, _w, cx| this.toggle_important(&id, cx)
                        }))
                        .child(if important { "★" } else { "☆" }),
                )
                .child(
                    div()
                        .id(format!("todo-edit-{}", item.id))
                        .px(px(5.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .cursor_pointer()
                        .hover(|s| s.bg(colors.list_hover))
                        .on_click(cx.listener({
                            let item = item.clone();
                            move |this, _: &ClickEvent, window, cx| {
                                this.open_dialog(Some(&item), window, cx);
                            }
                        }))
                        .child("✎"),
                )
                .child(
                    div()
                        .id(format!("todo-del-{}", item.id))
                        .px(px(5.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .cursor_pointer()
                        .hover(|s| s.bg(colors.list_hover))
                        .on_click(cx.listener({
                            let id = id.clone();
                            move |this, _: &ClickEvent, _w, cx| this.delete_item(&id, cx)
                        }))
                        .child("🗑"),
                );
            list = list.child(row);
        }
        body = body.child(div().id("todo-scroll").flex_1().min_h(px(0.)).overflow_y_scroll().child(list));
        // 底栏
        let mut footer = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .pt(px(4.))
            .child(
                div()
                    .flex_1()
                    .text_size(px(12.))
                    .text_color(colors.muted_foreground)
                    .child(tf("Todo.ItemsCount", &[&data.items.len().to_string()])),
            );
        if cloud_enabled {
            let status = if self.sync_success {
                t("Todo.SyncSuccess")
            } else if !cloud_available && sync_error.is_some() {
                t("Todo.SyncFailed")
            } else {
                t("Todo.SyncRefresh")
            };
            footer = footer.child(
                ui::button("todo-sync", status, ui::ButtonKind::Secondary, cx).on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                    this.host.todo_reload_cloud();
                    this.sync_success = true;
                    cx.spawn(async move |this, cx| {
                        smol::Timer::after(std::time::Duration::from_millis(1000)).await;
                        let _ = this.update(cx, |this, cx| {
                            this.sync_success = false;
                            cx.notify();
                        });
                    })
                    .detach();
                    cx.notify();
                })),
            );
        }
        footer = footer
            .child(
                ui::button("todo-clear", t("Todo.ClearCompleted"), ui::ButtonKind::Secondary, cx)
                    .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| this.clear_completed(cx))),
            )
            .child(
                ui::button("todo-add", t("Todo.AddTask"), ui::ButtonKind::Primary, cx)
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.open_dialog(None, window, cx))),
            );
        body = body.child(footer);
        root = root.child(body);

        if let Some((pos, id, important)) = self.menu.clone() {
            let mut menu = div()
                .absolute()
                .left(pos.x)
                .top(pos.y)
                .min_w(px(150.))
                .bg(colors.popover)
                .border_1()
                .border_color(colors.border)
                .rounded(px(8.))
                .p(px(4.))
                .flex()
                .flex_col()
                .gap(px(2.))
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
            let entries = vec![
                (t("Todo.Edit"), 0usize),
                (if important { t("Todo.Unimportant") } else { t("Todo.Important") }, 1),
                (t("Todo.Delete"), 2),
            ];
            for (label, act) in entries {
                let id = id.clone();
                menu = menu.child(
                    div()
                        .id(format!("todo-menu-{}-{}", act, id))
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(px(5.))
                        .text_size(px(13.))
                        .cursor_pointer()
                        .hover(|s| s.bg(colors.list_hover))
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.menu = None;
                            match act {
                                0 => {
                                    let (data, _, _, _) = this.host.todo_view();
                                    if let Some(item) = data.items.iter().find(|i| i.id == id).cloned() {
                                        this.open_dialog(Some(&item), window, cx);
                                    }
                                }
                                1 => this.toggle_important(&id, cx),
                                _ => this.delete_item(&id, cx),
                            }
                            cx.notify();
                        }))
                        .child(label),
                );
            }
            root = root.child(
                div()
                    .id("todo-menu-backdrop")
                    .absolute()
                    .left(px(0.))
                    .top(px(0.))
                    .size_full()
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _w, cx| {
                        this.menu = None;
                        cx.notify();
                    }))
                    .child(menu),
            );
        }
        if self.dialog.is_some() {
            let panel = self.render_dialog(cx);
            root = root.child(
                div()
                    .id("todo-modal")
                    .absolute()
                    .left(px(0.))
                    .top(px(0.))
                    .w(viewport.width)
                    .h(viewport.height)
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(ui::hsla_u32(0x00000080))
                    .occlude()
                    .child(
                        div()
                            .id("todo-modal-panel")
                            .w(px(400.))
                            .max_h(viewport.height - px(30.))
                            .overflow_y_scroll()
                            .p(px(16.))
                            .rounded(px(10.))
                            .bg(colors.popover)
                            .border_1()
                            .border_color(colors.border)
                            .child(panel),
                    ),
            );
        }
        root
    }
}

fn parse_hex_rgba(hex: &str, alpha: f32) -> u32 {
    let s = hex.trim_start_matches('#');
    let value = u32::from_str_radix(s, 16).unwrap_or(0x8A8F98);
    let a = (alpha.clamp(0.0, 1.0) * 255.0) as u32;
    (value << 8) | a
}
