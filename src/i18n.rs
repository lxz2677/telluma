//! Internationalization (i18n) core for Telluma — Simplified Chinese (`Zh`) & idiomatic English (`En`).
//!
//! Pure-logic module with zero GPUI dependency:
//! - Persisted preference: [`LanguagePreference`] (`System` default, `Zh`, `En`).
//! - Resolved active language: [`Lang`] (`Zh` or `En`).
//! - Compile-time exhaustive translation methods on [`Lang`]: existing Chinese copy is preserved
//!   verbatim, while English copy follows native macOS HIG & creative-tool conventions rather than
//!   literal word-for-word translation.

use serde::{Deserialize, Serialize};

/// Persisted user language preference stored in `settings.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LanguagePreference {
    /// Follow the operating system's preferred language (default).
    #[default]
    System,
    /// Simplified Chinese (`简体中文`).
    Zh,
    /// English.
    En,
}

/// Active resolved UI language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Lang {
    #[default]
    Zh,
    En,
}

impl Lang {
    /// Parse a BCP-47 / POSIX locale identifier (e.g. `"zh-Hans-CN"`, `"zh_TW.UTF-8"`, `"en-US"`)
    /// into a supported Telluma [`Lang`].
    ///
    /// Any Chinese locale (`zh`, `zh-*`, `zh_*`) resolves to [`Lang::Zh`]; all others resolve to
    /// [`Lang::En`].
    pub fn parse_locale_tag(tag: &str) -> Self {
        let trimmed = tag.trim();
        let lower = trimmed.to_ascii_lowercase();
        if lower == "zh" || lower.starts_with("zh-") || lower.starts_with("zh_") {
            Self::Zh
        } else {
            Self::En
        }
    }

    /// Resolve a user [`LanguagePreference`] against the detected OS language.
    pub const fn resolve(pref: LanguagePreference, system_lang: Self) -> Self {
        match pref {
            LanguagePreference::System => system_lang,
            LanguagePreference::Zh => Self::Zh,
            LanguagePreference::En => Self::En,
        }
    }

