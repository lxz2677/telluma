//! Agent integration settings tab: Antigravity, Codex, and generic MCP/Skill installers and snippets.

use super::*;

impl SettingsView {
    /// Open native macOS directory picker for project-scoped Agent MCP / Skill installation.
    pub(super) fn pick_agent_project_dir(&mut self, cx: &mut Context<Self>) {
        let lang = current_lang(cx);
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(lang.prompt_pick_agent_project().into()),
        });
        self._project_picker_task = Some(cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(dir) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |view, cx| {
                view.agent_project_dir = Some(dir);
                view.agent_notice = None;
                cx.notify();
            });
        }));
    }

    pub(super) fn render_agent_tab(&self, lang: Lang, cx: &mut Context<Self>) -> gpui::Div {
        let ui = self.ui_theme;
        let accent = ui.accent;
        let hover_bg = ui.hover;
        let ok_fg: gpui::Hsla = ui.success;
        let ok_bg: gpui::Hsla = ok_fg.opacity(if ui.is_dark() { 0.16 } else { 0.11 });
        let err_fg: gpui::Hsla = ui.danger;

        let exe_path = mcp::resolved_mcp_executable_path();
        let client = self.agent_client;
        let scope = self.agent_scope;
        let project_dir = self.agent_project_dir.clone();

        let status_badge = |installed: bool, on_label: &'static str, off_label: &'static str| {
            div()
                .px(px(8.0))
                .py(px(2.0))
                .rounded_full()
                .bg(if installed { ok_bg } else { ui.window_bg })
                .text_size(px(11.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if installed { ok_fg } else { ui.text_3 })
                .child(if installed { on_label } else { off_label })
        };

        let make_action_btn = |id: &'static str,
                               label: &'static str,
                               primary: bool,
                               disabled: bool,
                               on_click: Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>| {
            div()
                .id(id)
                .h(px(28.0))
                .px(px(12.0))
                .rounded(px(7.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .when(disabled, |el| {
                    el.bg(ui.window_bg)
                        .border_1()
                        .border_color(ui.border)
                        .text_color(ui.text_3.opacity(0.55))
                })
                .when(!disabled && primary, |el| {
                    el.bg(accent)
                        .text_color(gpui::white())
                        .hover(move |s| s.bg(accent.opacity(0.88)))
                })
                .when(!disabled && !primary, |el| {
                    el.bg(ui.window_bg)
                        .border_1()
                        .border_color(ui.border)
                        .text_color(ui.text)
                        .hover(move |s| s.bg(hover_bg))
                })
                .when(!disabled, |el| {
                    el.cursor(CursorStyle::PointingHand)
                        .on_mouse_down(MouseButton::Left, on_click)
                })
                .child(label)
        };

        // 1. Target client segmented control
        let clients = [
            ("Antigravity", mcp::AgentClient::Antigravity),
            ("Codex", mcp::AgentClient::Codex),
            (lang.agent_client_generic(), mcp::AgentClient::Generic),
        ];
        let mut client_seg = div()
            .flex()
            .flex_row()
            .p(px(2.0))
            .rounded(px(8.0))
            .bg(ui.window_bg)
            .gap(px(2.0));
        for (idx, (lbl, c)) in clients.into_iter().enumerate() {
            let active = client == c;
            client_seg = client_seg.child(
                div()
                    .id(("agent-client-seg", idx))
                    .h(px(26.0))
                    .px(px(12.0))
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .when(active, |el| el.bg(ui.control_bg).text_color(accent))
                    .when(!active, |el| el.text_color(ui.text_2))
                    .text_size(px(12.5))
                    .font_weight(if active {
                        FontWeight::MEDIUM
                    } else {
                        FontWeight::NORMAL
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.agent_client = c;
                            this.agent_notice = None;
                            // Sync manual snippet preview format to match selected client
                            this.agent_snippet_fmt = match c {
                                mcp::AgentClient::Codex => mcp::SnippetFormat::Toml,
                                mcp::AgentClient::Antigravity | mcp::AgentClient::Generic => {
                                    mcp::SnippetFormat::Json
                                }
                            };
                            cx.notify();
                        }),
                    )
                    .child(lbl),
            );
        }

        // 2. Scope segmented control (Global vs Project)
        let scopes = [
            (lang.agent_scope_global(), mcp::AgentScope::Global),
            (lang.agent_scope_project(), mcp::AgentScope::Project),
        ];
        let mut scope_seg = div()
            .flex()
            .flex_row()
            .p(px(2.0))
            .rounded(px(8.0))
            .bg(ui.window_bg)
            .gap(px(2.0));
        for (idx, (lbl, sc)) in scopes.into_iter().enumerate() {
            let active = scope == sc;
            scope_seg = scope_seg.child(
                div()
                    .id(("agent-scope-seg", idx))
                    .h(px(26.0))
                    .px(px(12.0))
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .when(active, |el| el.bg(ui.control_bg).text_color(accent))
                    .when(!active, |el| el.text_color(ui.text_2))
                    .text_size(px(12.5))
                    .font_weight(if active {
                        FontWeight::MEDIUM
                    } else {
                        FontWeight::NORMAL
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.agent_scope = sc;
                            this.agent_notice = None;
                            cx.notify();
                        }),
                    )
                    .child(lbl),
            );
        }

        // 3. Build Card 1 body dynamically according to (client, scope)
        let mut setup_card = settings_card(ui)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ui.text)
                            .child(lang.agent_client_label()),
                    )
                    .child(client_seg),
            )
            .child(div().w_full().h(px(1.0)).bg(ui.separator))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ui.text)
                            .child(lang.agent_scope_label()),
                    )
                    .child(scope_seg),
            );

        // Optional project folder selector row when scope == Project
        if scope == mcp::AgentScope::Project {
            let folder_text = project_dir
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| lang.agent_no_project_chosen().to_string());
            let has_folder = project_dir.is_some();

            setup_card = setup_card
                .child(div().w_full().h(px(1.0)).bg(ui.separator))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(10.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(7.0))
                                .bg(ui.window_bg)
                                .border_1()
                                .border_color(ui.border)
                                .overflow_hidden()
                                .text_size(px(12.0))
                                .text_color(if has_folder { ui.text } else { ui.text_3 })
                                .child(folder_text),
                        )
                        .child(make_action_btn(
                            "agent-pick-project",
                            if has_folder {
                                lang.agent_change_folder()
                            } else {
                                lang.agent_choose_folder()
                            },
                            !has_folder,
                            false,
                            Box::new(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                this.pick_agent_project_dir(cx);
                            })),
                        )),
                );
        }

        setup_card = setup_card.child(div().w_full().h(px(1.0)).bg(ui.separator));

        match (client, scope) {
            (mcp::AgentClient::Antigravity, mcp::AgentScope::Global) => {
                let mcp_installed = mcp::is_antigravity_mcp_installed();
                let skill_installed = mcp::is_antigravity_skill_installed();
                let exe_clone = exe_path.clone();

                setup_card = setup_card
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(ui.text)
                                                    .child(lang.agent_ag_mcp_title()),
                                            )
                                            .child(status_badge(
                                                mcp_installed,
                                                lang.agent_status_configured(),
                                                lang.agent_status_not_configured(),
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(ui.text_3)
                                            .child(lang.agent_ag_mcp_desc()),
                                    ),
                            )
                            .child(make_action_btn(
                                "agent-agy-global-mcp",
                                if mcp_installed {
                                    lang.agent_btn_update_config()
                                } else {
                                    lang.agent_btn_one_click_config()
                                },
                                !mcp_installed,
                                false,
                                Box::new(cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    let lang = current_lang(cx);
                                    match mcp::install_antigravity_mcp_config(&exe_clone) {
                                        Ok(path) => {
                                            this.agent_notice = Some((
                                                true,
                                                lang.agent_ag_mcp_ok(&path.display().to_string()),
                                            ));
                                        }
                                        Err(err) => this.agent_notice = Some((false, err)),
                                    }
                                    cx.notify();
                                })),
                            )),
                    )
                    .child(div().w_full().h(px(1.0)).bg(ui.separator))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(ui.text)
                                                    .child(lang.agent_skill_title()),
                                            )
                                            .child(status_badge(
                                                skill_installed,
                                                lang.agent_status_installed(),
                                                lang.agent_status_not_installed(),
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(ui.text_3)
                                            .child(lang.agent_ag_skill_desc()),
                                    ),
                            )
                            .child(make_action_btn(
                                "agent-agy-global-skill",
                                if skill_installed {
                                    lang.agent_btn_update_skill()
                                } else {
                                    lang.agent_btn_one_click_install()
                                },
                                !skill_installed,
                                false,
                                Box::new(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    let lang = current_lang(cx);
                                    match mcp::install_antigravity_skill() {
                                        Ok(path) => {
                                            this.agent_notice = Some((
                                                true,
                                                lang.agent_skill_ok(&path.display().to_string()),
                                            ));
                                        }
                                        Err(err) => this.agent_notice = Some((false, err)),
                                    }
                                    cx.notify();
                                })),
                            )),
                    );
            }
            (mcp::AgentClient::Antigravity, mcp::AgentScope::Project) => {
                let installed = project_dir
                    .as_deref()
                    .is_some_and(mcp::is_antigravity_project_plugin_installed);
                let dir_clone = project_dir.clone();
                let exe_clone = exe_path.clone();

                setup_card = setup_card.child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(px(3.0))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .text_size(px(13.0))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(ui.text)
                                                .child(lang.agent_ag_plugin_title()),
                                        )
                                        .when(project_dir.is_some(), |el| {
                                            el.child(status_badge(
                                                installed,
                                                lang.agent_status_installed(),
                                                lang.agent_status_not_installed(),
                                            ))
                                        }),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(ui.text_3)
                                        .child(lang.agent_ag_plugin_desc()),
                                ),
                        )
                        .child(make_action_btn(
                            "agent-agy-project-plugin",
                            if installed {
                                lang.agent_btn_update_plugin()
                            } else {
                                lang.agent_btn_install_plugin()
                            },
                            !installed,
                            dir_clone.is_none(),
                            Box::new(cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                let Some(dir) = dir_clone.as_deref() else {
                                    return;
                                };
                                let lang = current_lang(cx);
                                match mcp::install_antigravity_project_plugin(dir, &exe_clone) {
                                    Ok(path) => {
                                        this.agent_notice = Some((
                                            true,
                                            lang.agent_ag_plugin_ok(&path.display().to_string()),
                                        ));
                                    }
                                    Err(err) => this.agent_notice = Some((false, err)),
                                }
                                cx.notify();
                            })),
                        )),
                );
            }
            (mcp::AgentClient::Codex, mcp::AgentScope::Global) => {
                let mcp_installed = mcp::is_codex_global_mcp_installed();
                let skill_installed = mcp::is_codex_global_skill_installed();
                let exe_clone = exe_path.clone();

                setup_card = setup_card
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(ui.text)
                                                    .child(lang.agent_codex_mcp_title()),
                                            )
                                            .child(status_badge(
                                                mcp_installed,
                                                lang.agent_status_configured(),
                                                lang.agent_status_not_configured(),
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(ui.text_3)
                                            .child(lang.agent_codex_mcp_desc()),
                                    ),
                            )
                            .child(make_action_btn(
                                "agent-codex-global-mcp",
                                if mcp_installed {
                                    lang.agent_btn_update_config()
                                } else {
                                    lang.agent_btn_one_click_config()
                                },
                                !mcp_installed,
                                false,
                                Box::new(cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    let lang = current_lang(cx);
                                    match mcp::install_codex_global_mcp_config(&exe_clone) {
                                        Ok(path) => {
                                            this.agent_notice = Some((
                                                true,
                                                lang.agent_codex_mcp_ok(&path.display().to_string()),
                                            ));
                                        }
                                        Err(err) => this.agent_notice = Some((false, err)),
                                    }
                                    cx.notify();
                                })),
                            )),
                    )
                    .child(div().w_full().h(px(1.0)).bg(ui.separator))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(ui.text)
                                                    .child(lang.agent_skill_title()),
                                            )
                                            .child(status_badge(
                                                skill_installed,
                                                lang.agent_status_installed(),
                                                lang.agent_status_not_installed(),
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(ui.text_3)
                                            .child(lang.agent_codex_skill_desc()),
                                    ),
                            )
                            .child(make_action_btn(
                                "agent-codex-global-skill",
                                if skill_installed {
                                    lang.agent_btn_update_skill()
                                } else {
                                    lang.agent_btn_one_click_install()
                                },
                                !skill_installed,
                                false,
                                Box::new(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    let lang = current_lang(cx);
                                    match mcp::install_codex_global_skill() {
                                        Ok(path) => {
                                            this.agent_notice = Some((
                                                true,
                                                lang.agent_skill_ok(&path.display().to_string()),
                                            ));
                                        }
                                        Err(err) => this.agent_notice = Some((false, err)),
                                    }
                                    cx.notify();
                                })),
                            )),
                    );
            }
            (mcp::AgentClient::Codex, mcp::AgentScope::Project) => {
                let mcp_installed = project_dir
                    .as_deref()
                    .is_some_and(|d| mcp::is_codex_mcp_installed_at(&mcp::codex_project_mcp_config_path(d)));
                let skill_installed = project_dir
                    .as_deref()
                    .is_some_and(|d| mcp::standard_project_skill_path(d).is_file());
                let dir_mcp = project_dir.clone();
                let dir_skill = project_dir.clone();
                let exe_clone = exe_path.clone();

                setup_card = setup_card
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(ui.text)
                                                    .child(lang.agent_codex_proj_mcp_title()),
                                            )
                                            .when(project_dir.is_some(), |el| {
                                                el.child(status_badge(
                                                    mcp_installed,
                                                    lang.agent_status_configured(),
                                                    lang.agent_status_not_configured(),
                                                ))
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(ui.text_3)
                                            .child(lang.agent_codex_proj_mcp_desc()),
                                    ),
                            )
                            .child(make_action_btn(
                                "agent-codex-project-mcp",
                                if mcp_installed {
                                    lang.agent_btn_update_config()
                                } else {
                                    lang.agent_btn_one_click_config()
                                },
                                !mcp_installed,
                                dir_mcp.is_none(),
                                Box::new(cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    let Some(dir) = dir_mcp.as_deref() else {
                                        return;
                                    };
                                    let lang = current_lang(cx);
                                    match mcp::install_codex_project_mcp_config(dir, &exe_clone) {
                                        Ok(path) => {
                                            this.agent_notice = Some((
                                                true,
                                                lang.agent_codex_proj_mcp_ok(&path.display().to_string()),
                                            ));
                                        }
                                        Err(err) => this.agent_notice = Some((false, err)),
                                    }
                                    cx.notify();
                                })),
                            )),
                    )
                    .child(div().w_full().h(px(1.0)).bg(ui.separator))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(ui.text)
                                                    .child(lang.agent_proj_skill_title()),
                                            )
                                            .when(project_dir.is_some(), |el| {
                                                el.child(status_badge(
                                                    skill_installed,
                                                    lang.agent_status_installed(),
                                                    lang.agent_status_not_installed(),
                                                ))
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(ui.text_3)
                                            .child(lang.agent_proj_skill_desc()),
                                    ),
                            )
                            .child(make_action_btn(
                                "agent-codex-project-skill",
                                if skill_installed {
                                    lang.agent_btn_update_skill()
                                } else {
                                    lang.agent_btn_one_click_install()
                                },
                                !skill_installed,
                                dir_skill.is_none(),
                                Box::new(cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    let Some(dir) = dir_skill.as_deref() else {
                                        return;
                                    };
                                    let lang = current_lang(cx);
                                    match mcp::install_project_skill(dir) {
                                        Ok(path) => {
                                            this.agent_notice = Some((
                                                true,
                                                lang.agent_proj_skill_ok(&path.display().to_string()),
                                            ));
                                        }
                                        Err(err) => this.agent_notice = Some((false, err)),
                                    }
                                    cx.notify();
                                })),
                            )),
                    );
            }
            (mcp::AgentClient::Generic, mcp::AgentScope::Global) => {
                let exe_clone = exe_path.clone();
                setup_card = setup_card.child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(px(3.0))
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(ui.text)
                                        .child(lang.agent_generic_global_title()),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(ui.text_3)
                                        .child(lang.agent_generic_global_desc()),
                                ),
                        )
                        .child(make_action_btn(
                            "agent-generic-bootstrap",
                            lang.agent_btn_copy_auto_setup(),
                            true,
                            false,
                            Box::new(cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                let lang = current_lang(cx);
                                let prompt =
                                    mcp::build_agent_bootstrap_prompt_for(&exe_clone, None, lang);
                                cx.write_to_clipboard(ClipboardItem::new_string(prompt));
                                this.agent_notice =
                                    Some((true, lang.agent_copied_auto_setup().into()));
                                cx.notify();
                            })),
                        )),
                );
            }
            (mcp::AgentClient::Generic, mcp::AgentScope::Project) => {
                let mcp_installed = project_dir
                    .as_deref()
                    .is_some_and(|d| mcp::is_json_mcp_installed_at(&mcp::generic_project_mcp_config_path(d)));
                let skill_installed = project_dir
                    .as_deref()
                    .is_some_and(|d| mcp::standard_project_skill_path(d).is_file());
                let dir_mcp = project_dir.clone();
                let dir_skill = project_dir.clone();
                let exe_clone = exe_path.clone();

                setup_card = setup_card
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(ui.text)
                                                    .child(lang.agent_generic_proj_mcp_title()),
                                            )
                                            .when(project_dir.is_some(), |el| {
                                                el.child(status_badge(
                                                    mcp_installed,
                                                    lang.agent_status_configured(),
                                                    lang.agent_status_not_configured(),
                                                ))
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(ui.text_3)
                                            .child(lang.agent_generic_proj_mcp_desc()),
                                    ),
                            )
                            .child(make_action_btn(
                                "agent-generic-project-mcp",
                                if mcp_installed {
                                    lang.agent_btn_update_config()
                                } else {
                                    lang.agent_btn_write()
                                },
                                !mcp_installed,
                                dir_mcp.is_none(),
                                Box::new(cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    let Some(dir) = dir_mcp.as_deref() else {
                                        return;
                                    };
                                    let lang = current_lang(cx);
                                    match mcp::install_generic_project_mcp_config(dir, &exe_clone) {
                                        Ok(path) => {
                                            this.agent_notice = Some((
                                                true,
                                                lang.agent_wrote_path(&path.display().to_string()),
                                            ));
                                        }
                                        Err(err) => this.agent_notice = Some((false, err)),
                                    }
                                    cx.notify();
                                })),
                            )),
                    )
                    .child(div().w_full().h(px(1.0)).bg(ui.separator))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(ui.text)
                                                    .child(lang.agent_generic_proj_skill_title()),
                                            )
                                            .when(project_dir.is_some(), |el| {
                                                el.child(status_badge(
                                                    skill_installed,
                                                    lang.agent_status_installed(),
                                                    lang.agent_status_not_installed(),
                                                ))
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(ui.text_3)
                                            .child(lang.agent_generic_proj_skill_desc()),
                                    ),
                            )
                            .child(make_action_btn(
                                "agent-generic-project-skill",
                                if skill_installed {
                                    lang.agent_btn_update_skill()
                                } else {
                                    lang.agent_btn_one_click_install()
                                },
                                !skill_installed,
                                dir_skill.is_none(),
                                Box::new(cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    let Some(dir) = dir_skill.as_deref() else {
                                        return;
                                    };
                                    let lang = current_lang(cx);
                                    match mcp::install_project_skill(dir) {
                                        Ok(path) => {
                                            this.agent_notice = Some((
                                                true,
                                                lang.agent_generic_proj_skill_ok(
                                                    &path.display().to_string(),
                                                ),
                                            ));
                                        }
                                        Err(err) => this.agent_notice = Some((false, err)),
                                    }
                                    cx.notify();
                                })),
                            )),
                    );
            }
        }

        if let Some((is_ok, msg)) = self.agent_notice.clone() {
            setup_card = setup_card.child(
                div()
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(7.0))
                    .bg(if is_ok { ok_bg } else { err_fg.opacity(0.1) })
                    .text_size(px(11.5))
                    .text_color(if is_ok { ok_fg } else { err_fg })
                    .child(msg),
            );
        }

        // 4. Card 2: Manual config snippet (JSON / TOML / Command) + copy actions
        let fmt_options = [
            ("JSON", mcp::SnippetFormat::Json),
            ("TOML", mcp::SnippetFormat::Toml),
            (lang.agent_snippet_command(), mcp::SnippetFormat::Command),
        ];
        let mut fmt_seg = div()
            .flex()
            .flex_row()
            .p(px(2.0))
            .rounded(px(8.0))
            .bg(ui.window_bg)
            .gap(px(2.0));
        for (idx, (lbl, fmt)) in fmt_options.into_iter().enumerate() {
            let active = self.agent_snippet_fmt == fmt;
            fmt_seg = fmt_seg.child(
                div()
                    .id(("agent-fmt-seg", idx))
                    .h(px(24.0))
                    .px(px(10.0))
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .when(active, |el| el.bg(ui.control_bg).text_color(accent))
                    .when(!active, |el| el.text_color(ui.text_2))
                    .text_size(px(11.5))
                    .font_weight(if active {
                        FontWeight::MEDIUM
                    } else {
                        FontWeight::NORMAL
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.agent_snippet_fmt = fmt;
                            cx.notify();
                        }),
                    )
                    .child(lbl),
            );
        }

        let active_snippet = match self.agent_snippet_fmt {
            mcp::SnippetFormat::Json => mcp::build_mcp_config_snippet(&exe_path),
            mcp::SnippetFormat::Toml => mcp::build_mcp_toml_snippet(&exe_path),
            mcp::SnippetFormat::Command => mcp::build_mcp_command_snippet(&exe_path),
        };
        let snippet_copy_label = match self.agent_snippet_fmt {
            mcp::SnippetFormat::Json => lang.agent_copied_json(),
            mcp::SnippetFormat::Toml => lang.agent_copied_toml(),
            mcp::SnippetFormat::Command => lang.agent_copied_cmd(),
        };
        let snippet_for_copy = active_snippet.clone();
        let exe_for_prompt = exe_path.clone();
        let proj_for_prompt = if scope == mcp::AgentScope::Project {
            project_dir.clone()
        } else {
            None
        };

        let copy_snippet_btn = div()
            .id("agent-copy-snippet")
            .h(px(26.0))
            .px(px(10.0))
            .rounded(px(6.5))
            .bg(ui.window_bg)
            .border_1()
            .border_color(ui.border)
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(hover_bg))
            .text_size(px(11.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(accent)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.write_to_clipboard(ClipboardItem::new_string(snippet_for_copy.clone()));
                    this.agent_notice = Some((true, snippet_copy_label.into()));
                    cx.notify();
                }),
            )
            .child(lang.agent_btn_copy_config());

        let copy_skill_btn = div()
            .id("agent-copy-skill")
            .h(px(26.0))
            .px(px(10.0))
            .rounded(px(6.5))
            .bg(ui.window_bg)
            .border_1()
            .border_color(ui.border)
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(hover_bg))
            .text_size(px(11.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(ui.text)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let lang = current_lang(cx);
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        mcp::TELLUMA_SKILL_MD.to_string(),
                    ));
                    this.agent_notice = Some((true, lang.agent_copied_skill().into()));
                    cx.notify();
                }),
            )
            .child(lang.agent_btn_copy_skill());

        let copy_prompt_btn = div()
            .id("agent-copy-prompt")
            .h(px(26.0))
            .px(px(10.0))
            .rounded(px(6.5))
            .bg(ui.window_bg)
            .border_1()
            .border_color(ui.border)
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(hover_bg))
            .text_size(px(11.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(ui.text)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let lang = current_lang(cx);
                    let prompt = mcp::build_agent_bootstrap_prompt_for(
                        &exe_for_prompt,
                        proj_for_prompt.as_deref(),
                        lang,
                    );
                    cx.write_to_clipboard(ClipboardItem::new_string(prompt));
                    this.agent_notice = Some((true, lang.agent_copied_auto_setup_alt().into()));
                    cx.notify();
                }),
            )
            .child(lang.agent_btn_copy_auto_setup());

        // 5. Card 3: Tool overview
        let tools = [
            ("list_templates", lang.agent_tool_desc_list_templates()),
            ("list_recent_boards", lang.agent_tool_desc_list_recent()),
            ("create_board", lang.agent_tool_desc_create_board()),
            ("inspect_board", lang.agent_tool_desc_inspect_board()),
            ("edit_board", lang.agent_tool_desc_edit_board()),
            ("relayout_board", lang.agent_tool_desc_relayout_board()),
            ("export_html", lang.agent_tool_desc_export_html()),
            ("open_in_telluma", lang.agent_tool_desc_open_in_telluma()),
        ];
        let mut tool_list = div().flex().flex_col().gap(px(7.0));
        for (name, desc) in tools {
            tool_list = tool_list.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .px(px(6.5))
                            .py(px(1.5))
                            .rounded(px(5.0))
                            .bg(ui.window_bg)
                            .border_1()
                            .border_color(ui.border)
                            .font_family("Menlo")
                            .text_size(px(11.0))
                            .text_color(ui.text)
                            .child(name),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_right()
                            .text_size(px(12.0))
                            .text_color(ui.text_2)
                            .child(desc),
                    ),
            );
        }

        div()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(ui.text_2)
                    .child(lang.agent_intro()),
            )
            .child(setup_card)
            .child(
                settings_card(ui)
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .child(fmt_seg)
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(copy_snippet_btn)
                                    .child(copy_skill_btn)
                                    .child(copy_prompt_btn),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .p(px(10.0))
                            .rounded(px(8.0))
                            .bg(ui.window_bg)
                            .border_1()
                            .border_color(ui.border)
                            .font_family("Menlo")
                            .text_size(px(11.0))
                            .line_height(px(16.0))
                            .text_color(ui.text_2)
                            .child(active_snippet),
                    ),
            )
            .child(
                settings_card(ui)
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ui.text_3)
                            .child(lang.agent_tools_heading()),
                    )
                    .child(tool_list)
                    .child(div().w_full().h(px(1.0)).bg(ui.separator))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(ui.text_3)
                            .child(lang.agent_tools_footer()),
                    ),
            )
    }
}
