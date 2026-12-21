use std::collections::HashMap;

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Hsla, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, div, px,
};
use kangpos_core::DEFAULT_SPACE_COLOR;
use kangpos_core::storage::{Space, SpaceCounts};
use studio_shell::motion::animate_page_enter;

use crate::modals::{workspace_icon_name, workspace_monogram};
use crate::studio::{DragGhostView, KangPosView};
use crate::theme::{StudioPalette, parse_hex_color};

#[derive(Clone)]
struct DraggedWorkspaceRow {
    space_id: String,
    name: SharedString,
    accent: Hsla,
    from_index: usize,
}

pub fn render_manage_workspaces_page(
    spaces: &[Space],
    active_space_id: &str,
    counts: &HashMap<String, SpaceCounts>,
    palette: StudioPalette,
    cx: &mut Context<KangPosView>,
) -> impl IntoElement {
    let workspace_count = spaces.len();
    let hidden_count = spaces.iter().filter(|s| s.is_hidden).count();
    let synced_count = spaces.iter().filter(|s| s.sync_dir.is_some()).count();

    let mut summary_parts = vec![format!(
        "{} {}",
        workspace_count,
        if workspace_count == 1 {
            "workspace"
        } else {
            "workspaces"
        }
    )];
    if hidden_count > 0 {
        summary_parts.push(format!("{hidden_count} hidden"));
    }
    if synced_count > 0 {
        summary_parts.push(format!("{synced_count} synced"));
    }
    let summary_text = summary_parts.join(" · ");

    animate_page_enter(
        div()
            .size_full()
            .overflow_hidden()
            .flex()
            .justify_center()
            .px_8()
            .pt_5()
            .pb_6()
            .child(
                v_flex()
                    .w_full()
                    .max_w(px(940.0))
                    .h_full()
                    .gap_3()
                    .child(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(palette.text_muted)
                                    .child(summary_text),
                            )
                            .child(
                                h_flex()
                                    .id("manage-ws-new-btn")
                                    .h(px(32.0))
                                    .px_3p5()
                                    .rounded(px(6.0))
                                    .bg(palette.accent)
                                    .hover(|s| s.bg(palette.accent_hover))
                                    .items_center()
                                    .gap_1p5()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_new_space_modal(window, cx);
                                    }))
                                    .child(
                                        Icon::new(IconName::Plus)
                                            .size(px(13.0))
                                            .text_color(palette.accent_on),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                            .text_color(palette.accent_on)
                                            .child("New workspace"),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .id("manage-ws-card")
                            .flex_1()
                            .min_h_0()
                            .rounded(px(10.0))
                            .bg(palette.card_bg)
                            .border_1()
                            .border_color(palette.card_border)
                            .overflow_y_scroll()
                            .py_1()
                            .child(v_flex().children(spaces.iter().enumerate().map(
                                |(idx, space)| {
                                    let is_active = space.id == active_space_id;
                                    let is_hidden = space.is_hidden;
                                    let can_move_up = idx > 0;
                                    let can_move_down = idx + 1 < workspace_count;

                                    let sid_open = space.id.clone();
                                    let sid_drag = space.id.clone();
                                    let sid_over = space.id.clone();
                                    let sid_drop = space.id.clone();
                                    let sid_up = space.id.clone();
                                    let sid_down = space.id.clone();
                                    let sid_hide = space.id.clone();
                                    let sid_edit = space.id.clone();
                                    let space_name_drag = SharedString::from(space.name.clone());

                                    let initial = workspace_monogram(&space.name);
                                    let custom_icon = workspace_icon_name(space.icon.as_deref());
                                    let tint = parse_hex_color(
                                        space.color.as_deref().unwrap_or(DEFAULT_SPACE_COLOR),
                                    );

                                    let space_counts =
                                        counts.get(&space.id).copied().unwrap_or_default();
                                    let mut sub_parts = vec![
                                        format!(
                                            "{} {}",
                                            space_counts.templates,
                                            if space_counts.templates == 1 {
                                                "template"
                                            } else {
                                                "templates"
                                            }
                                        ),
                                        format!(
                                            "{} {}",
                                            space_counts.environments,
                                            if space_counts.environments == 1 {
                                                "environment"
                                            } else {
                                                "environments"
                                            }
                                        ),
                                    ];
                                    if let Some(dir) = space.sync_dir.as_deref()
                                        && !dir.is_empty()
                                    {
                                        sub_parts.push(format!("Synced: {dir}"));
                                    }
                                    let subtitle = sub_parts.join(" · ");

                                    h_flex()
                                        .id(SharedString::from(format!(
                                            "manage-ws-row-{}",
                                            space.id
                                        )))
                                        .px_3p5()
                                        .py_3()
                                        .items_center()
                                        .justify_between()
                                        .gap_3()
                                        .cursor_pointer()
                                        .when(idx > 0, |el| {
                                            el.border_t_1().border_color(palette.hairline_subtle)
                                        })
                                        .hover(|s| s.bg(palette.subtle_hover))
                                        .when(workspace_count > 1, |el| {
                                            let drag_payload = DraggedWorkspaceRow {
                                                space_id: sid_drag,
                                                name: space_name_drag,
                                                accent: tint,
                                                from_index: idx,
                                            };
                                            el.on_drag(drag_payload, move |dragged, _, _, cx| {
                                                cx.new(|_| DragGhostView {
                                                    label: dragged.name.clone(),
                                                    accent: dragged.accent,
                                                    bg: palette.modal_bg,
                                                    border: palette.card_border,
                                                    text: palette.text_primary,
                                                })
                                            })
                                            .drag_over::<DraggedWorkspaceRow>(
                                                move |style, dragged, _, _| {
                                                    if dragged.space_id != sid_over {
                                                        let style = style
                                                            .border_color(dragged.accent)
                                                            .bg(palette.subtle_hover);
                                                        if dragged.from_index < idx {
                                                            style.border_b_2()
                                                        } else {
                                                            style.border_t_2()
                                                        }
                                                    } else {
                                                        style
                                                    }
                                                },
                                            )
                                            .on_drop(cx.listener(
                                                move |this,
                                                      dragged: &DraggedWorkspaceRow,
                                                      _,
                                                      cx| {
                                                    if dragged.space_id != sid_drop {
                                                        this.reorder_space(
                                                            &dragged.space_id,
                                                            &sid_drop,
                                                            cx,
                                                        );
                                                    }
                                                },
                                            ))
                                        })
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.switch_space(sid_open.clone(), window, cx);
                                            this.close_manage_workspaces(window, cx);
                                        }))
                                        .child(
                                            h_flex()
                                                .flex_1()
                                                .min_w_0()
                                                .items_center()
                                                .gap_3()
                                                .child(
                                                    h_flex()
                                                        .items_center()
                                                        .gap_0p5()
                                                        .child(
                                                            div()
                                                                .id(SharedString::from(format!(
                                                                    "ws-grip-{}",
                                                                    space.id
                                                                )))
                                                                .py_1()
                                                                .px(px(2.0))
                                                                .rounded(px(4.0))
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .when(workspace_count > 1, |d| {
                                                                    d.cursor_grab().hover(|s| {
                                                                        s.bg(palette.subtle_fill)
                                                                    })
                                                                })
                                                                .on_click(|_, _, cx| {
                                                                    cx.stop_propagation();
                                                                })
                                                                .child(
                                                                    Icon::new(
                                                                        IconName::GripVertical,
                                                                    )
                                                                    .size(px(13.0))
                                                                    .text_color(
                                                                        palette
                                                                            .text_muted
                                                                            .opacity(0.6),
                                                                    ),
                                                                ),
                                                        )
                                                        .when(workspace_count > 1, |el| {
                                                            el.child(
                                                                v_flex()
                                                                    .on_mouse_down(
                                                                        MouseButton::Left,
                                                                        |_, _, cx| {
                                                                            cx.stop_propagation();
                                                                        },
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .id(SharedString::from(
                                                                                format!(
                                                                                    "ws-up-{}",
                                                                                    space.id
                                                                                ),
                                                                            ))
                                                                            .size(px(14.0))
                                                                            .rounded(px(3.0))
                                                                            .flex()
                                                                            .items_center()
                                                                            .justify_center()
                                                                            .when(can_move_up, |b| {
                                                                                b.cursor_pointer()
                                                                                    .hover(|s| {
                                                                                        s.bg(palette.subtle_fill)
                                                                                    })
                                                                                    .on_click(cx.listener(
                                                                                        move |this, _, _, cx| {
                                                                                            this.move_space(
                                                                                                sid_up.clone(),
                                                                                                -1,
                                                                                                cx,
                                                                                            );
                                                                                        },
                                                                                    ))
                                                                            })
                                                                            .child(
                                                                                Icon::new(
                                                                                    IconName::ChevronUp,
                                                                                )
                                                                                .size(px(10.0))
                                                                                .text_color(if can_move_up {
                                                                                    palette.text_muted
                                                                                } else {
                                                                                    palette
                                                                                        .text_muted
                                                                                        .opacity(0.25)
                                                                                }),
                                                                            ),
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .id(SharedString::from(
                                                                                format!(
                                                                                    "ws-down-{}",
                                                                                    space.id
                                                                                ),
                                                                            ))
                                                                            .size(px(14.0))
                                                                            .rounded(px(3.0))
                                                                            .flex()
                                                                            .items_center()
                                                                            .justify_center()
                                                                            .when(
                                                                                can_move_down,
                                                                                |b| {
                                                                                    b.cursor_pointer()
                                                                                        .hover(|s| {
                                                                                            s.bg(palette.subtle_fill)
                                                                                        })
                                                                                        .on_click(cx.listener(
                                                                                            move |this, _, _, cx| {
                                                                                                this.move_space(
                                                                                                    sid_down.clone(),
                                                                                                    1,
                                                                                                    cx,
                                                                                                );
                                                                                            },
                                                                                        ))
                                                                                },
                                                                            )
                                                                            .child(
                                                                                Icon::new(
                                                                                    IconName::ChevronDown,
                                                                                )
                                                                                .size(px(10.0))
                                                                                .text_color(if can_move_down {
                                                                                    palette.text_muted
                                                                                } else {
                                                                                    palette
                                                                                        .text_muted
                                                                                        .opacity(0.25)
                                                                                }),
                                                                            ),
                                                                    ),
                                                            )
                                                        }),
                                                )
                                                .child(
                                                    div()
                                                        .size(px(30.0))
                                                        .flex_shrink_0()
                                                        .rounded(px(6.0))
                                                        .bg(tint.opacity(0.26))
                                                        .border_1()
                                                        .border_color(tint.opacity(0.35))
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .text_size(px(12.5))
                                                        .font_weight(
                                                            gpui_kit::FontWeight::SEMIBOLD,
                                                        )
                                                        .text_color(palette.text_primary)
                                                        .child(match custom_icon {
                                                            Some(icon) => Icon::new(icon)
                                                                .size(px(14.0))
                                                                .text_color(palette.text_primary)
                                                                .into_any_element(),
                                                            None => initial.into_any_element(),
                                                        }),
                                                )
                                                .child(
                                                    v_flex()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .gap_0p5()
                                                        .child(
                                                            div()
                                                                .text_size(px(13.0))
                                                                .font_weight(
                                                                    gpui_kit::FontWeight::SEMIBOLD,
                                                                )
                                                                .text_color(if is_hidden {
                                                                    palette.text_muted
                                                                } else {
                                                                    palette.text_primary
                                                                })
                                                                .truncate()
                                                                .child(space.name.clone()),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_size(px(11.0))
                                                                .text_color(palette.text_muted)
                                                                .truncate()
                                                                .child(subtitle),
                                                        ),
                                                ),
                                        )
                                        .child(
                                            h_flex()
                                                .flex_shrink_0()
                                                .items_center()
                                                .gap_2()
                                                .when(is_active, |el| {
                                                    el.child(
                                                        div()
                                                            .px_2()
                                                            .py(px(2.0))
                                                            .rounded(px(4.0))
                                                            .bg(palette.accent_soft)
                                                            .text_size(px(9.5))
                                                            .font_weight(
                                                                gpui_kit::FontWeight::BOLD,
                                                            )
                                                            .text_color(palette.accent)
                                                            .child("OPEN"),
                                                    )
                                                })
                                                .when(is_hidden, |el| {
                                                    el.child(
                                                        div()
                                                            .px_2()
                                                            .py(px(2.0))
                                                            .rounded(px(4.0))
                                                            .bg(palette.subtle_fill)
                                                            .text_size(px(9.5))
                                                            .font_weight(
                                                                gpui_kit::FontWeight::BOLD,
                                                            )
                                                            .text_color(palette.text_muted)
                                                            .child("HIDDEN"),
                                                    )
                                                })
                                                .child(
                                                    div()
                                                        .id(SharedString::from(format!(
                                                            "manage-ws-hide-{}",
                                                            space.id
                                                        )))
                                                        .px_2()
                                                        .py_1()
                                                        .rounded(px(5.0))
                                                        .cursor_pointer()
                                                        .text_size(px(12.0))
                                                        .text_color(palette.text_secondary)
                                                        .hover(|s| {
                                                            s.bg(palette.subtle_fill)
                                                                .text_color(palette.text_primary)
                                                        })
                                                        .on_mouse_down(
                                                            MouseButton::Left,
                                                            |_, _, cx| {
                                                                cx.stop_propagation();
                                                            },
                                                        )
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.toggle_hide_space(
                                                                    sid_hide.clone(),
                                                                    cx,
                                                                );
                                                            },
                                                        ))
                                                        .child(if is_hidden {
                                                            "Show"
                                                        } else {
                                                            "Hide"
                                                        }),
                                                )
                                                .child(
                                                    div()
                                                        .id(SharedString::from(format!(
                                                            "manage-ws-edit-{}",
                                                            space.id
                                                        )))
                                                        .px_2()
                                                        .py_1()
                                                        .rounded(px(5.0))
                                                        .cursor_pointer()
                                                        .text_size(px(12.0))
                                                        .text_color(palette.text_secondary)
                                                        .hover(|s| {
                                                            s.bg(palette.subtle_fill)
                                                                .text_color(palette.text_primary)
                                                        })
                                                        .on_mouse_down(
                                                            MouseButton::Left,
                                                            |_, _, cx| {
                                                                cx.stop_propagation();
                                                            },
                                                        )
                                                        .on_click(cx.listener(
                                                            move |this, _, window, cx| {
                                                                this.open_edit_space_modal_for(
                                                                    sid_edit.clone(),
                                                                    window,
                                                                    cx,
                                                                );
                                                            },
                                                        ))
                                                        .child("Edit"),
                                                ),
                                        )
                                },
                            ))),
                    )
                    .child(
                        v_flex()
                            .pt_1()
                            .gap_1()
                            .text_size(px(11.0))
                            .text_color(palette.text_muted)
                            .child("Reorder rows to set the order used by the switcher and the rail footer. Hidden workspaces keep their place in that order.")
                            .child("Hiding the open workspace keeps it open; it leaves the rail after you switch away.")
                            .child("Delete stays inside workspace settings and requires confirmation."),
                    ),
            ),
        "manage-workspaces-enter",
    )
}