    /// BCP-47 HTML `lang` attribute value.
    pub const fn html_lang(self) -> &'static str {
        match self {
            Self::Zh => "zh-CN",
            Self::En => "en",
        }
    }

    // =========================================================================
    // Language Preference Labels
    // =========================================================================

    pub const fn lang_pref_system(self) -> &'static str {
        match self {
            Self::Zh => "跟随系统",
            Self::En => "System",
        }
    }

    // =========================================================================
    // Native Top Menu Bar (`app_state.rs`)
    // =========================================================================

    pub const fn menu_welcome(self) -> &'static str {
        match self {
            Self::Zh => "首页",
            Self::En => "Home",
        }
    }

    pub const fn menu_settings(self) -> &'static str {
        match self {
            Self::Zh => "设置…",
            Self::En => "Settings…",
        }
    }

    pub const fn menu_services(self) -> &'static str {
        match self {
            Self::Zh => "服务",
            Self::En => "Services",
        }
    }

    pub const fn menu_quit(self) -> &'static str {
        match self {
            Self::Zh => "退出 Telluma",
            Self::En => "Quit Telluma",
        }
    }

    pub const fn menu_file(self) -> &'static str {
        match self {
            Self::Zh => "文件",
            Self::En => "File",
        }
    }

    pub const fn menu_new_board(self) -> &'static str {
        match self {
            Self::Zh => "新建画布",
            Self::En => "New Board",
        }
    }

    pub const fn menu_open(self) -> &'static str {
        match self {
            Self::Zh => "打开…",
            Self::En => "Open…",
        }
    }

    pub const fn menu_open_recent(self) -> &'static str {
        match self {
            Self::Zh => "打开最近",
            Self::En => "Open Recent",
        }
    }

    pub const fn menu_clear_recents(self) -> &'static str {
        match self {
            Self::Zh => "清除最近列表",
            Self::En => "Clear Menu",
        }
    }

    pub const fn menu_close(self) -> &'static str {
        match self {
            Self::Zh => "关闭",
            Self::En => "Close",
        }
    }

    pub const fn menu_save(self) -> &'static str {
        match self {
            Self::Zh => "存储",
            Self::En => "Save",
        }
    }

    pub const fn menu_save_as(self) -> &'static str {
        match self {
            Self::Zh => "另存为…",
            Self::En => "Save As…",
        }
    }

    pub const fn menu_rename(self) -> &'static str {
        match self {
            Self::Zh => "重命名…",
            Self::En => "Rename…",
        }
    }

    pub const fn menu_export_as(self) -> &'static str {
        match self {
            Self::Zh => "导出为",
            Self::En => "Export As",
        }
    }

    pub const fn menu_export_html(self) -> &'static str {
        match self {
            Self::Zh => "HTML…",
            Self::En => "HTML…",
        }
    }

    pub const fn menu_edit(self) -> &'static str {
        match self {
            Self::Zh => "编辑",
            Self::En => "Edit",
        }
    }

    pub const fn menu_undo(self) -> &'static str {
        match self {
            Self::Zh => "撤销",
            Self::En => "Undo",
        }
    }

    pub const fn menu_redo(self) -> &'static str {
        match self {
            Self::Zh => "重做",
            Self::En => "Redo",
        }
    }

    pub const fn menu_paste(self) -> &'static str {
        match self {
            Self::Zh => "粘贴",
            Self::En => "Paste",
        }
    }

    pub const fn menu_delete(self) -> &'static str {
        match self {
            Self::Zh => "删除",
            Self::En => "Delete",
        }
    }

    pub const fn menu_select_all(self) -> &'static str {
        match self {
            Self::Zh => "全选",
            Self::En => "Select All",
        }
    }

    pub const fn menu_view(self) -> &'static str {
        match self {
            Self::Zh => "显示",
            Self::En => "View",
        }
    }

    pub const fn menu_zoom_in(self) -> &'static str {
        match self {
            Self::Zh => "放大",
            Self::En => "Zoom In",
        }
    }

    pub const fn menu_zoom_out(self) -> &'static str {
        match self {
            Self::Zh => "缩小",
            Self::En => "Zoom Out",
        }
    }

    pub const fn menu_fit_to_window(self) -> &'static str {
        match self {
            Self::Zh => "适合窗口",
            Self::En => "Zoom to Fit",
        }
    }

    pub const fn menu_toggle_order_panel(self) -> &'static str {
        match self {
            Self::Zh => "显示 / 隐藏播放顺序",
            Self::En => "Show / Hide Play Order",
        }
    }

    pub const fn menu_resize_16_9(self) -> &'static str {
        match self {
            Self::Zh => "调整为最大 16:9",
            Self::En => "Fit Window to 16:9",
        }
    }

    pub const fn menu_toggle_fullscreen(self) -> &'static str {
        match self {
            Self::Zh => "进入 / 退出全屏",
            Self::En => "Toggle Full Screen",
        }
    }

    pub const fn menu_play(self) -> &'static str {
        match self {
            Self::Zh => "播放",
            Self::En => "Play",
        }
    }

    pub const fn menu_play_from_start(self) -> &'static str {
        match self {
            Self::Zh => "从第一步播放",
            Self::En => "Play from Start",
        }
    }

    pub const fn menu_play_from_selected(self) -> &'static str {
        match self {
            Self::Zh => "从选中处播放",
            Self::En => "Play from Selection",
        }
    }

    pub const fn menu_window(self) -> &'static str {
        match self {
            Self::Zh => "窗口",
            Self::En => "Window",
        }
    }

    pub const fn menu_help(self) -> &'static str {
        match self {
            Self::Zh => "帮助",
            Self::En => "Help",
        }
    }

    pub const fn menu_guide(self) -> &'static str {
        match self {
            Self::Zh => "使用指南",
            Self::En => "User Guide",
        }
    }

    pub const fn menu_shortcuts(self) -> &'static str {
        match self {
            Self::Zh => "快捷键",
            Self::En => "Keyboard Shortcuts",
        }
    }

    pub const fn prompt_open_board(self) -> &'static str {
        match self {
            Self::Zh => "打开 Telluma 画布",
            Self::En => "Open Telluma Board",
        }
    }

    pub const fn guide_board_title(self) -> &'static str {
        match self {
            Self::Zh => "Telluma 使用指南",
            Self::En => "Telluma User Guide",
        }
    }

    pub const fn untitled_board_name(self) -> &'static str {
        match self {
            Self::Zh => "未命名",
            Self::En => "Untitled",
        }
    }

    pub const fn err_open_canvas_window(self) -> &'static str {
        match self {
            Self::Zh => "无法打开画布窗口",
            Self::En => "Unable to open board window",
        }
    }

    pub const fn draft_badge(self) -> &'static str {
        match self {
            Self::Zh => "草稿",
            Self::En => "Draft",
        }
    }

    pub fn menu_recent_draft_label(self, title: &str) -> String {
        match self {
            Self::Zh => format!("{title}（草稿）"),
            Self::En => format!("{title} (Draft)"),
        }
    }

    pub fn err_delete_draft_failed(self, err: &str) -> String {
        match self {
            Self::Zh => format!("删除草稿失败：{err}"),
            Self::En => format!("Failed to delete draft: {err}"),
        }
    }

    // =========================================================================
    // Welcome Window (`welcome.rs`)
    // =========================================================================

    pub const fn welcome_tagline(self) -> &'static str {
        match self {
            Self::Zh => "把一件事讲清楚",
            Self::En => "Make every idea clear.",
        }
    }

    pub const fn welcome_new_board(self) -> &'static str {
        match self {
            Self::Zh => "新建画布",
            Self::En => "New Board",
        }
    }

    pub const fn welcome_open(self) -> &'static str {
        match self {
            Self::Zh => "打开…",
            Self::En => "Open…",
        }
    }

    pub const fn welcome_open_guide(self) -> &'static str {
        match self {
            Self::Zh => "打开使用指南",
            Self::En => "Open User Guide",
        }
    }

    pub const fn welcome_settings(self) -> &'static str {
        match self {
            Self::Zh => "设置…",
            Self::En => "Settings…",
        }
    }

    pub const fn welcome_recent_heading(self) -> &'static str {
        match self {
            Self::Zh => "最近打开",
            Self::En => "Recent",
        }
    }

    pub const fn welcome_recent_empty_title(self) -> &'static str {
        match self {
            Self::Zh => "还没有最近打开的画布",
            Self::En => "No Recent Boards",
        }
    }

    pub const fn welcome_recent_empty_hint(self) -> &'static str {
        match self {
            Self::Zh => "点击左侧「新建画布」或「打开使用指南」开始",
            Self::En => "Create a new board or open the User Guide to get started",
        }
    }

    pub fn welcome_recent_meta(self, rel_time: &str, steps: usize) -> String {
        match self {
            Self::Zh => format!("{rel_time} · {steps} 步"),
            Self::En => {
                if steps == 1 {
                    format!("{rel_time} · 1 step")
                } else {
                    format!("{rel_time} · {steps} steps")
                }
            }
        }
    }

    pub fn relative_time(self, epoch_secs: u64, now_secs: u64) -> String {
        let diff = now_secs.saturating_sub(epoch_secs);
        match self {
            Self::Zh => {
                if diff < 60 {
                    "刚刚".to_string()
                } else if diff < 3600 {
                    format!("{} 分钟前", diff / 60)
                } else if diff < 86_400 {
                    format!("{} 小时前", diff / 3600)
                } else if diff < 172_800 {
                    "昨天".to_string()
                } else {
                    format!("{} 天前", diff / 86_400)
                }
            }
            Self::En => {
                if diff < 60 {
                    "Just now".to_string()
                } else if diff < 3600 {
                    let m = diff / 60;
                    if m == 1 {
                        "1 min ago".to_string()
                    } else {
                        format!("{m} mins ago")
                    }
                } else if diff < 86_400 {
                    let h = diff / 3600;
                    if h == 1 {
                        "1 hr ago".to_string()
                    } else {
                        format!("{h} hrs ago")
                    }
                } else if diff < 172_800 {
                    "Yesterday".to_string()
                } else {
                    let d = diff / 86_400;
                    format!("{d} days ago")
                }
            }
        }
    }

    // =========================================================================
    // Settings Window (`settings_window.rs`)
    // =========================================================================

    pub const fn settings_tab_general(self) -> &'static str {
        match self {
            Self::Zh => "通用",
            Self::En => "General",
        }
    }

    pub const fn settings_tab_signature(self) -> &'static str {
        match self {
            Self::Zh => "署名",
            Self::En => "Signature",
        }
    }

    pub const fn settings_tab_playback(self) -> &'static str {
        match self {
            Self::Zh => "播放",
            Self::En => "Playback",
        }
    }

    pub const fn settings_tab_agent(self) -> &'static str {
        match self {
            Self::Zh => "Agent 接入",
            Self::En => "AI Agents",
        }
    }

    // --- General tab ---

    pub const fn settings_language_label(self) -> &'static str {
        match self {
            Self::Zh => "语言",
            Self::En => "Language",
        }
    }

    pub const fn settings_language_desc(self) -> &'static str {
        match self {
            Self::Zh => "默认跟随系统语言，切换后立即生效。",
            Self::En => "Follows your system language by default. Changes apply immediately.",
        }
    }

    pub const fn settings_appearance_label(self) -> &'static str {
        match self {
            Self::Zh => "外观",
            Self::En => "Appearance",
        }
    }

    pub const fn settings_appearance_light(self) -> &'static str {
        match self {
            Self::Zh => "浅色",
            Self::En => "Light",
        }
    }

    pub const fn settings_appearance_dark(self) -> &'static str {
        match self {
            Self::Zh => "深色",
            Self::En => "Dark",
        }
    }

    pub const fn settings_appearance_system(self) -> &'static str {
        match self {
            Self::Zh => "跟随系统",
            Self::En => "System",
        }
    }

    pub const fn settings_appearance_note(self) -> &'static str {
        match self {
            Self::Zh => "默认跟随系统外观，应用界面与画布模板同步切换，立即生效。",
            Self::En => "Follows your system appearance by default. Switches both UI and canvas templates immediately.",
        }
    }

    pub const fn settings_reopen_title(self) -> &'static str {
        match self {
            Self::Zh => "启动时重新打开上次的画布",
            Self::En => "Reopen last board on launch",
        }
    }

    pub const fn settings_reopen_desc(self) -> &'static str {
        match self {
            Self::Zh => "关掉后，每次打开 Telluma 都先显示首页。",
            Self::En => "When off, Telluma opens Home on launch.",
        }
    }

    pub const fn settings_template_title(self) -> &'static str {
        match self {
            Self::Zh => "新画布的模板",
            Self::En => "Default template",
        }
    }

    pub const fn settings_template_desc(self) -> &'static str {
        match self {
            Self::Zh => "画布建好后模板就固定了，之后不能切换。",
            Self::En => "A board's template is locked once created.",
        }
    }

    pub const fn settings_accent_note(self) -> &'static str {
        match self {
            Self::Zh => "界面强调色跟随 macOS「系统设置 › 外观 › 强调色」。",
            Self::En => "Accent color follows macOS System Settings › Appearance.",
        }
    }

    pub const fn template_beige(self) -> &'static str {
        match self {
            Self::Zh => "米黄",
            Self::En => "Warm Paper",
        }
    }

    // --- Signature tab ---

    pub const fn prompt_pick_signature_icon(self) -> &'static str {
        match self {
            Self::Zh => "选择署名图标（PNG / JPG / WebP / SVG）",
            Self::En => "Choose Signature Icon (PNG / JPG / WebP / SVG)",
        }
    }

    pub const fn sig_name_placeholder(self) -> &'static str {
        match self {
            Self::Zh => "频道名或昵称",
            Self::En => "Channel or display name",
        }
    }

    pub const fn sig_handle_placeholder(self) -> &'static str {
        match self {
            Self::Zh => "@账号（可选）",
            Self::En => "@handle (optional)",
        }
    }

    pub const fn sig_empty_hint(self) -> &'static str {
        match self {
            Self::Zh => "还没有署名条目。点击下方「＋ 添加一条」，播放时即可自动显示在画布角落。",
            Self::En => "No signature items yet. Click “+ Add Item” below to show your watermark in playback mode.",
        }
    }

    pub const fn sig_replace_icon(self) -> &'static str {
        match self {
            Self::Zh => "更换图标…",
            Self::En => "Replace Icon…",
        }
    }

    pub const fn sig_upload_icon(self) -> &'static str {
        match self {
            Self::Zh => "上传图标…",
            Self::En => "Upload Icon…",
        }
    }

    pub const fn sig_add_item(self) -> &'static str {
        match self {
            Self::Zh => "＋ 添加一条",
            Self::En => "+ Add Item",
        }
    }

    pub const fn sig_intro(self) -> &'static str {
        match self {
            Self::Zh => "播放时固定显示在画面角落。这里设置所有画布通用的内容；单张画布也可单独开关或调整位置。",
            Self::En => "Shown in the corner during playback. Configure your global signature here; individual boards can override visibility and corner.",
        }
    }

    pub const fn sig_default_corner(self) -> &'static str {
        match self {
            Self::Zh => "新画布的默认位置",
            Self::En => "Default corner",
        }
    }

    pub const fn sig_size(self) -> &'static str {
        match self {
            Self::Zh => "大小",
            Self::En => "Size",
        }
    }

    pub const fn sig_layout(self) -> &'static str {
        match self {
            Self::Zh => "排列",
            Self::En => "Layout",
        }
    }

    pub const fn sig_layout_column(self) -> &'static str {
        match self {
            Self::Zh => "纵向",
            Self::En => "Vertical",
        }
    }

    pub const fn sig_layout_row(self) -> &'static str {
        match self {
            Self::Zh => "横向",
            Self::En => "Horizontal",
        }
    }

    pub const fn corner_bottom_left(self) -> &'static str {
        match self {
            Self::Zh => "左下",
            Self::En => "Bottom Left",
        }
    }

    pub const fn corner_bottom_right(self) -> &'static str {
        match self {
            Self::Zh => "右下",
            Self::En => "Bottom Right",
        }
    }

    pub const fn corner_top_left(self) -> &'static str {
        match self {
            Self::Zh => "左上",
            Self::En => "Top Left",
        }
    }

    pub const fn corner_top_right(self) -> &'static str {
        match self {
            Self::Zh => "右上",
            Self::En => "Top Right",
        }
    }

    pub const fn corner_default(self) -> &'static str {
        match self {
            Self::Zh => "默认",
            Self::En => "Default",
        }
    }

    pub const fn corner_short_bottom_left(self) -> &'static str {
        match self {
            Self::Zh => "左下",
            Self::En => "BL",
        }
    }

    pub const fn corner_short_bottom_right(self) -> &'static str {
        match self {
            Self::Zh => "右下",
            Self::En => "BR",
        }
    }

    pub const fn corner_short_top_left(self) -> &'static str {
        match self {
            Self::Zh => "左上",
            Self::En => "TL",
        }
    }

    pub const fn corner_short_top_right(self) -> &'static str {
        match self {
            Self::Zh => "右上",
            Self::En => "TR",
        }
    }

    pub const fn size_small(self) -> &'static str {
        match self {
            Self::Zh => "小",
            Self::En => "S",
        }
    }

    pub const fn size_medium(self) -> &'static str {
        match self {
            Self::Zh => "中",
            Self::En => "M",
        }
    }

    pub const fn size_large(self) -> &'static str {
        match self {
            Self::Zh => "大",
            Self::En => "L",
        }
    }

    // --- Playback tab ---

    pub const fn play_always_hide_cursor_title(self) -> &'static str {
        match self {
            Self::Zh => "播放时始终隐藏鼠标",
            Self::En => "Always hide cursor during playback",
        }
    }

    pub const fn play_always_hide_cursor_desc(self) -> &'static str {
        match self {
            Self::Zh => "默认关闭：鼠标是讲解时的指示工具，只在翻页时临时隐藏。如果你的录屏软件会自己处理鼠标效果，可以打开。",
            Self::En => "Off by default so you can point while presenting (auto-hides on step advance). Turn on if your screen recorder handles cursor styling.",
        }
    }

    pub const fn play_auto_16_9_title(self) -> &'static str {
        match self {
            Self::Zh => "进入播放时，自动把窗口调成最大 16:9",
            Self::En => "Auto-fit window to max 16:9 on play",
        }
    }

    pub const fn play_auto_16_9_desc(self) -> &'static str {
        match self {
            Self::Zh => "默认关闭。也可以随时用「显示 › 调整为最大 16:9」（⌥⌘R）手动调整。",
            Self::En => "Off by default. You can also trigger View › Fit Window to 16:9 (⌥⌘R) anytime.",
        }
    }

    pub const fn play_shortcuts_heading(self) -> &'static str {
        match self {
            Self::Zh => "播放快捷键",
            Self::En => "Playback Shortcuts",
        }
    }

    pub const fn play_sc_next_label(self) -> &'static str {
        match self {
            Self::Zh => "下一个",
            Self::En => "Next step",
        }
    }

    pub const fn play_sc_next_keys(self) -> &'static str {
        match self {
            Self::Zh => "→ / 空格",
            Self::En => "→ / Space",
        }
    }

    pub const fn play_sc_prev_label(self) -> &'static str {
        match self {
            Self::Zh => "上一个",
            Self::En => "Previous step",
        }
    }

    pub const fn play_sc_overview_label(self) -> &'static str {
        match self {
            Self::Zh => "全景 / 长按看全部",
            Self::En => "Overview / Hold to peek all",
        }
    }

    pub const fn play_sc_peek_label(self) -> &'static str {
        match self {
            Self::Zh => "回看某个节点",
            Self::En => "Jump to a revealed card",
        }
    }

    pub const fn play_sc_peek_keys(self) -> &'static str {
        match self {
            Self::Zh => "点击节点",
            Self::En => "Click card",
        }
    }

    pub const fn play_sc_from_start_label(self) -> &'static str {
        match self {
            Self::Zh => "从第一步播放",
            Self::En => "Play from start",
        }
    }

    pub const fn play_sc_from_sel_label(self) -> &'static str {
        match self {
            Self::Zh => "从选中处播放",
            Self::En => "Play from selection",
        }
    }

    pub const fn play_sc_exit_label(self) -> &'static str {
        match self {
            Self::Zh => "回到编辑",
            Self::En => "Exit playback",
        }
    }

    // --- Agent tab ---

    pub const fn prompt_pick_agent_project(self) -> &'static str {
        match self {
            Self::Zh => "选择要接入 Telluma 的项目文件夹",
            Self::En => "Choose Project Folder for Telluma",
        }
    }

    pub const fn agent_intro(self) -> &'static str {
        match self {
            Self::Zh => "底层基于标准 stdio MCP 协议与开放 Skill 规范，支持全局或按项目接入 Antigravity、Codex 及任意外部 Agent Harness。",
            Self::En => "Built on standard stdio MCP and the open Agent Skills spec — connect globally or per-project with Antigravity, Codex, or any compatible AI harness.",
        }
    }

    pub const fn agent_client_label(self) -> &'static str {
        match self {
            Self::Zh => "目标客户端",
            Self::En => "Client",
        }
    }

    pub const fn agent_client_generic(self) -> &'static str {
        match self {
            Self::Zh => "通用 / 其他",
            Self::En => "Generic / Other",
        }
    }

    pub const fn agent_scope_label(self) -> &'static str {
        match self {
            Self::Zh => "生效范围",
            Self::En => "Scope",
        }
    }

    pub const fn agent_scope_global(self) -> &'static str {
        match self {
            Self::Zh => "全局",
            Self::En => "Global",
        }
    }

    pub const fn agent_scope_project(self) -> &'static str {
        match self {
            Self::Zh => "指定项目",
            Self::En => "Project",
        }
    }

    pub const fn agent_no_project_chosen(self) -> &'static str {
        match self {
            Self::Zh => "尚未选择项目文件夹",
            Self::En => "No project folder selected",
        }
    }

    pub const fn agent_change_folder(self) -> &'static str {
        match self {
            Self::Zh => "更换目录…",
            Self::En => "Change…",
        }
    }

    pub const fn agent_choose_folder(self) -> &'static str {
        match self {
            Self::Zh => "选择项目文件夹…",
            Self::En => "Choose Folder…",
        }
    }

    pub const fn agent_status_configured(self) -> &'static str {
        match self {
            Self::Zh => "已配置",
            Self::En => "Configured",
        }
    }

    pub const fn agent_status_not_configured(self) -> &'static str {
        match self {
            Self::Zh => "未配置",
            Self::En => "Not Set",
        }
    }

    pub const fn agent_status_installed(self) -> &'static str {
        match self {
            Self::Zh => "已安装",
            Self::En => "Installed",
        }
    }

    pub const fn agent_status_not_installed(self) -> &'static str {
        match self {
            Self::Zh => "未安装",
            Self::En => "Not Installed",
        }
    }

    pub const fn agent_btn_update_config(self) -> &'static str {
        match self {
            Self::Zh => "更新配置",
            Self::En => "Update",
        }
    }

    pub const fn agent_btn_one_click_config(self) -> &'static str {
        match self {
            Self::Zh => "一键配置",
            Self::En => "Configure",
        }
    }

    pub const fn agent_btn_update_skill(self) -> &'static str {
        match self {
            Self::Zh => "更新 Skill",
            Self::En => "Update Skill",
        }
    }

    pub const fn agent_btn_one_click_install(self) -> &'static str {
        match self {
            Self::Zh => "一键安装",
            Self::En => "Install",
        }
    }

    pub const fn agent_btn_update_plugin(self) -> &'static str {
        match self {
            Self::Zh => "更新项目插件",
            Self::En => "Update Plugin",
        }
    }

    pub const fn agent_btn_install_plugin(self) -> &'static str {
        match self {
            Self::Zh => "一键安装到项目",
            Self::En => "Install to Project",
        }
    }

    pub const fn agent_btn_write(self) -> &'static str {
        match self {
            Self::Zh => "一键写入",
            Self::En => "Write File",
        }
    }

    pub const fn agent_ag_mcp_title(self) -> &'static str {
        match self {
            Self::Zh => "Telluma MCP 服务",
            Self::En => "Telluma MCP Server",
        }
    }

    pub const fn agent_ag_mcp_desc(self) -> &'static str {
        match self {
            Self::Zh => "安全合并写入 ~/.gemini/config/mcp_config.json，保留其余 MCP 服务。",
            Self::En => "Safely merges into ~/.gemini/config/mcp_config.json while preserving existing servers.",
        }
    }

    pub fn agent_ag_mcp_ok(self, path: &str) -> String {
        match self {
            Self::Zh => format!("已写入 {path}，刷新或重启 Antigravity MCP 即可生效。"),
            Self::En => format!("Wrote {path}. Reload or restart Antigravity MCP to apply."),
        }
    }

    pub const fn agent_skill_title(self) -> &'static str {
        match self {
            Self::Zh => "Telluma 创作 Skill",
            Self::En => "Telluma Authoring Skill",
        }
    }

    pub const fn agent_ag_skill_desc(self) -> &'static str {
        match self {
            Self::Zh => "写入 ~/.gemini/config/skills/telluma/SKILL.md，教 Agent 叙事结构与布局。",
            Self::En => "Writes ~/.gemini/config/skills/telluma/SKILL.md to guide narrative structure and layout.",
        }
    }

    pub fn agent_skill_ok(self, path: &str) -> String {
        match self {
            Self::Zh => format!("已安装 Telluma Skill 到 {path}。"),
            Self::En => format!("Installed Telluma Skill to {path}."),
        }
    }

    pub const fn agent_ag_plugin_title(self) -> &'static str {
        match self {
            Self::Zh => "项目级 Plugin（MCP + Skill 打包）",
            Self::En => "Project Plugin (MCP + Skill Bundle)",
        }
    }

    pub const fn agent_ag_plugin_desc(self) -> &'static str {
        match self {
            Self::Zh => "安装到 <项目>/.agents/plugins/telluma/，仅在打开该项目时生效，不污染全局环境。",
            Self::En => "Installs to <project>/.agents/plugins/telluma/ — scoped cleanly to this project.",
        }
    }

    pub fn agent_ag_plugin_ok(self, path: &str) -> String {
        match self {
            Self::Zh => format!("已安装项目插件到 {path}，在该项目打开 Antigravity 即可自动生效。"),
            Self::En => format!("Installed project plugin to {path}. Open this project in Antigravity to activate."),
        }
    }

    pub const fn agent_codex_mcp_title(self) -> &'static str {
        match self {
            Self::Zh => "Codex MCP 服务",
            Self::En => "Codex MCP Server",
        }
    }

    pub const fn agent_codex_mcp_desc(self) -> &'static str {
        match self {
            Self::Zh => "安全合并写入 ~/.codex/config.toml（保留原有注释与其他配置）。",
            Self::En => "Safely merges into ~/.codex/config.toml while preserving comments and other entries.",
        }
    }

    pub fn agent_codex_mcp_ok(self, path: &str) -> String {
        match self {
            Self::Zh => format!("已写入 {path}，重启 Codex 会话即可生效。"),
            Self::En => format!("Wrote {path}. Restart your Codex session to apply."),
        }
    }

    pub const fn agent_codex_skill_desc(self) -> &'static str {
        match self {
            Self::Zh => "写入 ~/.agents/skills/telluma/SKILL.md（开放标准全局目录）。",
            Self::En => "Writes ~/.agents/skills/telluma/SKILL.md (open standard global directory).",
        }
    }

    pub const fn agent_codex_proj_mcp_title(self) -> &'static str {
        match self {
            Self::Zh => "项目级 Codex MCP",
            Self::En => "Project Codex MCP",
        }
    }

    pub const fn agent_codex_proj_mcp_desc(self) -> &'static str {
        match self {
            Self::Zh => "合并写入 <项目>/.codex/config.toml（仅在受信任的该项目生效）。",
            Self::En => "Merges into <project>/.codex/config.toml (active only in this trusted project).",
        }
    }

    pub fn agent_codex_proj_mcp_ok(self, path: &str) -> String {
        match self {
            Self::Zh => format!("已写入项目 Codex 配置 {path}。"),
            Self::En => format!("Wrote project Codex config to {path}."),
        }
    }

    pub const fn agent_proj_skill_title(self) -> &'static str {
        match self {
            Self::Zh => "项目级 Skill",
            Self::En => "Project Skill",
        }
    }

    pub const fn agent_proj_skill_desc(self) -> &'static str {
        match self {
            Self::Zh => "写入 <项目>/.agents/skills/telluma/SKILL.md（开放标准，多客户端通用）。",
            Self::En => "Writes <project>/.agents/skills/telluma/SKILL.md (open standard across clients).",
        }
    }

    pub fn agent_proj_skill_ok(self, path: &str) -> String {
        match self {
            Self::Zh => format!("已安装项目 Skill 到 {path}。"),
            Self::En => format!("Installed project Skill to {path}."),
        }
    }

    pub const fn agent_generic_global_title(self) -> &'static str {
        match self {
            Self::Zh => "适配 DeepSeek Harness / Claude Code / Cursor / 任意新框架",
            Self::En => "Works with Claude Code, Cursor, DeepSeek Harness & more",
        }
    }

    pub const fn agent_generic_global_desc(self) -> &'static str {
        match self {
            Self::Zh => "不同客户端全局路径各异：直接点右侧复制配置指令发给你的 Agent，由它按自身规范完成配置；或切到「指定项目」写入标准文件。",
            Self::En => "Global config paths vary by client. Copy the setup prompt to let your agent configure itself, or switch to Project scope to write standard files.",
        }
    }

    pub const fn agent_btn_copy_auto_setup(self) -> &'static str {
        match self {
            Self::Zh => "复制给 Agent 自动配置",
            Self::En => "Copy Auto-Setup Prompt",
        }
    }

    pub const fn agent_copied_auto_setup(self) -> &'static str {
        match self {
            Self::Zh => "已复制通用配置指令，直接粘贴发给你的 Agent 即可自动完成接入。",
            Self::En => "Copied setup prompt. Paste it to your agent to configure Telluma automatically.",
        }
    }

    pub const fn agent_generic_proj_mcp_title(self) -> &'static str {
        match self {
            Self::Zh => "标准项目 MCP（.mcp.json）",
            Self::En => "Standard Project MCP (.mcp.json)",
        }
    }

    pub const fn agent_generic_proj_mcp_desc(self) -> &'static str {
        match self {
            Self::Zh => "合并写入 <项目>/.mcp.json（Claude Code 及多数开源 Harness 原生支持）。",
            Self::En => "Merges into <project>/.mcp.json (supported natively by Claude Code and most harnesses).",
        }
    }

    pub fn agent_wrote_path(self, path: &str) -> String {
        match self {
            Self::Zh => format!("已写入 {path}。"),
            Self::En => format!("Wrote {path}."),
        }
    }

    pub const fn agent_generic_proj_skill_title(self) -> &'static str {
        match self {
            Self::Zh => "通用项目 Skill（.agents/skills）",
            Self::En => "Project Skill (.agents/skills)",
        }
    }

    pub const fn agent_generic_proj_skill_desc(self) -> &'static str {
        match self {
            Self::Zh => "写入 <项目>/.agents/skills/telluma/SKILL.md（Agent Skills 开放标准）。",
            Self::En => "Writes <project>/.agents/skills/telluma/SKILL.md (Agent Skills open standard).",
        }
    }

    pub fn agent_generic_proj_skill_ok(self, path: &str) -> String {
        match self {
            Self::Zh => format!("已安装通用项目 Skill 到 {path}。"),
            Self::En => format!("Installed project Skill to {path}."),
        }
    }

    pub const fn agent_snippet_command(self) -> &'static str {
        match self {
            Self::Zh => "启动命令",
            Self::En => "Command",
        }
    }

    pub const fn agent_copied_json(self) -> &'static str {
        match self {
            Self::Zh => "已复制 JSON 配置到剪贴板。",
            Self::En => "Copied JSON config to clipboard.",
        }
    }

    pub const fn agent_copied_toml(self) -> &'static str {
        match self {
            Self::Zh => "已复制 TOML 配置到剪贴板。",
            Self::En => "Copied TOML config to clipboard.",
        }
    }

    pub const fn agent_copied_cmd(self) -> &'static str {
        match self {
            Self::Zh => "已复制 MCP 启动命令到剪贴板。",
            Self::En => "Copied MCP launch command to clipboard.",
        }
    }

    pub const fn agent_btn_copy_config(self) -> &'static str {
        match self {
            Self::Zh => "复制配置",
            Self::En => "Copy Config",
        }
    }

    pub const fn agent_copied_skill(self) -> &'static str {
        match self {
            Self::Zh => "已复制 Telluma Skill 全文到剪贴板。",
            Self::En => "Copied full Telluma Skill to clipboard.",
        }
    }

    pub const fn agent_btn_copy_skill(self) -> &'static str {
        match self {
            Self::Zh => "复制 Skill",
            Self::En => "Copy Skill",
        }
    }

    pub const fn agent_copied_auto_setup_alt(self) -> &'static str {
        match self {
            Self::Zh => "已复制通用配置指令，粘贴给任意 Agent（DeepSeek Harness 等）即可自动接入。",
            Self::En => "Copied setup prompt. Paste it to any AI agent to set up Telluma automatically.",
        }
    }

    pub const fn agent_tools_heading(self) -> &'static str {
        match self {
            Self::Zh => "开放的 MCP 工具",
            Self::En => "Exposed MCP Tools",
        }
    }

    pub const fn agent_tools_footer(self) -> &'static str {
        match self {
            Self::Zh => "自动布局支持：flow_horizontal（左→右）· flow_vertical（上→下）· radial（中心 360° 扩散）· manual",
            Self::En => "Auto-layout modes: flow_horizontal (L→R) · flow_vertical (T→B) · radial (360° hub) · manual",
        }
    }

    pub const fn agent_tool_desc_list_templates(self) -> &'static str {
        match self {
            Self::Zh => "动态查询当前模板、卡片类型、配色槽位与布局模式",
            Self::En => "Query available templates, card types, color slots & layouts",
        }
    }

    pub const fn agent_tool_desc_list_recent(self) -> &'static str {
        match self {
            Self::Zh => "列出最近打开与草稿中的 .telluma 画布，免全盘搜索",
            Self::En => "List recent and draft .telluma boards without disk scanning",
        }
    }

    pub const fn agent_tool_desc_create_board(self) -> &'static str {
        match self {
            Self::Zh => "声明式生成标准 .telluma 画布并自动防重叠排版",
            Self::En => "Create a .telluma board declaratively with collision-free layout",
        }
    }

    pub const fn agent_tool_desc_inspect_board(self) -> &'static str {
        match self {
            Self::Zh => "读取已有 .telluma 的精简结构摘要",
            Self::En => "Read a compact structural summary of an existing board",
        }
    }

    pub const fn agent_tool_desc_edit_board(self) -> &'static str {
        match self {
            Self::Zh => "对已有画布批量增删改卡片、连线、分组与步骤",
            Self::En => "Batch add, update, or remove cards, edges, groups & steps",
        }
    }

    pub const fn agent_tool_desc_relayout_board(self) -> &'static str {
        match self {
            Self::Zh => "切换横向流 / 纵向流 / 360° 中心扩散布局",
            Self::En => "Re-flow an existing board into horizontal, vertical, or radial layout",
        }
    }

    pub const fn agent_tool_desc_export_html(self) -> &'static str {
        match self {
            Self::Zh => "直接导出离线可播放的单文件 HTML",
            Self::En => "Export a standalone offline playable HTML file",
        }
    }

    pub const fn agent_tool_desc_open_in_telluma(self) -> &'static str {
        match self {
            Self::Zh => "在桌面 Telluma 中打开画布继续微调与播放",
            Self::En => "Open the board in Telluma for fine-tuning and playback",
        }
    }

    // =========================================================================
    // Canvas UI, Modals, Menus & Toasts (`canvas.rs`, `edit_chrome.rs`, etc.)
    // =========================================================================

    pub const fn canvas_rename_placeholder(self) -> &'static str {
        match self {
            Self::Zh => "输入画布名称",
            Self::En => "Board name",
        }
    }

    pub fn toast_renamed(self, name: &str) -> String {
        match self {
            Self::Zh => format!("已重命名为「{name}」"),
            Self::En => format!("Renamed to “{name}”"),
        }
    }

    pub const fn sig_hidden_badge(self) -> &'static str {
        match self {
            Self::Zh => "署名已隐藏",
            Self::En => "Signature Hidden",
        }
    }

    pub const fn sig_popover_show_on_board(self) -> &'static str {
        match self {
            Self::Zh => "在此画布显示署名",
            Self::En => "Show signature on this board",
        }
    }

    pub const fn sig_popover_board_corner(self) -> &'static str {
        match self {
            Self::Zh => "此画布位置",
            Self::En => "Corner for this board",
        }
    }

    pub const fn sig_popover_edit_content(self) -> &'static str {
        match self {
            Self::Zh => "编辑署名内容…",
            Self::En => "Edit Signature…",
        }
    }

    // --- Shortcuts Modal ---

    pub const fn shortcuts_modal_title(self) -> &'static str {
        match self {
            Self::Zh => "快捷键",
            Self::En => "Keyboard Shortcuts",
        }
    }

    pub const fn shortcuts_sec_edit(self) -> &'static str {
        match self {
            Self::Zh => "编辑与创作",
            Self::En => "Editing & Creation",
        }
    }

    pub const fn shortcuts_sec_play(self) -> &'static str {
        match self {
            Self::Zh => "播放与演示",
            Self::En => "Playback & Presenting",
        }
    }

    pub const fn shortcuts_sec_view(self) -> &'static str {
        match self {
            Self::Zh => "视图与窗口",
            Self::En => "View & Window",
        }
    }

    pub const fn shortcuts_sec_file(self) -> &'static str {
        match self {
            Self::Zh => "文件与应用",
            Self::En => "File & App",
        }
    }

    pub const fn sc_select_tool(self) -> &'static str {
        match self {
            Self::Zh => "选择工具",
            Self::En => "Select tool",
        }
    }

    pub const fn sc_new_cards(self) -> &'static str {
        match self {
            Self::Zh => "新建文本 / 图片 / 代码 / 便签",
            Self::En => "New Text / Image / Code / Sticky",
        }
    }

    pub const fn sc_edit_card(self) -> &'static str {
        match self {
            Self::Zh => "编辑卡片文字（完成）",
            Self::En => "Edit card text (Done)",
        }
    }

    pub const fn sc_connect_order(self) -> &'static str {
        match self {
            Self::Zh => "按多选顺序连线",
            Self::En => "Connect in selection order",
        }
    }

    pub const fn sc_group_step(self) -> &'static str {
        match self {
            Self::Zh => "将多选卡片合为同一步",
            Self::En => "Combine into one step",
        }
    }

    pub const fn sc_lock_group(self) -> &'static str {
        match self {
            Self::Zh => "锁定 / 解锁多选组合",
            Self::En => "Lock / Unlock group",
        }
    }

    pub const fn sc_smart_paste(self) -> &'static str {
        match self {
            Self::Zh => "智能粘贴（图片 / 代码 / 文本）",
            Self::En => "Smart paste (image / code / text)",
        }
    }

    pub const fn sc_undo_redo(self) -> &'static str {
        match self {
            Self::Zh => "撤销 / 重做",
            Self::En => "Undo / Redo",
        }
    }

    pub const fn sc_select_all_delete(self) -> &'static str {
        match self {
            Self::Zh => "全选 / 删除选中",
            Self::En => "Select all / Delete",
        }
    }

    pub const fn sc_disable_snap(self) -> &'static str {
        match self {
            Self::Zh => "拖拽时临时关闭吸附对齐",
            Self::En => "Disable snapping while dragging",
        }
    }

    pub const fn sc_hold_cmd(self) -> &'static str {
        match self {
            Self::Zh => "按住 ⌘",
            Self::En => "Hold ⌘",
        }
    }

    pub const fn sc_play_start(self) -> &'static str {
        match self {
            Self::Zh => "从第一步开始播放",
            Self::En => "Play from first step",
        }
    }

    pub const fn sc_play_selected(self) -> &'static str {
        match self {
            Self::Zh => "从选中卡片开始播放",
            Self::En => "Play from selected card",
        }
    }

    pub const fn sc_next_step(self) -> &'static str {
        match self {
            Self::Zh => "下一步",
            Self::En => "Next step",
        }
    }

    pub const fn sc_next_step_keys(self) -> &'static str {
        match self {
            Self::Zh => "→ / 空格 / ⏎",
            Self::En => "→ / Space / ⏎",
        }
    }

    pub const fn sc_prev_step(self) -> &'static str {
        match self {
            Self::Zh => "上一步",
            Self::En => "Previous step",
        }
    }

    pub const fn sc_toggle_overview(self) -> &'static str {
        match self {
            Self::Zh => "切换已揭示全景",
            Self::En => "Toggle revealed overview",
        }
    }

    pub const fn sc_tap_f(self) -> &'static str {
        match self {
            Self::Zh => "短按 F",
            Self::En => "Tap F",
        }
    }

    pub const fn sc_hold_overview(self) -> &'static str {
        match self {
            Self::Zh => "锁存全部全景（点卡片直达）",
            Self::En => "Lock full overview (click to jump)",
        }
    }

    pub const fn sc_hold_f(self) -> &'static str {
        match self {
            Self::Zh => "长按 F",
            Self::En => "Hold F",
        }
    }

    pub const fn sc_home_end(self) -> &'static str {
        match self {
            Self::Zh => "跳至开头 / 结尾",
            Self::En => "Jump to start / end",
        }
    }

    pub const fn sc_exit_play(self) -> &'static str {
        match self {
            Self::Zh => "退出全景或返回编辑",
            Self::En => "Exit overview or playback",
        }
    }

    pub const fn sc_zoom(self) -> &'static str {
        match self {
            Self::Zh => "放大 / 缩小画布",
            Self::En => "Zoom in / out",
        }
    }

    pub const fn sc_fit_all(self) -> &'static str {
        match self {
            Self::Zh => "适合窗口显示全部",
            Self::En => "Zoom to fit all",
        }
    }

    pub const fn sc_toggle_order(self) -> &'static str {
        match self {
            Self::Zh => "显示 / 隐藏播放顺序面板",
            Self::En => "Show / hide Play Order panel",
        }
    }

    pub const fn sc_max_16_9(self) -> &'static str {
        match self {
            Self::Zh => "调整窗口为最大 16:9",
            Self::En => "Fit window to max 16:9",
        }
    }

    pub const fn sc_fullscreen(self) -> &'static str {
        match self {
            Self::Zh => "进入 / 退出全屏",
            Self::En => "Toggle full screen",
        }
    }

    pub const fn sc_toggle_shortcuts(self) -> &'static str {
        match self {
            Self::Zh => "打开 / 关闭快捷键",
            Self::En => "Show / hide shortcuts",
        }
    }

    pub const fn sc_new_board(self) -> &'static str {
        match self {
            Self::Zh => "新建画布",
            Self::En => "New board",
        }
    }

    pub const fn sc_open_board(self) -> &'static str {
        match self {
            Self::Zh => "打开画布…",
            Self::En => "Open board…",
        }
    }

    pub const fn sc_save_as(self) -> &'static str {
        match self {
            Self::Zh => "存储 / 另存为…",
            Self::En => "Save / Save As…",
        }
    }

    pub const fn sc_export_html(self) -> &'static str {
        match self {
            Self::Zh => "导出为 HTML…",
            Self::En => "Export as HTML…",
        }
    }

    pub const fn sc_close_window(self) -> &'static str {
        match self {
            Self::Zh => "关闭当前窗口",
            Self::En => "Close window",
        }
    }

    pub const fn sc_open_settings(self) -> &'static str {
        match self {
            Self::Zh => "打开设置",
            Self::En => "Open Settings",
        }
    }

    pub const fn sc_quit(self) -> &'static str {
        match self {
            Self::Zh => "退出 Telluma",
            Self::En => "Quit Telluma",
        }
    }

    // --- Export HTML Modal ---

    pub const fn export_modal_title(self) -> &'static str {
        match self {
            Self::Zh => "导出为 HTML",
            Self::En => "Export as HTML",
        }
    }

    pub const fn export_modal_desc(self) -> &'static str {
        match self {
            Self::Zh => "导出为单个离线播放 HTML 文件，可在任意电脑、平板或手机浏览器中演示。",
            Self::En => "Creates a single self-contained HTML file you can present offline on any desktop, tablet, or phone.",
        }
    }

    pub const fn export_include_sig_title(self) -> &'static str {
        match self {
            Self::Zh => "包含画布署名",
            Self::En => "Include signature",
        }
    }

    pub const fn export_include_sig_desc(self) -> &'static str {
        match self {
            Self::Zh => "将当前全局署名快照内联到导出的演示页角落",
            Self::En => "Embed your current signature watermark in the corner",
        }
    }

    pub const fn export_include_sig_unconfigured(self) -> &'static str {
        match self {
            Self::Zh => "尚未在设置中配置署名内容",
            Self::En => "No signature configured in Settings yet",
        }
    }

    pub const fn export_open_browser_title(self) -> &'static str {
        match self {
            Self::Zh => "导出后在浏览器中打开",
            Self::En => "Open in browser after export",
        }
    }

    pub const fn export_open_browser_desc(self) -> &'static str {
        match self {
            Self::Zh => "写入完成后自动调用默认浏览器预览播放效果",
            Self::En => "Preview the presentation right away in your default browser",
        }
    }

    pub const fn btn_cancel(self) -> &'static str {
        match self {
            Self::Zh => "取消",
            Self::En => "Cancel",
        }
    }

    pub const fn btn_export(self) -> &'static str {
        match self {
            Self::Zh => "导出…",
            Self::En => "Export…",
        }
    }

    // --- Canvas Toasts & Prompts ---

    pub fn toast_autosave_failed(self, err: &str) -> String {
        match self {
            Self::Zh => format!("自动保存失败：{err}"),
            Self::En => format!("Autosave failed: {err}"),
        }
    }

    pub const fn toast_new_empty_board(self) -> &'static str {
        match self {
            Self::Zh => "已新建空白画布",
            Self::En => "Created new board",
        }
    }

    pub fn toast_opened(self, title: &str) -> String {
        match self {
            Self::Zh => format!("已打开「{title}」"),
            Self::En => format!("Opened “{title}”"),
        }
    }

    pub const fn toast_saved(self) -> &'static str {
        match self {
            Self::Zh => "已保存",
            Self::En => "Saved",
        }
    }

    pub fn toast_saved_named(self, title: &str) -> String {
        match self {
            Self::Zh => format!("已保存「{title}」"),
            Self::En => format!("Saved “{title}”"),
        }
    }

    pub fn toast_save_failed(self, err: &str) -> String {
        match self {
            Self::Zh => format!("保存失败：{err}"),
            Self::En => format!("Save failed: {err}"),
        }
    }

    pub const fn toast_export_empty(self) -> &'static str {
        match self {
            Self::Zh => "当前画布还没有卡片，无法导出播放页",
            Self::En => "Add at least one card before exporting",
        }
    }

    pub const fn export_fallback_filename(self) -> &'static str {
        match self {
            Self::Zh => "演示.html",
            Self::En => "presentation.html",
        }
    }

    pub fn toast_exported(self, file_name: &str) -> String {
        match self {
            Self::Zh => format!("已导出「{file_name}」"),
            Self::En => format!("Exported “{file_name}”"),
        }
    }

    pub fn toast_export_failed(self, err: &str) -> String {
        match self {
            Self::Zh => format!("导出失败：{err}"),
            Self::En => format!("Export failed: {err}"),
        }
    }

    pub const fn toast_pasted_image(self) -> &'static str {
        match self {
            Self::Zh => "已粘贴图片",
            Self::En => "Pasted image",
        }
    }

    pub const fn toast_pasted(self) -> &'static str {
        match self {
            Self::Zh => "已粘贴",
            Self::En => "Pasted",
        }
    }

    pub const fn toast_replaced_image(self) -> &'static str {
        match self {
            Self::Zh => "已替换图片",
            Self::En => "Image replaced",
        }
    }

    pub fn toast_imported_images(self, count: usize) -> String {
        match self {
            Self::Zh => {
                if count <= 1 {
                    "已导入图片".to_string()
                } else {
                    format!("已导入 {count} 张图片")
                }
            }
            Self::En => {
                if count <= 1 {
                    "Image imported".to_string()
                } else {
                    format!("Imported {count} images")
                }
            }
        }
    }

    pub const fn toast_drop_image_formats(self) -> &'static str {
        match self {
            Self::Zh => "请拖入 PNG / JPG / WebP / GIF / SVG 图片文件",
            Self::En => "Drop a PNG, JPG, WebP, GIF, or SVG image",
        }
    }

    pub const fn prompt_pick_image(self) -> &'static str {
        match self {
            Self::Zh => "选择图片",
            Self::En => "Choose Image",
        }
    }

    pub const fn toast_unsupported_image(self) -> &'static str {
        match self {
            Self::Zh => "不支持的图片格式（支持 PNG / JPG / WebP / GIF / SVG）",
            Self::En => "Unsupported image format (PNG, JPG, WebP, GIF, or SVG only)",
        }
    }

    pub const fn toast_updated_image(self) -> &'static str {
        match self {
            Self::Zh => "已更新图片",
            Self::En => "Image updated",
        }
    }

    pub fn toast_read_image_failed(self, err: &str) -> String {
        match self {
            Self::Zh => format!("读取图片失败：{err}"),
            Self::En => format!("Failed to read image: {err}"),
        }
    }

    pub const fn toast_fullscreen_no_16_9(self) -> &'static str {
        match self {
            Self::Zh => "全屏状态下无需调整 16:9",
            Self::En => "Already in full screen",
        }
    }

    pub fn toast_resized_16_9(self, w: u32, h: u32) -> String {
        match self {
            Self::Zh => format!("窗口已调整为 {w}×{h}（16:9）"),
            Self::En => format!("Window fitted to {w}×{h} (16:9)"),
        }
    }

    pub const fn toast_undone(self) -> &'static str {
        match self {
            Self::Zh => "已撤销",
            Self::En => "Undone",
        }
    }

    pub const fn toast_redone(self) -> &'static str {
        match self {
            Self::Zh => "已重做",
            Self::En => "Redone",
        }
    }

    pub const fn toast_connect_need_two(self) -> &'static str {
        match self {
            Self::Zh => "先按住 ⇧ 选中两个节点，再按 L",
            Self::En => "Shift-click at least two cards, then press L",
        }
    }

    pub const fn toast_edge_already_exists(self) -> &'static str {
        match self {
            Self::Zh => "选中节点之间已有连线",
            Self::En => "Selected cards are already connected",
        }
    }

    pub fn toast_connected_edges(self, count: usize) -> String {
        match self {
            Self::Zh => format!("已按顺序连好 {count} 条线"),
            Self::En => {
                if count == 1 {
                    "Connected 1 link".to_string()
                } else {
                    format!("Connected {count} links in order")
                }
            }
        }
    }

    pub const fn toast_group_need_two(self) -> &'static str {
        match self {
            Self::Zh => "先按住 ⇧ 选中两个以上节点，再按 G",
            Self::En => "Shift-click two or more cards, then press G",
        }
    }

    pub const fn toast_grouped_step(self) -> &'static str {
        match self {
            Self::Zh => "已合成一步，播放时同时出现",
            Self::En => "Combined into one step — reveals together",
        }
    }

    pub const fn toast_already_same_step(self) -> &'static str {
        match self {
            Self::Zh => "选中节点已在同一步中",
            Self::En => "Already in the same step",
        }
    }

    pub const fn toast_opened_link(self) -> &'static str {
        match self {
            Self::Zh => "已在浏览器中打开链接",
            Self::En => "Opened link in browser",
        }
    }

    pub const fn toast_split_step(self) -> &'static str {
        match self {
            Self::Zh => "已单独成为一步",
            Self::En => "Split into its own step",
        }
    }

    pub const fn toast_reordered_steps(self) -> &'static str {
        match self {
            Self::Zh => "已调整顺序",
            Self::En => "Step order updated",
        }
    }

    pub const fn toast_reordered_in_step(self) -> &'static str {
        match self {
            Self::Zh => "已调整组内先后",
            Self::En => "Order within step updated",
        }
    }

    pub const fn toast_merged_into_step(self) -> &'static str {
        match self {
            Self::Zh => "已合进这一组，播放时同时出现",
            Self::En => "Merged into step — reveals together",
        }
    }

    pub fn toast_added_revisit(self, step_num: usize) -> String {
        match self {
            Self::Zh => format!("已添加到第 {step_num} 步（再次聚焦）"),
            Self::En => format!("Added revisit at step {step_num}"),
        }
    }

    pub const fn toast_inserted_revisit(self) -> &'static str {
        match self {
            Self::Zh => "已插入再次聚焦步骤，可拖拽调整位置",
            Self::En => "Revisit step added — drag to place",
        }
    }

    pub const fn toast_removed_revisit(self) -> &'static str {
        match self {
            Self::Zh => "已移除该回看步骤",
            Self::En => "Removed revisit step",
        }
    }

    pub const fn toast_revisit_pick_earlier_only(self) -> &'static str {
        match self {
            Self::Zh => "请选择当前步之前出现过的卡片",
            Self::En => "Pick a card that appeared earlier",
        }
    }

    pub fn order_pick_revisit_banner(self, step_num: usize) -> String {
        match self {
            Self::Zh => format!("点击前面卡片或步骤，在第 {step_num} 步后回看"),
            Self::En => format!("Click an earlier card or step to revisit after step {step_num}"),
        }
    }

    pub const fn order_pick_revisit_cursor(self) -> &'static str {
        match self {
            Self::Zh => "点选要回看的卡片",
            Self::En => "Pick card to revisit",
        }
    }

    pub fn order_pick_revisit_cursor_target(self, name: &str) -> String {
        match self {
            Self::Zh => format!("回看：{name}"),
            Self::En => format!("Revisit: {name}"),
        }
    }

    pub const fn order_pick_revisit_cancel(self) -> &'static str {
        match self {
            Self::Zh => "取消",
            Self::En => "Cancel",
        }
    }

    pub const fn toast_two_nodes_already_connected(self) -> &'static str {
        match self {
            Self::Zh => "这两个节点之间已有连线",
            Self::En => "These two cards are already connected",
        }
    }

    pub const fn toast_reverse_edge_exists(self) -> &'static str {
        match self {
            Self::Zh => "反方向连线已存在",
            Self::En => "Reverse connection already exists",
        }
    }

    pub const fn toast_unlocked(self) -> &'static str {
        match self {
            Self::Zh => "已解除锁定",
            Self::En => "Group unlocked",
        }
    }

    pub const fn toast_locked(self) -> &'static str {
        match self {
            Self::Zh => "已锁定，拖动时将联动移动",
            Self::En => "Locked — items now move together",
        }
    }

    // --- Inline Editor Placeholders ---

    pub const fn placeholder_image_caption(self) -> &'static str {
        match self {
            Self::Zh => "# 图片说明（支持 Markdown）",
            Self::En => "# Image caption (Markdown supported)",
        }
    }

    pub const fn placeholder_sticky(self) -> &'static str {
        match self {
            Self::Zh => "写点什么…（支持 Markdown）",
            Self::En => "Jot something down… (Markdown supported)",
        }
    }

    pub const fn placeholder_text_card(self) -> &'static str {
        match self {
            Self::Zh => "# 输入标题，支持 > 标签、- / 1. 列表、**加粗**",
            Self::En => "# Heading — supports > kicker, lists, **bold**",
        }
    }

    pub const fn placeholder_code_title(self) -> &'static str {
        match self {
            Self::Zh => "标题",
            Self::En => "Title",
        }
    }

    pub const fn placeholder_code_file(self) -> &'static str {
        match self {
            Self::Zh => "文件名",
            Self::En => "Filename",
        }
    }

    pub const fn placeholder_code_body(self) -> &'static str {
        match self {
            Self::Zh => "输入代码…",
            Self::En => "Write code…",
        }
    }

    pub const fn placeholder_free_label(self) -> &'static str {
        match self {
            Self::Zh => "纯文字",
            Self::En => "Label",
        }
    }

    pub const fn placeholder_frame_title(self) -> &'static str {
        match self {
            Self::Zh => "分组名称",
            Self::En => "Group title",
        }
    }

    pub const fn placeholder_edge_label(self) -> &'static str {
        match self {
            Self::Zh => "输入标签…",
            Self::En => "Add label…",
        }
    }

    pub const fn inline_image_placeholder(self) -> &'static str {
        match self {
            Self::Zh => "图片",
            Self::En => "Image",
        }
    }

    pub const fn inline_label_fallback(self) -> &'static str {
        match self {
            Self::Zh => "自由标签",
            Self::En => "Label",
        }
    }

    pub const fn inline_frame_fallback(self) -> &'static str {
        match self {
            Self::Zh => "分组标题",
            Self::En => "Frame Title",
        }
    }

    pub const fn inline_edge_fallback(self) -> &'static str {
        match self {
            Self::Zh => "连线说明",
            Self::En => "Edge Label",
        }
    }

    // --- Context Menus & Edit Chrome (`canvas.rs`, `edit_chrome.rs`) ---

    pub const fn ctx_new_and_connect(self) -> &'static str {
        match self {
            Self::Zh => "新建并连上",
            Self::En => "New & Connect",
        }
    }

    pub const fn ctx_new_header(self) -> &'static str {
        match self {
            Self::Zh => "新建",
            Self::En => "New",
        }
    }

    pub const fn card_text_short(self) -> &'static str {
        match self {
            Self::Zh => "文本卡",
            Self::En => "Text Card",
        }
    }

    pub const fn card_image_short(self) -> &'static str {
        match self {
            Self::Zh => "图片",
            Self::En => "Image",
        }
    }

    pub const fn card_code_short(self) -> &'static str {
        match self {
            Self::Zh => "代码",
            Self::En => "Code",
        }
    }

    pub const fn card_sticky_short(self) -> &'static str {
        match self {
            Self::Zh => "便签",
            Self::En => "Sticky Note",
        }
    }

    pub const fn free_label_short(self) -> &'static str {
        match self {
            Self::Zh => "纯文字",
            Self::En => "Text Label",
        }
    }

    pub const fn free_frame_short(self) -> &'static str {
        match self {
            Self::Zh => "分组框",
            Self::En => "Frame",
        }
    }

    pub const fn free_shape_short(self) -> &'static str {
        match self {
            Self::Zh => "形状",
            Self::En => "Shape",
        }
    }

    pub const fn ctx_edit_label(self) -> &'static str {
        match self {
            Self::Zh => "修改标签",
            Self::En => "Edit Label",
        }
    }

    pub const fn ctx_add_label(self) -> &'static str {
        match self {
            Self::Zh => "添加标签",
            Self::En => "Add Label",
        }
    }

    pub const fn ctx_reverse_edge(self) -> &'static str {
        match self {
            Self::Zh => "反转方向",
            Self::En => "Reverse Direction",
        }
    }

    pub const fn ctx_delete_edge(self) -> &'static str {
        match self {
            Self::Zh => "删除连线",
            Self::En => "Delete Connection",
        }
    }

    pub const fn ctx_edit_text(self) -> &'static str {
        match self {
            Self::Zh => "编辑文字",
            Self::En => "Edit Text",
        }
    }

    pub const fn ctx_play_from_here(self) -> &'static str {
        match self {
            Self::Zh => "从这里开始播放",
            Self::En => "Play from Here",
        }
    }

    pub const fn ctx_split_step(self) -> &'static str {
        match self {
            Self::Zh => "单独成为一步",
            Self::En => "Split into Own Step",
        }
    }

    pub const fn ctx_add_revisit(self) -> &'static str {
        match self {
            Self::Zh => "再次聚焦（加到末尾）",
            Self::En => "Add Revisit Step",
        }
    }

    pub const fn ctx_connect_in_order(self) -> &'static str {
        match self {
            Self::Zh => "按选择顺序连线",
            Self::En => "Connect in Order",
        }
    }

    pub const fn ctx_combine_step(self) -> &'static str {
        match self {
            Self::Zh => "合成一步",
            Self::En => "Combine into One Step",
        }
    }

    pub const fn empty_canvas_hint(self) -> &'static str {
        match self {
            Self::Zh => "双击任意位置，新建一张卡片",
            Self::En => "Double-click anywhere to add a card",
        }
    }

    // --- Floating Toolbar (`edit_chrome.rs`) ---

    pub const fn tb_line_numbers(self) -> &'static str {
        match self {
            Self::Zh => "行号",
            Self::En => "Lines",
        }
    }

    pub const fn tb_connect_l(self) -> &'static str {
        match self {
            Self::Zh => "连线 L",
            Self::En => "Link L",
        }
    }

    pub const fn tb_group_g(self) -> &'static str {
        match self {
            Self::Zh => "合步 G",
            Self::En => "Step G",
        }
    }

    pub const fn side_auto(self) -> &'static str {
        match self {
            Self::Zh => "自动",
            Self::En => "Auto",
        }
    }

    pub const fn side_top(self) -> &'static str {
        match self {
            Self::Zh => "上",
            Self::En => "T",
        }
    }

    pub const fn side_right(self) -> &'static str {
        match self {
            Self::Zh => "右",
            Self::En => "R",
        }
    }

    pub const fn side_bottom(self) -> &'static str {
        match self {
            Self::Zh => "下",
            Self::En => "B",
        }
    }

    pub const fn side_left(self) -> &'static str {
        match self {
            Self::Zh => "左",
            Self::En => "L",
        }
    }

    pub const fn tb_edge_from(self) -> &'static str {
        match self {
            Self::Zh => "起",
            Self::En => "From",
        }
    }

    pub const fn tb_edge_to(self) -> &'static str {
        match self {
            Self::Zh => "终",
            Self::En => "To",
        }
    }

    pub const fn tb_edit_label(self) -> &'static str {
        match self {
            Self::Zh => "改标签",
            Self::En => "Edit Label",
        }
    }

    pub const fn tb_add_label(self) -> &'static str {
        match self {
            Self::Zh => "加标签",
            Self::En => "Label",
        }
    }

    pub const fn tb_reverse(self) -> &'static str {
        match self {
            Self::Zh => "反转",
            Self::En => "Flip",
        }
    }

    // --- Play Order Panel (`order_panel.rs`) ---

    pub const fn order_panel_title(self) -> &'static str {
        match self {
            Self::Zh => "播放顺序",
            Self::En => "Play Order",
        }
    }

    pub fn order_steps_badge(self, count: usize) -> String {
        match self {
            Self::Zh => format!("{count} 步"),
            Self::En => {
                if count == 1 {
                    "1 step".to_string()
                } else {
                    format!("{count} steps")
                }
            }
        }
    }

    pub const fn order_panel_empty(self) -> &'static str {
        match self {
            Self::Zh => "放下第一个节点后，这里会按播放顺序列出来",
            Self::En => "Add your first card to arrange playback steps here",
        }
    }

    pub const fn order_node_fallback_text(self) -> &'static str {
        match self {
            Self::Zh => "文本卡片",
            Self::En => "Text Card",
        }
    }

    pub const fn order_node_fallback_image(self) -> &'static str {
        match self {
            Self::Zh => "图片",
            Self::En => "Image",
        }
    }

    pub const fn order_node_fallback_code(self) -> &'static str {
        match self {
            Self::Zh => "代码块",
            Self::En => "Code Block",
        }
    }

    pub const fn order_node_fallback_sticky(self) -> &'static str {
        match self {
            Self::Zh => "便签",
            Self::En => "Sticky Note",
        }
    }

    pub fn order_drag_step_label(self, step_num: usize, card_count: usize) -> String {
        match self {
            Self::Zh => format!("第 {step_num} 步（{card_count} 张卡片）"),
            Self::En => {
                if card_count == 1 {
                    format!("Step {step_num} (1 card)")
                } else {
                    format!("Step {step_num} ({card_count} cards)")
                }
            }
        }
    }

    pub const fn order_add_chapter(self) -> &'static str {
        match self {
            Self::Zh => "+ 章节",
            Self::En => "+ Chapter",
        }
    }

    pub const fn order_default_chapter_title(self) -> &'static str {
        match self {
            Self::Zh => "新章节",
            Self::En => "New Chapter",
        }
    }

    pub const fn order_chapter_placeholder(self) -> &'static str {
        match self {
            Self::Zh => "输入章节名…",
            Self::En => "Chapter name…",
        }
    }

    pub const fn order_step_name_placeholder(self) -> &'static str {
        match self {
            Self::Zh => "自定义步骤名…",
            Self::En => "Custom step name…",
        }
    }

    pub const fn order_show_progress_label(self) -> &'static str {
        match self {
            Self::Zh => "顶部章节进度",
            Self::En => "Top chapter progress",
        }
    }

    pub const fn order_show_progress_hint(self) -> &'static str {
        match self {
            Self::Zh => "添加章节后生效",
            Self::En => "Add a chapter to display",
        }
    }

    pub const fn html_hud_toggle_progress_title(self) -> &'static str {
        match self {
            Self::Zh => "显示 / 隐藏顶部章节进度",
            Self::En => "Show / Hide Chapter Progress",
        }
    }

    pub fn order_drag_chapter_label(self, title: &str, step_count: usize) -> String {
        let name = if title.trim().is_empty() {
            self.order_default_chapter_title()
        } else {
            title.trim()
        };
        match self {
            Self::Zh => format!("{name}（{step_count} 步）"),
            Self::En => {
                if step_count == 1 {
                    format!("{name} (1 step)")
                } else {
                    format!("{name} ({step_count} steps)")
                }
            }
        }
    }

    // --- Signature Platforms (`settings.rs`) ---

    pub const fn platform_youtube(self) -> &'static str {
        "YouTube"
    }

    pub const fn platform_x(self) -> &'static str {
        "𝕏"
    }

    pub const fn platform_bilibili(self) -> &'static str {
        match self {
            Self::Zh => "B 站",
            Self::En => "Bilibili",
        }
    }

    pub const fn platform_douyin(self) -> &'static str {
        match self {
            Self::Zh => "抖音",
            Self::En => "Douyin",
        }
    }

    pub const fn platform_xiaohongshu(self) -> &'static str {
        match self {
            Self::Zh => "小红书",
            Self::En => "RedNote",
        }
    }

    pub const fn platform_website(self) -> &'static str {
        match self {
            Self::Zh => "网站",
            Self::En => "Website",
        }
    }

    pub const fn platform_email(self) -> &'static str {
        match self {
            Self::Zh => "邮箱",
            Self::En => "Email",
        }
    }

    pub const fn platform_text_only(self) -> &'static str {
        match self {
            Self::Zh => "仅文字",
            Self::En => "Text Only",
        }
    }

    pub const fn platform_custom(self) -> &'static str {
        match self {
            Self::Zh => "自定义",
            Self::En => "Custom",
        }
    }

    // --- Exported Offline HTML (`export_html.rs`) ---

    pub const fn html_default_title(self) -> &'static str {
        match self {
            Self::Zh => "Telluma 演示",
            Self::En => "Telluma Presentation",
        }
    }

    pub const fn html_empty_hint(self) -> &'static str {
        match self {
            Self::Zh => "当前画布暂无可播放卡片",
            Self::En => "No playable cards on this board",
        }
    }

    pub const fn html_hud_prev_title(self) -> &'static str {
        match self {
            Self::Zh => "上一步 (← / PageUp)",
            Self::En => "Previous step (← / PageUp)",
        }
    }

    pub const fn html_hud_next_title(self) -> &'static str {
        match self {
            Self::Zh => "下一步 (→ / 空格 / PageDown)",
            Self::En => "Next step (→ / Space / PageDown)",
        }
    }

    pub const fn html_hud_overview_title(self) -> &'static str {
        match self {
            Self::Zh => "全景预览 (短按 F 看已揭示 · 长按 F 看全部)",
            Self::En => "Overview (Tap F for revealed · Hold F for all)",
        }
    }

    pub const fn html_hud_fullscreen_title(self) -> &'static str {
        match self {
            Self::Zh => "进入 / 退出全屏",
            Self::En => "Toggle Full Screen",
        }
    }

    pub const fn html_hud_theme_title(self) -> &'static str {
        match self {
            Self::Zh => "切换浅色 / 深色模式",
            Self::En => "Toggle Light / Dark Mode",
        }
    }

    // --- Storage / Rename / Icon Import Errors (`storage.rs`) ---

    pub const fn err_name_empty(self) -> &'static str {
        match self {
            Self::Zh => "名称不能为空",
            Self::En => "Name cannot be empty",
        }
    }

    pub const fn err_name_invalid_chars(self) -> &'static str {
        match self {
            Self::Zh => "文件名不能包含 / \\ : 等特殊字符",
            Self::En => "Name cannot contain special characters like / \\ :",
        }
    }

    pub const fn err_name_exists(self) -> &'static str {
        match self {
            Self::Zh => "当前目录已存在同名画布",
            Self::En => "A board with this name already exists in this folder",
        }
    }

    pub fn err_rename_failed(self, err: &str) -> String {
        match self {
            Self::Zh => format!("重命名失败：{err}"),
            Self::En => format!("Rename failed: {err}"),
        }
    }

    pub const fn err_icon_unsupported_format(self) -> &'static str {
        match self {
            Self::Zh => "请选择常见图片格式（PNG / JPG / WebP / SVG 等）",
            Self::En => "Please choose a supported image format (PNG, JPG, WebP, or SVG)",
        }
    }

    pub const fn err_icon_empty(self) -> &'static str {
        match self {
            Self::Zh => "图标文件为空",
            Self::En => "Icon file is empty",
        }
    }

    pub fn err_icon_read_failed(self, err: &str) -> String {
        match self {
            Self::Zh => format!("读取图标文件失败：{err}"),
            Self::En => format!("Failed to read icon file: {err}"),
        }
    }

    pub fn err_icon_save_failed(self, err: &str) -> String {
        match self {
            Self::Zh => format!("保存图标文件失败：{err}"),
            Self::En => format!("Failed to save icon file: {err}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_locale_tag_handles_chinese_and_non_chinese() {
        assert_eq!(Lang::parse_locale_tag("zh"), Lang::Zh);
        assert_eq!(Lang::parse_locale_tag("zh-Hans-CN"), Lang::Zh);
        assert_eq!(Lang::parse_locale_tag("zh-Hant-TW"), Lang::Zh);
        assert_eq!(Lang::parse_locale_tag("zh_CN.UTF-8"), Lang::Zh);
        assert_eq!(Lang::parse_locale_tag("ZH-HK"), Lang::Zh);

        assert_eq!(Lang::parse_locale_tag("en"), Lang::En);
        assert_eq!(Lang::parse_locale_tag("en-US"), Lang::En);
        assert_eq!(Lang::parse_locale_tag("en_GB.UTF-8"), Lang::En);
        assert_eq!(Lang::parse_locale_tag("ja-JP"), Lang::En);
        assert_eq!(Lang::parse_locale_tag(""), Lang::En);
    }

    #[test]
    fn resolve_preference_respects_override_and_system() {
        assert_eq!(Lang::resolve(LanguagePreference::System, Lang::Zh), Lang::Zh);
        assert_eq!(Lang::resolve(LanguagePreference::System, Lang::En), Lang::En);
        assert_eq!(Lang::resolve(LanguagePreference::Zh, Lang::En), Lang::Zh);
        assert_eq!(Lang::resolve(LanguagePreference::En, Lang::Zh), Lang::En);
    }

    #[test]
    fn relative_time_pluralizes_english_and_preserves_chinese() {
        assert_eq!(Lang::Zh.relative_time(2990, 3000), "刚刚");
        assert_eq!(Lang::Zh.relative_time(2700, 3000), "5 分钟前");
        assert_eq!(Lang::Zh.relative_time(1000, 9000), "2 小时前");
        assert_eq!(Lang::Zh.relative_time(0, 100_000), "昨天");
        assert_eq!(Lang::Zh.relative_time(0, 300_000), "3 天前");

        assert_eq!(Lang::En.relative_time(2990, 3000), "Just now");
        assert_eq!(Lang::En.relative_time(2930, 3000), "1 min ago");
        assert_eq!(Lang::En.relative_time(2700, 3000), "5 mins ago");
        assert_eq!(Lang::En.relative_time(1000, 5000), "1 hr ago");
        assert_eq!(Lang::En.relative_time(1000, 9000), "2 hrs ago");
        assert_eq!(Lang::En.relative_time(0, 100_000), "Yesterday");
        assert_eq!(Lang::En.relative_time(0, 300_000), "3 days ago");
    }

    #[test]
    fn english_pluralization_for_steps_cards_and_counts() {
        assert_eq!(Lang::En.order_steps_badge(1), "1 step");
        assert_eq!(Lang::En.order_steps_badge(4), "4 steps");
        assert_eq!(Lang::En.order_drag_step_label(2, 1), "Step 2 (1 card)");
        assert_eq!(Lang::En.order_drag_step_label(2, 3), "Step 2 (3 cards)");
        assert_eq!(Lang::En.welcome_recent_meta("Just now", 1), "Just now · 1 step");
        assert_eq!(Lang::En.welcome_recent_meta("Yesterday", 6), "Yesterday · 6 steps");
        assert_eq!(Lang::En.toast_imported_images(1), "Image imported");
        assert_eq!(Lang::En.toast_imported_images(3), "Imported 3 images");
        assert_eq!(Lang::En.toast_connected_edges(1), "Connected 1 link");
        assert_eq!(Lang::En.toast_connected_edges(2), "Connected 2 links in order");
    }
}
