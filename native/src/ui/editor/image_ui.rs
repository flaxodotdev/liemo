// Image page: tool rail on the preview and a focused inspector for crop, corners, flip and cutout.

use super::{Editor, EditorPage, ImageTool};
use crate::model::types::*;
use crate::ui::theme::*;
use gpui::prelude::*;
use gpui::{div, px, Context, Div, SharedString, Window};

impl Editor {
    /// Page bar along the bottom of the window (Assemble · Edit · Image · Look · Sound · Export),
    /// as in Resolve, so the title bar stays for the project itself.
    pub(super) fn render_page_switcher(&self, _window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pages = [
            (EditorPage::Assemble, "clapperboard"),
            (EditorPage::Edit, "film"),
            (EditorPage::Image, "image"),
            (EditorPage::Look, "blend"),
            (EditorPage::Sound, "audio-lines"),
            (EditorPage::Export, "download"),
        ];
        div().flex_none().flex().justify_center().child(div().flex().items_center().gap(px(2.)).children(pages.into_iter().map(|(p, ic)| {
            let on = self.page == p;
            let color = if on { ink() } else { ink_muted() };
            div()
                .id(SharedString::from(format!("page-{}", p.id())))
                .flex()
                .items_center()
                .gap(px(6.))
                .h(px(26.))
                .px(px(10.))
                .rounded(px(8.))
                .cursor_pointer()
                .text_size(px(12.))
                .text_color(color)
                .when(on, |d| d.bg(surface1()))
                .hover(|s| s.text_color(ink()))
                .child(icon(ic, 14., color))
                .child(p.label())
                .on_click(cx.listener(move |this, _, window, cx| this.set_page(p, window, cx)))
                .into_any_element()
        })))
    }

    /// Tool rail shown above the stage on the Image page.
    pub(super) fn render_image_rail(&self, cx: &mut Context<Self>) -> Div {
        let tools = [
            (ImageTool::Select, "mouse-pointer-2", "Select"),
            (ImageTool::Crop, "crop", "Crop"),
            (ImageTool::Round, "square", "Round corners"),
            (ImageTool::Cutout, "scissors", "Cut out"),
        ];
        let mut row = div().flex().items_center().gap(px(4.)).rounded(px(10.)).bg(black_overlay(0.55)).px_2().py(px(4.));
        for (t, ic, tip) in tools {
            let on = self.image_tool == t;
            row = row.child(
                icon_button(
                    SharedString::from(format!("img-tool-{}", tip)),
                    ic,
                    tip,
                    None,
                    28.,
                    if on { Variant::Primary } else { Variant::Ghost },
                    cx.listener(move |this, _, _, cx| this.set_image_tool(t, cx)),
                )
                .when(on, |d| d.bg(surface3())),
            );
        }
        // Flip is always a pair of buttons, not a modal tool.
        let flip = self.store.selected_clip().cloned();
        if let Some(c) = flip.filter(|c| c.visual()) {
            let (fh, fv) = c.motion.as_ref().map(|m| (m.flip_h, m.flip_v)).unwrap_or((false, false));
            let id = c.id.clone();
            row = row
                .child(div().w(px(1.)).h(px(18.)).bg(hairline()).mx(px(2.)))
                .child(
                    button(SharedString::from(format!("rail-flip-h-{}", id)), if fh { Variant::Primary } else { Variant::Ghost }, 28.)
                        .text_size(px(11.))
                        .child("Flip H")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.store.commit();
                            this.store.update_clip(&id, |c| {
                                let mut m = c.motion.clone().unwrap_or_default();
                                m.flip_h = !m.flip_h;
                                c.motion = if m == Motion::default() { None } else { Some(m) };
                            });
                            cx.notify();
                        })),
                );
            let id = c.id.clone();
            row = row.child(
                button(SharedString::from(format!("rail-flip-v-{}", id)), if fv { Variant::Primary } else { Variant::Ghost }, 28.)
                    .text_size(px(11.))
                    .child("Flip V")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.store.commit();
                        this.store.update_clip(&id, |c| {
                            let mut m = c.motion.clone().unwrap_or_default();
                            m.flip_v = !m.flip_v;
                            c.motion = if m == Motion::default() { None } else { Some(m) };
                        });
                        cx.notify();
                    })),
            );
        }
        row
    }

    /// Extra corner presets for Round tool (shown under the rail when Round is active).
    pub(super) fn render_round_presets(&self, cx: &mut Context<Self>) -> Div {
        let id = self.store.selected_clip().map(|c| c.id.clone());
        div().flex().items_center().gap(px(4.)).rounded(px(10.)).bg(black_overlay(0.55)).px_2().py(px(4.)).children(
            [("none", "None"), ("round", "Round"), ("pill", "Pill"), ("circle", "Circle")].into_iter().map(|(k, l)| {
                let id = id.clone();
                button(SharedString::from(format!("rail-corner-{k}")), Variant::Secondary, 26.)
                    .text_size(px(11.))
                    .child(l)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(id) = &id {
                            this.apply_corner_preset(id, k);
                            cx.notify();
                        } else {
                            this.store.toast("Select a picture clip first");
                        }
                    }))
                    .into_any_element()
            }),
        )
    }
}
