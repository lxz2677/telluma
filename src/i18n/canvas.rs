//! Localized strings for Canvas UI, order panel, overlays, modals, menus, toasts, and HTML export.

use super::Lang;

impl Lang {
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

    pub const fn sc_copy_duplicate(self) -> &'static str {
        match self {
            Self::Zh => "复制 / 复刻（或 ⌥ 拖出副本）",
            Self::En => "Copy / Duplicate (or ⌥ Drag)",
        }
    }

    pub const fn sc_copy_duplicate_keys(self) -> &'static str {
        match self {
            Self::Zh => "⌘C / ⌘D / ⌥拖",
            Self::En => "⌘C / ⌘D / ⌥Drag",
        }
    }

    pub const fn sc_smart_paste(self) -> &'static str {
        match self {
            Self::Zh => "智能粘贴（图片 / 视频 / 代码 / 文本）",
            Self::En => "Smart paste (image / video / code / text)",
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

    pub const fn sc_marquee_select(self) -> &'static str {
        match self {
            Self::Zh => "叠加框选元素",
            Self::En => "Additive marquee select",
        }
    }

    pub const fn sc_marquee_select_keys(self) -> &'static str {
        match self {
            Self::Zh => "Shift + 拖空白",
            Self::En => "Shift + Drag",
        }
    }

    pub const fn sc_search_board(self) -> &'static str {
        match self {
            Self::Zh => "画布内搜索",
            Self::En => "Find on canvas",
        }
    }

    pub const fn search_placeholder(self) -> &'static str {
        match self {
            Self::Zh => "搜索画布内容…",
            Self::En => "Search board…",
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

    pub const fn sc_play_zoom_reset(self) -> &'static str {
        match self {
            Self::Zh => "自由缩放 / 视角归位",
            Self::En => "Zoom / reset view",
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

    pub const fn sc_toggle_notes(self) -> &'static str {
        match self {
            Self::Zh => "显示 / 隐藏演讲讲稿栏",
            Self::En => "Show / hide Speaker Notes",
        }
    }

    pub const fn notes_bar_title(self) -> &'static str {
        match self {
            Self::Zh => "演讲讲稿",
            Self::En => "Speaker Notes",
        }
    }

    pub const fn notes_bar_placeholder(self) -> &'static str {
        match self {
            Self::Zh => "写下这一步的口播提示或讲稿（播放时仅在演讲者视图可见）…",
            Self::En => "Write speaker notes for this step (visible only in presenter view)…",
        }
    }

    pub const fn toast_notes_need_step(self) -> &'static str {
        match self {
            Self::Zh => "请先添加卡片再编写讲稿",
            Self::En => "Add a card first to write speaker notes",
        }
    }

    pub fn notes_step_fallback(self, step_num: usize) -> String {
        match self {
            Self::Zh => format!("第 {step_num} 步"),
            Self::En => format!("Step {step_num}"),
        }
    }

    pub fn notes_length_label(self, text: &str) -> String {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return String::new();
        }
        match self {
            Self::Zh => {
                let chars = trimmed.chars().filter(|c| !c.is_whitespace()).count();
                format!("{chars} 字")
            }
            Self::En => {
                let words = trimmed.split_whitespace().count();
                if words == 1 {
                    "1 word".to_string()
                } else {
                    format!("{words} words")
                }
            }
        }
    }

    pub const fn sc_max_16_9(self) -> &'static str {
        match self {
            Self::Zh => "调整窗口为最大 16:9",
            Self::En => "Fit window to max 16:9",
        }
    }

    pub const fn sc_max_9_16(self) -> &'static str {
        match self {
            Self::Zh => "调整窗口为最大 9:16",
            Self::En => "Fit window to max 9:16",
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

    pub const fn toast_reloaded_external(self) -> &'static str {
        match self {
            Self::Zh => "已同步磁盘最新修改（可 ⌘Z 撤销）",
            Self::En => "Reloaded external changes (⌘Z to undo)",
        }
    }

    pub const fn toast_external_conflict(self) -> &'static str {
        match self {
            Self::Zh => "磁盘文件已被外部修改，已暂停自动保存（按 ⌘S 覆盖）",
            Self::En => "File changed on disk; autosave paused (⌘S to overwrite)",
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

    pub const fn toast_copied(self) -> &'static str {
        match self {
            Self::Zh => "已复制",
            Self::En => "Copied",
        }
    }

    pub const fn toast_duplicated(self) -> &'static str {
        match self {
            Self::Zh => "已复刻",
            Self::En => "Duplicated",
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
            Self::Zh => "请拖入图片（PNG / JPG / WebP / GIF / SVG）或视频（MP4 / MOV / M4V）",
            Self::En => "Drop an image (PNG/JPG/WebP/GIF/SVG) or video (MP4/MOV/M4V)",
        }
    }

    pub const fn toast_pasted_video(self) -> &'static str {
        match self {
            Self::Zh => "已粘贴视频",
            Self::En => "Pasted video",
        }
    }

    pub const fn toast_replaced_video(self) -> &'static str {
        match self {
            Self::Zh => "已替换视频",
            Self::En => "Video replaced",
        }
    }

    pub fn toast_imported_videos(self, count: usize) -> String {
        match self {
            Self::Zh => {
                if count <= 1 {
                    "已导入视频".to_string()
                } else {
                    format!("已导入 {count} 个视频")
                }
            }
            Self::En => {
                if count <= 1 {
                    "Video imported".to_string()
                } else {
                    format!("Imported {count} videos")
                }
            }
        }
    }

    pub const fn prompt_pick_video(self) -> &'static str {
        match self {
            Self::Zh => "选择视频",
            Self::En => "Choose Video",
        }
    }

    pub const fn toast_unsupported_video(self) -> &'static str {
        match self {
            Self::Zh => "不支持的视频格式（支持 MP4 / MOV / M4V）",
            Self::En => "Unsupported video format (MP4, MOV, or M4V only)",
        }
    }

    pub const fn toast_updated_video(self) -> &'static str {
        match self {
            Self::Zh => "已更新视频",
            Self::En => "Video updated",
        }
    }

    pub fn toast_read_video_failed(self, err: &str) -> String {
        match self {
            Self::Zh => format!("导入视频失败：{err}"),
            Self::En => format!("Failed to import video: {err}"),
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

    pub const fn toast_fullscreen_no_9_16(self) -> &'static str {
        match self {
            Self::Zh => "全屏状态下无需调整 9:16",
            Self::En => "Already in full screen",
        }
    }

    pub fn toast_resized_9_16(self, w: u32, h: u32) -> String {
        match self {
            Self::Zh => format!("已调为最大 9:16 ({w} × {h})"),
            Self::En => format!("Resized to max 9:16 ({w} × {h})"),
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

    pub fn toast_disconnected_edges(self, count: usize) -> String {
        match self {
            Self::Zh => format!("已取消 {count} 条连线"),
            Self::En => {
                if count == 1 {
                    "Removed 1 link".to_string()
                } else {
                    format!("Removed {count} links")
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

    pub const fn toast_unmerged_step(self) -> &'static str {
        match self {
            Self::Zh => "已取消合步，拆为独立步骤",
            Self::En => "Split into separate steps",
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

    pub const fn ctx_add_revisit_group(self) -> &'static str {
        match self {
            Self::Zh => "再次聚焦选中组（加到末尾）",
            Self::En => "Add Group Revisit Step",
        }
    }

    pub const fn ctx_connect_in_order(self) -> &'static str {
        match self {
            Self::Zh => "按选择顺序连线",
            Self::En => "Connect in Order",
        }
    }

    pub const fn ctx_disconnect_edges(self) -> &'static str {
        match self {
            Self::Zh => "取消连线",
            Self::En => "Remove Links",
        }
    }

    pub const fn ctx_combine_step(self) -> &'static str {
        match self {
            Self::Zh => "合成一步",
            Self::En => "Combine into One Step",
        }
    }

    pub const fn ctx_unmerge_step(self) -> &'static str {
        match self {
            Self::Zh => "取消合步",
            Self::En => "Split into Separate Steps",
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

    pub const fn html_hud_presenter_title(self) -> &'static str {
        match self {
            Self::Zh => "打开双屏演讲者视图 (P)",
            Self::En => "Open Presenter View (P)",
        }
    }

    pub const fn export_include_notes_title(self) -> &'static str {
        match self {
            Self::Zh => "包含演讲讲稿",
            Self::En => "Include speaker notes",
        }
    }

    pub const fn export_include_notes_desc(self) -> &'static str {
        match self {
            Self::Zh => "可在浏览器按 P 打开双屏演讲者视图；对外分享可关闭",
            Self::En => "Press P in browser for Presenter View; turn off when sharing",
        }
    }

    pub const fn html_presenter_standalone_hint(self) -> &'static str {
        match self {
            Self::Zh => "独立预览模式（从主窗口按 P 打开可双向同步）",
            Self::En => "Standalone mode (press P from main deck to sync)",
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

    // --- Presenter Window (Step C2) ---

    pub const fn presenter_window_title(self) -> &'static str {
        match self {
            Self::Zh => "演讲者视图",
            Self::En => "Presenter View",
        }
    }

    pub const fn presenter_mode_compact(self) -> &'static str {
        match self {
            Self::Zh => "提词条",
            Self::En => "Compact",
        }
    }

    pub const fn presenter_mode_full(self) -> &'static str {
        match self {
            Self::Zh => "完整视图",
            Self::En => "Full View",
        }
    }

    pub const fn presenter_stealth_on(self) -> &'static str {
        match self {
            Self::Zh => "录屏隐身",
            Self::En => "Stealth On",
        }
    }

    pub const fn presenter_stealth_off(self) -> &'static str {
        match self {
            Self::Zh => "录屏可见",
            Self::En => "Visible",
        }
    }

    pub const fn presenter_mirrored_badge(self) -> &'static str {
        match self {
            Self::Zh => "镜像可见",
            Self::En => "Mirrored",
        }
    }

    pub const fn presenter_current_label(self) -> &'static str {
        match self {
            Self::Zh => "当前画面",
            Self::En => "Current",
        }
    }

    pub const fn presenter_next_label(self) -> &'static str {
        match self {
            Self::Zh => "下一步预告",
            Self::En => "Up Next",
        }
    }

    pub const fn presenter_notes_heading(self) -> &'static str {
        match self {
            Self::Zh => "演讲讲稿",
            Self::En => "Speaker Notes",
        }
    }

    pub const fn presenter_empty_note_hint(self) -> &'static str {
        match self {
            Self::Zh => "这一步还没有写讲稿（编辑态按 ⌥⌘N 添加）",
            Self::En => "No speaker notes for this step (press ⌥⌘N in edit mode to add)",
        }
    }

    pub const fn presenter_live_empty_note_hint(self) -> &'static str {
        match self {
            Self::Zh => "这一步还没有写讲稿（双击此处或按 E 直接编写）",
            Self::En => "No speaker notes yet (double-click or press E to write)",
        }
    }

    pub const fn presenter_ending_overview_title(self) -> &'static str {
        match self {
            Self::Zh => "片尾全景",
            Self::En => "Ending Overview",
        }
    }

    pub const fn presenter_end_of_deck(self) -> &'static str {
        match self {
            Self::Zh => "已到演示结尾",
            Self::En => "End of presentation",
        }
    }

    pub const fn presenter_overview_active(self) -> &'static str {
        match self {
            Self::Zh => "全景",
            Self::En => "Overview",
        }
    }

    pub fn presenter_next_prefix(self, title: &str) -> String {
        match self {
            Self::Zh => format!("下一步：{title}"),
            Self::En => format!("Next: {title}"),
        }
    }

    pub const fn presenter_next_is_ending(self) -> &'static str {
        match self {
            Self::Zh => "下一步：片尾全景",
            Self::En => "Next: Ending Overview",
        }
    }

    pub const fn tip_presenter_font_dec(self) -> &'static str {
        match self {
            Self::Zh => "减小讲稿字号",
            Self::En => "Decrease font size",
        }
    }

    pub const fn tip_presenter_font_inc(self) -> &'static str {
        match self {
            Self::Zh => "增大讲稿字号",
            Self::En => "Increase font size",
        }
    }

    pub const fn tip_presenter_stealth(self, stealth: bool) -> &'static str {
        match (self, stealth) {
            (Self::Zh, true) => "录屏隐身已开启（点击设为可见）",
            (Self::Zh, false) => "录屏隐身已关闭（点击开启隐身）",
            (Self::En, true) => "Hidden from recording (click to show)",
            (Self::En, false) => "Visible in recording (click to hide)",
        }
    }

    pub const fn tip_presenter_mirrored(self) -> &'static str {
        match self {
            Self::Zh => "镜像投屏中：观众可见讲稿，建议切为扩展显示",
            Self::En => "Mirrored display: notes are visible to audience — switch to Extended Display",
        }
    }

    pub const fn tip_presenter_expand(self) -> &'static str {
        match self {
            Self::Zh => "切换完整演讲者视图",
            Self::En => "Switch to Full Presenter View",
        }
    }

    pub const fn tip_presenter_reset_size(self) -> &'static str {
        match self {
            Self::Zh => "重置提词条大小与位置",
            Self::En => "Reset prompter size & position",
        }
    }

    pub const fn tip_presenter_compact(self) -> &'static str {
        match self {
            Self::Zh => "切换紧凑提词条",
            Self::En => "Switch to Compact Prompter",
        }
    }

    pub const fn tip_presenter_timer_toggle(self, running: bool) -> &'static str {
        match (self, running) {
            (Self::Zh, true) => "暂停计时",
            (Self::Zh, false) => "继续计时",
            (Self::En, true) => "Pause timer",
            (Self::En, false) => "Resume timer",
        }
    }

    pub const fn tip_presenter_timer_reset(self) -> &'static str {
        match self {
            Self::Zh => "重置计时器",
            Self::En => "Reset timer",
        }
    }

    pub const fn tip_presenter_autoscroll(self, enabled: bool) -> &'static str {
        match (self, enabled) {
            (Self::Zh, true) => "暂停自动滚动",
            (Self::Zh, false) => "开启自动滚动",
            (Self::En, true) => "Pause auto-scroll",
            (Self::En, false) => "Start auto-scroll",
        }
    }

    pub const fn tip_presenter_scroll_speed(self) -> &'static str {
        match self {
            Self::Zh => "切换自动滚动速度",
            Self::En => "Cycle auto-scroll speed",
        }
    }

    pub const fn tip_presenter_voice_follow(self, enabled: bool) -> &'static str {
        match (self, enabled) {
            (Self::Zh, true) => "关闭语音跟随",
            (Self::Zh, false) => "开启语音跟随（边说边滚）",
            (Self::En, true) => "Stop voice follow",
            (Self::En, false) => "Start voice follow (scroll as you speak)",
        }
    }

    pub const fn tip_presenter_voice_auto_advance(self, enabled: bool) -> &'static str {
        match (self, enabled) {
            (Self::Zh, true) => "念完尾句自动翻到下一张卡（已开启）",
            (Self::Zh, false) => "念完尾句自动翻到下一张卡（已关闭）",
            (Self::En, true) => "Auto-advance to next card at end of note (On)",
            (Self::En, false) => "Auto-advance to next card at end of note (Off)",
        }
    }

    pub const fn presenter_voice_auto_advance_badge(self) -> &'static str {
        match self {
            Self::Zh => "自动翻页",
            Self::En => "Auto-next",
        }
    }

    pub const fn presenter_voice_locale_badge(self, locale: crate::model::VoiceLocale) -> &'static str {
        match (self, locale) {
            (Self::Zh, crate::model::VoiceLocale::Auto) => "自动",
            (Self::Zh, crate::model::VoiceLocale::ZhCn) => "中",
            (Self::Zh, crate::model::VoiceLocale::EnUs) => "EN",
            (Self::En, crate::model::VoiceLocale::Auto) => "Auto",
            (Self::En, crate::model::VoiceLocale::ZhCn) => "ZH",
            (Self::En, crate::model::VoiceLocale::EnUs) => "EN",
        }
    }

    pub fn tip_presenter_voice_locale(
        self,
        locale: crate::model::VoiceLocale,
        resolved: &str,
    ) -> String {
        match (self, locale) {
            (Self::Zh, crate::model::VoiceLocale::Auto) => {
                format!("语音识别语言：自动（当前 {resolved}），点击切换")
            }
            (Self::Zh, crate::model::VoiceLocale::ZhCn) => {
                "语音识别语言：中文（点击切换）".to_string()
            }
            (Self::Zh, crate::model::VoiceLocale::EnUs) => {
                "语音识别语言：English（点击切换）".to_string()
            }
            (Self::En, crate::model::VoiceLocale::Auto) => {
                format!("Speech language: Auto ({resolved}) — click to cycle")
            }
            (Self::En, crate::model::VoiceLocale::ZhCn) => {
                "Speech language: Chinese — click to cycle".to_string()
            }
            (Self::En, crate::model::VoiceLocale::EnUs) => {
                "Speech language: English — click to cycle".to_string()
            }
        }
    }

    pub const fn presenter_voice_permission_hint(self) -> &'static str {
        match self {
            Self::Zh => "请在「系统设置 → 隐私与安全性」允许麦克风与语音识别权限",
            Self::En => "Allow Microphone & Speech Recognition in System Settings → Privacy & Security",
        }
    }

    pub const fn presenter_voice_missing_plist_hint(self) -> &'static str {
        match self {
            Self::Zh => "请通过打包后的 Telluma.app 启动以启用 macOS 语音识别权限",
            Self::En => "Launch via bundled Telluma.app to enable macOS speech permissions",
        }
    }

    pub const fn presenter_voice_unavailable_hint(self) -> &'static str {
        match self {
            Self::Zh => "当前无法使用语音识别，请检查麦克风或系统听写设置",
            Self::En => "Speech recognition unavailable — check microphone or macOS Dictation settings",
        }
    }

    pub const fn tip_presenter_edit_notes(self, editing: bool) -> &'static str {
        match (self, editing) {
            (Self::Zh, true) => "完成编辑讲稿",
            (Self::Zh, false) => "编辑当前步讲稿",
            (Self::En, true) => "Finish editing notes",
            (Self::En, false) => "Edit speaker notes",
        }
    }

    pub const fn tip_presenter_close(self) -> &'static str {
        match self {
            Self::Zh => "关闭演讲者视图",
            Self::En => "Close Presenter View",
        }
    }

    pub const fn sc_toggle_presenter(self) -> &'static str {
        match self {
            Self::Zh => "显示 / 隐藏演讲者视图",
            Self::En => "Show / Hide Presenter View",
        }
    }

    // --- Concise, Idiomatic Bilingual Toolbar Hover Tooltips & Atomic Widget Labels ---

    pub const fn tip_tool_select(self) -> &'static str {
        match self {
            Self::Zh => "选择",
            Self::En => "Select",
        }
    }

    pub const fn tip_tool_text(self) -> &'static str {
        match self {
            Self::Zh => "文本卡片",
            Self::En => "Text",
        }
    }

    pub const fn tip_tool_image(self) -> &'static str {
        match self {
            Self::Zh => "图片卡片",
            Self::En => "Image",
        }
    }

    pub const fn tip_tool_code(self) -> &'static str {
        match self {
            Self::Zh => "代码块",
            Self::En => "Code",
        }
    }

    pub const fn tip_tool_sticky(self) -> &'static str {
        match self {
            Self::Zh => "便签",
            Self::En => "Sticky Note",
        }
    }

    pub const fn tip_tool_widgets(self) -> &'static str {
        match self {
            Self::Zh => "更多卡片",
            Self::En => "More Cards",
        }
    }

    pub const fn widget_stat_title(self) -> &'static str {
        match self {
            Self::Zh => "指标大字卡",
            Self::En => "Metric Card",
        }
    }

    pub const fn widget_stat_desc(self) -> &'static str {
        match self {
            Self::Zh => "突出核心数字",
            Self::En => "Key figure",
        }
    }

    pub const fn widget_bar_title(self) -> &'static str {
        match self {
            Self::Zh => "极简对比条",
            Self::En => "Bar Comparison",
        }
    }

    pub const fn widget_bar_desc(self) -> &'static str {
        match self {
            Self::Zh => "横向比例对比",
            Self::En => "Horizontal bars",
        }
    }

    pub const fn widget_stamp_title(self) -> &'static str {
        match self {
            Self::Zh => "印章贴纸",
            Self::En => "Stamp Badge",
        }
    }

    pub const fn widget_stamp_desc(self) -> &'static str {
        match self {
            Self::Zh => "微倾角标签",
            Self::En => "Tilted tag",
        }
    }

    pub const fn tip_tool_label(self) -> &'static str {
        match self {
            Self::Zh => "纯文字",
            Self::En => "Label",
        }
    }

    pub const fn tip_tool_frame(self) -> &'static str {
        match self {
            Self::Zh => "分组框",
            Self::En => "Frame",
        }
    }

    pub const fn tip_tool_shape(self) -> &'static str {
        match self {
            Self::Zh => "椭圆圈注",
            Self::En => "Ellipse",
        }
    }

    pub const fn tip_surf_solid(self) -> &'static str {
        match self {
            Self::Zh => "实底卡片",
            Self::En => "Filled",
        }
    }

    pub const fn tip_surf_outline(self) -> &'static str {
        match self {
            Self::Zh => "细线框",
            Self::En => "Outline",
        }
    }

    pub const fn tip_surf_plain(self) -> &'static str {
        match self {
            Self::Zh => "无框裸排",
            Self::En => "Frameless",
        }
    }

    pub const fn tip_surf_callout(self) -> &'static str {
        match self {
            Self::Zh => "结论条",
            Self::En => "Callout",
        }
    }

    pub const fn tip_text_align_center(self, centered: bool) -> &'static str {
        match (self, centered) {
            (Self::Zh, false) => "居中",
            (Self::Zh, true) => "左对齐",
            (Self::En, false) => "Center",
            (Self::En, true) => "Align Left",
        }
    }

    pub const fn tip_pick_image(self) -> &'static str {
        match self {
            Self::Zh => "更换图片",
            Self::En => "Replace Image",
        }
    }

    pub const fn tip_img_frame_none(self) -> &'static str {
        match self {
            Self::Zh => "无外框",
            Self::En => "Plain",
        }
    }

    pub const fn tip_img_frame_window(self) -> &'static str {
        match self {
            Self::Zh => "窗口框",
            Self::En => "Window",
        }
    }

    pub const fn tip_img_frame_polaroid(self) -> &'static str {
        match self {
            Self::Zh => "拍立得",
            Self::En => "Polaroid",
        }
    }

    pub const fn tip_micro_tilt(self, tilted: bool) -> &'static str {
        match (self, tilted) {
            (Self::Zh, false) => "微倾角",
            (Self::Zh, true) => "调整倾角",
            (Self::En, false) => "Tilt",
            (Self::En, true) => "Adjust Tilt",
        }
    }

    pub const fn tip_line_numbers(self) -> &'static str {
        match self {
            Self::Zh => "行号",
            Self::En => "Line Numbers",
        }
    }

    pub const fn tip_align_left(self) -> &'static str {
        match self {
            Self::Zh => "左对齐",
            Self::En => "Align Left",
        }
    }

    pub const fn tip_align_center_h(self) -> &'static str {
        match self {
            Self::Zh => "水平居中",
            Self::En => "Align Center",
        }
    }

    pub const fn tip_align_right(self) -> &'static str {
        match self {
            Self::Zh => "右对齐",
            Self::En => "Align Right",
        }
    }

    pub const fn tip_align_top(self) -> &'static str {
        match self {
            Self::Zh => "顶对齐",
            Self::En => "Align Top",
        }
    }

    pub const fn tip_align_center_v(self) -> &'static str {
        match self {
            Self::Zh => "垂直居中",
            Self::En => "Align Middle",
        }
    }

    pub const fn tip_align_bottom(self) -> &'static str {
        match self {
            Self::Zh => "底对齐",
            Self::En => "Align Bottom",
        }
    }

    pub const fn tip_dist_h(self) -> &'static str {
        match self {
            Self::Zh => "水平等距",
            Self::En => "Distribute Horizontally",
        }
    }

    pub const fn tip_dist_v(self) -> &'static str {
        match self {
            Self::Zh => "垂直等距",
            Self::En => "Distribute Vertically",
        }
    }

    pub const fn tip_lock_group(self, locked: bool) -> &'static str {
        match (self, locked) {
            (Self::Zh, false) => "锁定成组",
            (Self::Zh, true) => "解除锁定",
            (Self::En, false) => "Lock Group",
            (Self::En, true) => "Unlock",
        }
    }

    pub const fn tip_connect_nodes(self, connected: bool) -> &'static str {
        match (self, connected) {
            (Self::Zh, false) => "连线",
            (Self::Zh, true) => "取消连线",
            (Self::En, false) => "Connect",
            (Self::En, true) => "Disconnect",
        }
    }

    pub const fn tip_merge_step(self, same_step: bool) -> &'static str {
        match (self, same_step) {
            (Self::Zh, false) => "合成一步",
            (Self::Zh, true) => "拆分步骤",
            (Self::En, false) => "Group Step",
            (Self::En, true) => "Split Steps",
        }
    }

    pub const fn tip_reverse_edge(self) -> &'static str {
        match self {
            Self::Zh => "反转方向",
            Self::En => "Flip Direction",
        }
    }

    pub const fn tip_play_from_here(self) -> &'static str {
        match self {
            Self::Zh => "从此播放",
            Self::En => "Present Here",
        }
    }

    pub const fn tip_undo(self) -> &'static str {
        match self {
            Self::Zh => "撤销",
            Self::En => "Undo",
        }
    }

    pub const fn tip_redo(self) -> &'static str {
        match self {
            Self::Zh => "重做",
            Self::En => "Redo",
        }
    }

    pub const fn tip_zoom_out(self) -> &'static str {
        match self {
            Self::Zh => "缩小",
            Self::En => "Zoom Out",
        }
    }

    pub const fn tip_zoom_fit(self) -> &'static str {
        match self {
            Self::Zh => "适配全图",
            Self::En => "Zoom to Fit",
        }
    }

    pub const fn tip_zoom_in(self) -> &'static str {
        match self {
            Self::Zh => "放大",
            Self::En => "Zoom In",
        }
    }

    pub const fn tip_toggle_appearance(self, is_dark: bool) -> &'static str {
        match (self, is_dark) {
            (Self::Zh, false) => "深色模式",
            (Self::Zh, true) => "浅色模式",
            (Self::En, false) => "Dark Mode",
            (Self::En, true) => "Light Mode",
        }
    }

    pub const fn tip_template_picker(self) -> &'static str {
        match self {
            Self::Zh => "画布模板",
            Self::En => "Template",
        }
    }

    pub const fn template_name(self, id: crate::model::TemplateId) -> &'static str {
        match (self, id) {
            (Self::Zh, crate::model::TemplateId::Beige) => "暖米纸张",
            (Self::Zh, crate::model::TemplateId::Slate) => "工程岩灰",
            (Self::Zh, crate::model::TemplateId::Editorial) => "画报墨白",
            (Self::En, crate::model::TemplateId::Beige) => "Warm Paper",
            (Self::En, crate::model::TemplateId::Slate) => "Slate",
            (Self::En, crate::model::TemplateId::Editorial) => "Editorial",
        }
    }

    pub const fn tip_settings(self) -> &'static str {
        match self {
            Self::Zh => "偏好设置",
            Self::En => "Settings",
        }
    }

    pub const fn tip_play_start(self) -> &'static str {
        match self {
            Self::Zh => "开始播放",
            Self::En => "Present",
        }
    }

    pub const fn tip_hud_prev(self) -> &'static str {
        match self {
            Self::Zh => "上一步",
            Self::En => "Previous",
        }
    }

    pub const fn tip_hud_next(self) -> &'static str {
        match self {
            Self::Zh => "下一步",
            Self::En => "Next",
        }
    }

    pub const fn tip_hud_overview(self) -> &'static str {
        match self {
            Self::Zh => "全景总览",
            Self::En => "Overview",
        }
    }

    pub const fn tip_hud_chapters(self) -> &'static str {
        match self {
            Self::Zh => "章节进度",
            Self::En => "Chapters",
        }
    }

    pub const fn tip_hud_presenter(self) -> &'static str {
        match self {
            Self::Zh => "演讲者视图",
            Self::En => "Presenter View",
        }
    }

    pub const fn tip_hud_exit(self) -> &'static str {
        match self {
            Self::Zh => "退出播放",
            Self::En => "Exit",
        }
    }

    pub const fn tip_hud_reset_zoom(self) -> &'static str {
        match self {
            Self::Zh => "恢复视角",
            Self::En => "Reset View",
        }
    }

    pub const fn order_node_fallback_stat(self) -> &'static str {
        match self {
            Self::Zh => "指标卡",
            Self::En => "Metric",
        }
    }

    pub const fn order_node_fallback_bar(self) -> &'static str {
        match self {
            Self::Zh => "对比条",
            Self::En => "Bar Chart",
        }
    }

    pub const fn order_node_fallback_stamp(self) -> &'static str {
        match self {
            Self::Zh => "印章",
            Self::En => "Stamp",
        }
    }

    pub const fn order_node_fallback_video(self) -> &'static str {
        match self {
            Self::Zh => "视频",
            Self::En => "Video",
        }
    }

    pub const fn placeholder_stat_label(self) -> &'static str {
        match self {
            Self::Zh => "指标名称（如：渲染帧率）",
            Self::En => "Metric label (e.g. Frame Rate)",
        }
    }

    pub const fn placeholder_stat_value(self) -> &'static str {
        match self {
            Self::Zh => "核心数值（如：120 FPS）",
            Self::En => "Hero value (e.g. 120 FPS)",
        }
    }

    pub const fn placeholder_stat_note(self) -> &'static str {
        match self {
            Self::Zh => "可选简短补充说明",
            Self::En => "Optional short footnote",
        }
    }

    pub const fn placeholder_bar_title(self) -> &'static str {
        match self {
            Self::Zh => "对比标题（可选）",
            Self::En => "Comparison title (optional)",
        }
    }

    pub const fn placeholder_bar_items(self) -> &'static str {
        match self {
            Self::Zh => "每行一项：名称: 数值（如 GPUI: 120 FPS）",
            Self::En => "One per line: Name: Value (e.g. Native: 120 FPS)",
        }
    }

    pub const fn placeholder_stamp_text(self) -> &'static str {
        match self {
            Self::Zh => "印章短词（如：核心结论）",
            Self::En => "Short badge (e.g. VERIFIED)",
        }
    }

    pub const fn widget_video_title(self) -> &'static str {
        match self {
            Self::Zh => "视频演示",
            Self::En => "Video Clip",
        }
    }

    pub const fn widget_video_desc(self) -> &'static str {
        match self {
            Self::Zh => "无框动效或录屏演示",
            Self::En => "Seamless or framed clip",
        }
    }

    pub const fn inline_video_placeholder(self) -> &'static str {
        match self {
            Self::Zh => "双击选择或拖入 .mp4 / .mov 视频",
            Self::En => "Double-click or drop .mp4 / .mov video",
        }
    }

    pub const fn placeholder_video_caption(self) -> &'static str {
        match self {
            Self::Zh => "输入视频说明（支持 Markdown）",
            Self::En => "Add a video caption (Markdown)",
        }
    }

    pub const fn ctx_replace_video(self) -> &'static str {
        match self {
            Self::Zh => "更换视频…",
            Self::En => "Replace Video…",
        }
    }

    pub const fn tip_pick_video(self) -> &'static str {
        match self {
            Self::Zh => "更换视频",
            Self::En => "Replace Video",
        }
    }

    pub const fn tip_video_frame(self, frame: crate::model::VideoFrame) -> &'static str {
        match (self, frame) {
            (Self::Zh, crate::model::VideoFrame::Seamless) => "边框：无缝融合（点击切换）",
            (Self::Zh, crate::model::VideoFrame::Card) => "边框：圆角卡片（点击切换）",
            (Self::Zh, crate::model::VideoFrame::Window) => "边框：窗口栏（点击切换）",
            (Self::En, crate::model::VideoFrame::Seamless) => "Frame: Seamless (click to switch)",
            (Self::En, crate::model::VideoFrame::Card) => "Frame: Card (click to switch)",
            (Self::En, crate::model::VideoFrame::Window) => "Frame: Window (click to switch)",
        }
    }

    pub const fn tip_video_playback(self, playback: crate::model::VideoPlayback) -> &'static str {
        match (self, playback) {
            (Self::Zh, crate::model::VideoPlayback::Hold) => "播完停末帧（点击切换循环）",
            (Self::Zh, crate::model::VideoPlayback::Loop) => "循环播放（点击切换停末帧）",
            (Self::En, crate::model::VideoPlayback::Hold) => "Play once & hold (click to loop)",
            (Self::En, crate::model::VideoPlayback::Loop) => "Looping (click to hold last frame)",
        }
    }

    pub const fn tip_video_mute(self, muted: bool) -> &'static str {
        match (self, muted) {
            (Self::Zh, true) => "已静音（点击开启声音）",
            (Self::Zh, false) => "有声播放（点击静音）",
            (Self::En, true) => "Muted (click to unmute)",
            (Self::En, false) => "Sound on (click to mute)",
        }
    }

    pub const fn tip_video_speed(self, speed: crate::model::VideoSpeed) -> &'static str {
        match (self, speed) {
            (Self::Zh, crate::model::VideoSpeed::X1) => "播放速度：1×（点击切换倍速）",
            (Self::Zh, crate::model::VideoSpeed::X1_25) => "播放速度：1.25×（点击切换倍速）",
            (Self::Zh, crate::model::VideoSpeed::X1_5) => "播放速度：1.5×（点击切换倍速）",
            (Self::Zh, crate::model::VideoSpeed::X2) => "播放速度：2×（点击切换倍速）",
            (Self::En, crate::model::VideoSpeed::X1) => "Speed: 1× (click to cycle)",
            (Self::En, crate::model::VideoSpeed::X1_25) => "Speed: 1.25× (click to cycle)",
            (Self::En, crate::model::VideoSpeed::X1_5) => "Speed: 1.5× (click to cycle)",
            (Self::En, crate::model::VideoSpeed::X2) => "Speed: 2× (click to cycle)",
        }
    }

    pub const fn tip_video_trim(self, open: bool, trimmed: bool) -> &'static str {
        match (self, open, trimmed) {
            (Self::Zh, true, _) => "收起掐头去尾",
            (Self::Zh, false, true) => "已裁切片段（点击调整起止点）",
            (Self::Zh, false, false) => "掐头去尾（裁切播放片段）",
            (Self::En, true, _) => "Close Trim Bar",
            (Self::En, false, true) => "Trimmed Clip (click to adjust)",
            (Self::En, false, false) => "Trim Start / End",
        }
    }

    pub const fn tip_video_trim_reset(self) -> &'static str {
        match self {
            Self::Zh => "还原完整视频",
            Self::En => "Reset Full Duration",
        }
    }

    pub const fn tip_video_trim_done(self) -> &'static str {
        match self {
            Self::Zh => "完成裁切",
            Self::En => "Done Trimming",
        }
    }

    pub const fn tip_video_preview(self, previewing: bool) -> &'static str {
        match (self, previewing) {
            (Self::Zh, true) => "停止预览视频",
            (Self::Zh, false) => "原地预览视频",
            (Self::En, true) => "Stop video preview",
            (Self::En, false) => "Preview video in place",
        }
    }

    pub const fn tip_hud_video_play_pause(self, playing: bool) -> &'static str {
        match (self, playing) {
            (Self::Zh, true) => "暂停视频",
            (Self::Zh, false) => "播放视频",
            (Self::En, true) => "Pause Video",
            (Self::En, false) => "Play Video",
        }
    }

    pub const fn tip_hud_video_replay(self) -> &'static str {
        match self {
            Self::Zh => "重播视频",
            Self::En => "Replay Video",
        }
    }

    pub const fn tip_hud_video_mute(self, muted: bool) -> &'static str {
        match (self, muted) {
            (Self::Zh, true) => "取消静音",
            (Self::Zh, false) => "静音",
            (Self::En, true) => "Unmute",
            (Self::En, false) => "Mute",
        }
    }

    pub const fn sc_play_video_pause_replay(self) -> &'static str {
        match self {
            Self::Zh => "视频暂停 / 重播",
            Self::En => "Pause / replay video",
        }
    }

    pub const fn sc_play_video_mute(self) -> &'static str {
        match self {
            Self::Zh => "视频静音 / 取消静音",
            Self::En => "Mute / unmute video",
        }
    }
}
