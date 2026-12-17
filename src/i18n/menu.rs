//! Localized strings for the native top menu bar and Home/Welcome window.

use super::Lang;

impl Lang {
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

    pub const fn menu_check_updates(self) -> &'static str {
        match self {
            Self::Zh => "检查更新…",
            Self::En => "Check for Updates…",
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

    pub const fn menu_copy(self) -> &'static str {
        match self {
            Self::Zh => "复制",
            Self::En => "Copy",
        }
    }

    pub const fn menu_paste(self) -> &'static str {
        match self {
            Self::Zh => "粘贴",
            Self::En => "Paste",
        }
    }

    pub const fn menu_duplicate(self) -> &'static str {
        match self {
            Self::Zh => "复刻",
            Self::En => "Duplicate",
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

    pub const fn menu_find(self) -> &'static str {
        match self {
            Self::Zh => "查找…",
            Self::En => "Find…",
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

    pub const fn menu_toggle_speaker_notes(self) -> &'static str {
        match self {
            Self::Zh => "显示 / 隐藏演讲讲稿",
            Self::En => "Show / Hide Speaker Notes",
        }
    }

    pub const fn menu_resize_16_9(self) -> &'static str {
        match self {
            Self::Zh => "调整为最大 16:9",
            Self::En => "Fit Window to 16:9",
        }
    }

    pub const fn menu_resize_9_16(self) -> &'static str {
        match self {
            Self::Zh => "调整为最大 9:16",
            Self::En => "Fit Window to 9:16",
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

    pub const fn menu_toggle_presenter(self) -> &'static str {
        match self {
            Self::Zh => "显示 / 隐藏演讲者视图",
            Self::En => "Show / Hide Presenter View",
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

    pub const fn menu_changelog(self) -> &'static str {
        match self {
            Self::Zh => "更新日志…",
            Self::En => "What's New…",
        }
    }

    pub const fn menu_feedback(self) -> &'static str {
        match self {
            Self::Zh => "反馈与支持…",
            Self::En => "Send Feedback & Support…",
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

    pub fn welcome_update_available_badge(self, version: &str) -> String {
        match self {
            Self::Zh => format!("新版本 v{version}"),
            Self::En => format!("Update v{version}"),
        }
    }

    pub fn welcome_update_ready_badge(self, version: &str) -> String {
        match self {
            Self::Zh => format!("重启更新 v{version}"),
            Self::En => format!("Restart for v{version}"),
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

}
