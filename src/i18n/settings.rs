//! Localized strings for the Settings window (General, Signature, Playback, and Agent tabs).

use super::Lang;

impl Lang {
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
            Self::Zh => "新画布默认使用米黄模板；画布建好后可随时在右上角一键切换 3 套同构风格模板。",
            Self::En => "New boards start with Warm Paper; switch among all 3 themes anytime from the top-right palette.",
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

    // --- Software Updates (inside General tab) ---

    pub const fn update_section_title(self) -> &'static str {
        match self {
            Self::Zh => "软件更新",
            Self::En => "Software Updates",
        }
    }

    pub const fn update_access_key_label(self) -> &'static str {
        match self {
            Self::Zh => "访问码",
            Self::En => "Access Key",
        }
    }

    pub const fn update_access_key_placeholder(self) -> &'static str {
        match self {
            Self::Zh => "输入访问码或授权码（受限阶段必填）",
            Self::En => "Enter your access or license key",
        }
    }

    pub const fn update_access_key_desc(self) -> &'static str {
        match self {
            Self::Zh => "仅保存在本机，用于从 telluma.app 获取签名更新包，不会写入画布文件。",
            Self::En => "Stored locally only to authenticate signed updates from telluma.app. Never saved into boards.",
        }
    }

    pub const fn update_auto_check_title(self) -> &'static str {
        match self {
            Self::Zh => "自动更新",
            Self::En => "Automatic updates",
        }
    }

    pub const fn update_auto_check_desc(self) -> &'static str {
        match self {
            Self::Zh => "在后台静默检查并准备好新版本，重启或下次退出时生效，绝不打断编辑与录屏。",
            Self::En => "Silently checks and stages updates in the background, applying on restart or next quit without interrupting your work.",
        }
    }

    pub const fn update_btn_check(self) -> &'static str {
        match self {
            Self::Zh => "检查更新",
            Self::En => "Check for Updates",
        }
    }

    pub const fn update_btn_checking(self) -> &'static str {
        match self {
            Self::Zh => "正在检查…",
            Self::En => "Checking…",
        }
    }

    pub const fn update_btn_retry(self) -> &'static str {
        match self {
            Self::Zh => "重试",
            Self::En => "Retry",
        }
    }

    pub const fn update_btn_portal(self) -> &'static str {
        match self {
            Self::Zh => "官网下载页 ↗",
            Self::En => "Download Page ↗",
        }
    }

    pub const fn update_btn_changelog(self) -> &'static str {
        match self {
            Self::Zh => "更新日志",
            Self::En => "What's New",
        }
    }

    pub const fn changelog_window_title(self) -> &'static str {
        match self {
            Self::Zh => "更新日志",
            Self::En => "What's New",
        }
    }

    pub fn changelog_updated_title(self, version: &str) -> String {
        match self {
            Self::Zh => format!("Telluma 已更新至 v{version}"),
            Self::En => format!("Telluma Updated to v{version}"),
        }
    }

    pub const fn changelog_updated_subtitle(self) -> &'static str {
        match self {
            Self::Zh => "以下是本次更新带来的新变化",
            Self::En => "Here's what changed in the latest update",
        }
    }

    pub const fn changelog_badge_new(self) -> &'static str {
        match self {
            Self::Zh => "新",
            Self::En => "NEW",
        }
    }

    pub const fn changelog_badge_current(self) -> &'static str {
        match self {
            Self::Zh => "当前版本",
            Self::En => "Current",
        }
    }

    pub const fn changelog_web_link(self) -> &'static str {
        match self {
            Self::Zh => "官网更新日志 ↗",
            Self::En => "Full Changelog ↗",
        }
    }

    pub const fn changelog_btn_done(self) -> &'static str {
        match self {
            Self::Zh => "知道了",
            Self::En => "Got It",
        }
    }

    pub fn update_btn_download(self, size_mb: f64) -> String {
        match self {
            Self::Zh => format!("下载更新（{size_mb:.1} MB）"),
            Self::En => format!("Download Update ({size_mb:.1} MB)"),
        }
    }

    pub const fn update_btn_restart(self) -> &'static str {
        match self {
            Self::Zh => "重启并更新",
            Self::En => "Restart & Update",
        }
    }

    pub const fn update_btn_installing(self) -> &'static str {
        match self {
            Self::Zh => "正在准备重启…",
            Self::En => "Preparing Restart…",
        }
    }

    pub fn update_status_up_to_date(self, version: &str) -> String {
        match self {
            Self::Zh => format!("已是最新版本（v{version}）"),
            Self::En => format!("Telluma is up to date (v{version})"),
        }
    }

    pub fn update_status_available(self, version: &str) -> String {
        match self {
            Self::Zh => format!("发现新版本 v{version}"),
            Self::En => format!("Telluma v{version} is available"),
        }
    }

    pub fn update_status_downloading(self, version: &str, pct: u32, done_mb: f64, total_mb: f64) -> String {
        match self {
            Self::Zh => format!("正在下载 v{version} · {pct}%（{done_mb:.1} / {total_mb:.1} MB）"),
            Self::En => format!("Downloading v{version} · {pct}% ({done_mb:.1} / {total_mb:.1} MB)"),
        }
    }

    pub fn update_status_ready(self, version: &str) -> String {
        match self {
            Self::Zh => format!("v{version} 已校验并准备就绪，重启后生效"),
            Self::En => format!("v{version} verified and ready to install on restart"),
        }
    }

    pub const fn update_err_read_only_volume(self) -> &'static str {
        match self {
            Self::Zh => "当前正从只读磁盘映像（DMG）运行。请先将 Telluma 拖入「应用程序」文件夹后再应用自动更新。",
            Self::En => "Telluma is running from a read-only disk image. Move Telluma.app into Applications to enable automatic updates.",
        }
    }

    pub const fn update_err_not_writable(self) -> &'static str {
        match self {
            Self::Zh => "当前应用目录无写入权限，无法原地替换。请前往官网下载页手动下载安装新版。",
            Self::En => "The current application folder is not writable. Please install the update manually from telluma.app/download.",
        }
    }

    pub const fn update_err_dev_build(self) -> &'static str {
        match self {
            Self::Zh => "开发态构建已验证并解压更新包，但不执行原地覆盖（仅打包后的 Telluma.app 支持重启替换）。",
            Self::En => "Update verified and staged! In-place swap is skipped for cargo dev builds (only packaged Telluma.app bundles self-replace).",
        }
    }

    // --- Support & Feedback (inside General tab) ---

    pub const fn support_section_title(self) -> &'static str {
        match self {
            Self::Zh => "支持与反馈",
            Self::En => "Support & Feedback",
        }
    }

    pub const fn support_section_desc(self) -> &'static str {
        match self {
            Self::Zh => "遇到问题、崩溃或有功能建议？欢迎直接发邮件，我会亲自查看并回复。",
            Self::En => "Found a bug or have a workflow suggestion? Email me directly — I read and reply to every message.",
        }
    }

    pub const fn support_btn_email(self) -> &'static str {
        match self {
            Self::Zh => "发送邮件 ↗",
            Self::En => "Email Support ↗",
        }
    }

    pub const fn support_btn_copy(self) -> &'static str {
        match self {
            Self::Zh => "复制邮箱",
            Self::En => "Copy Email",
        }
    }

    pub const fn support_btn_copied(self) -> &'static str {
        match self {
            Self::Zh => "已复制",
            Self::En => "Copied",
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

    pub const fn play_auto_presenter_title(self) -> &'static str {
        match self {
            Self::Zh => "画布有讲稿时，进入播放自动打开演讲者视图",
            Self::En => "Auto-open Presenter View on play when notes exist",
        }
    }

    pub const fn play_auto_presenter_desc(self) -> &'static str {
        match self {
            Self::Zh => "默认关闭。播放时也可随时按 P（或点底部控制条图标）呼出；单屏默认紧凑提词条，多屏自动在副屏打开完整视图。",
            Self::En => "Off by default. Press P (or click the playback bar icon) anytime — opens as a slim prompter on one screen or full console on a secondary display.",
        }
    }

    pub const fn play_sc_presenter_label(self) -> &'static str {
        match self {
            Self::Zh => "打开 / 关闭演讲者视图",
            Self::En => "Toggle Presenter View",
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
            Self::Zh => "底层基于标准 stdio MCP 协议，支持全局或按项目接入 Antigravity、Codex 及任意外部 Agent Harness；创作 Skill 经由 skills.sh 独立分发。",
            Self::En => "Built on standard stdio MCP — connect globally or per-project with Antigravity, Codex, or any AI harness; authoring Skills are distributed independently via skills.sh.",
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

    pub const fn agent_ag_plugin_title(self) -> &'static str {
        match self {
            Self::Zh => "项目级 MCP 插件",
            Self::En => "Project MCP Plugin",
        }
    }

    pub const fn agent_ag_plugin_desc(self) -> &'static str {
        match self {
            Self::Zh => "安装到 <项目>/.agents/plugins/telluma/（仅包含 MCP 配置，不污染全局环境）。",
            Self::En => "Installs MCP config into <project>/.agents/plugins/telluma/ — scoped cleanly to this project.",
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

    pub const fn agent_generic_global_title(self) -> &'static str {
        match self {
            Self::Zh => "适配 DeepSeek Harness / Claude Code / Cursor / 任意新框架",
            Self::En => "Works with Claude Code, Cursor, DeepSeek Harness & more",
        }
    }

    pub const fn agent_generic_global_desc(self) -> &'static str {
        match self {
            Self::Zh => "各客户端全局 MCP 格式各异（如 DeepSeek Harness 的 cordis.patch.yml / Settings › MCP、Claude Code 等）：复制极简指令让 Agent 自动配好 MCP 与 Skill，或复制下方「启动命令」手动填入。",
            Self::En => "Global MCP formats vary by client (DeepSeek Harness cordis.patch.yml / Settings › MCP, Claude Code, Cursor): copy the prompt to auto-configure MCP & Skill, or use the Command below.",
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
            Self::Zh => "合并写入 <项目>/.mcp.json（Claude Code / Cursor 等原生支持；DeepSeek Harness 请在「全局」中配置 MCP）。",
            Self::En => "Merges into <project>/.mcp.json (Claude Code, Cursor, etc.; for DeepSeek Harness, configure MCP under Global).",
        }
    }

    pub fn agent_wrote_path(self, path: &str) -> String {
        match self {
            Self::Zh => format!("已写入 {path}。"),
            Self::En => format!("Wrote {path}."),
        }
    }

    pub const fn agent_skill_card_title(self) -> &'static str {
        match self {
            Self::Zh => "Telluma 创作 Skill",
            Self::En => "Telluma Authoring Skill",
        }
    }

    pub const fn agent_skill_card_desc(self) -> &'static str {
        match self {
            Self::Zh => "独立开源分发，与客户端更新解耦。运行下方命令即可自动安装到 DeepSeek Harness、Codex、Claude Code、Cursor、Antigravity 等客户端。",
            Self::En => "Distributed independently via skills.sh so styles & workflows update anytime. Run below to install into DeepSeek Harness, Codex, Claude Code, Cursor, Antigravity & more.",
        }
    }

    pub const fn agent_btn_copy_skill_cmd(self) -> &'static str {
        match self {
            Self::Zh => "复制命令",
            Self::En => "Copy Command",
        }
    }

    pub const fn agent_btn_open_skills_sh(self) -> &'static str {
        match self {
            Self::Zh => "skills.sh ↗",
            Self::En => "skills.sh ↗",
        }
    }

    pub const fn agent_copied_skill_cmd(self) -> &'static str {
        match self {
            Self::Zh => "已复制 Skill 安装命令，粘贴到终端或发给 Agent 执行即可安装。",
            Self::En => "Copied Skill install command. Run it in your terminal or send it to your agent.",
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
            Self::Zh => "二维画布布局：story_map（8 方位自由漫游）· chapter_map（二维章节地图）· radial（360° 放射）· 支持 7 种 step_layouts 单步构图（兼顾线性流与手动坐标）",
            Self::En => "2D canvas layouts: story_map (8-dir roam) · chapter_map (2D chapters) · radial (360° hub) · 7 step_layouts shot recipes (plus linear flow & manual)",
        }
    }

    pub const fn agent_tool_desc_list_templates(self) -> &'static str {
        match self {
            Self::Zh => "动态查询 3 套模板、卡片/小组件、配色、二维布局与构图配方",
            Self::En => "Query live templates, cards/widgets, colors, 2D layouts & shot recipes",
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
            Self::Zh => "声明式生成 .telluma 画布，支持二维布局、单步构图与讲稿",
            Self::En => "Create a .telluma board with 2D layout, shot recipes & notes",
        }
    }

    pub const fn agent_tool_desc_inspect_board(self) -> &'static str {
        match self {
            Self::Zh => "读取画布结构、卡片实测高度 h 与完整文案内容",
            Self::En => "Read board structure, measured card heights, and full content",
        }
    }

    pub const fn agent_tool_desc_edit_board(self) -> &'static str {
        match self {
            Self::Zh => "批量增删改卡片、连线、分组、步序与讲稿，支持热切换模板",
            Self::En => "Batch edit cards, edges, groups, steps, notes, or switch template",
        }
    }

    pub const fn agent_tool_desc_relayout_board(self) -> &'static str {
        match self {
            Self::Zh => "一键重排为二维漫游、章节地图等布局，支持单步构图指令",
            Self::En => "Reflow into story map, chapter map, or radial with shot recipes",
        }
    }

    pub const fn agent_tool_desc_render_preview(self) -> &'static str {
        match self {
            Self::Zh => "离屏渲染全图或指定步骤的真实高清 PNG 预览（浅/深双色）",
            Self::En => "Render offscreen PNG previews of overview or 16:9 steps (light/dark)",
        }
    }

    pub const fn agent_tool_desc_export_html(self) -> &'static str {
        match self {
            Self::Zh => "导出离线可播放的单文件 HTML（支持双屏演讲者讲稿与深浅主题）",
            Self::En => "Export a standalone offline HTML deck with theme & presenter notes",
        }
    }

    pub const fn agent_tool_desc_open_in_telluma(self) -> &'static str {
        match self {
            Self::Zh => "在桌面 Telluma 中打开或无损热重载画布，支持单步撤销",
            Self::En => "Open or live hot-reload the board in Telluma (single-step undo)",
        }
    }

}
