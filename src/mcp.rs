//! Telluma 内置 MCP（Model Context Protocol）标准 stdio 服务端与 Agent 接入工具。
//!
//! 通过 `Telluma --mcp` 启动，无需初始化任何 GUI 窗口，直接复用 Telluma 自身的
//! `model/`、`engine/`（自动布局、校验、ZIP 归档、HTML 导出）、CoreText 精确测高与
//! 缩略图生成器，向 Antigravity / Claude Code / Cursor 等外部 Agent 提供 7 个语义化工具：
//!
//! 1. `list_templates`  — 动态查询当前模板、卡片类型、配色槽位、代码语言与布局模式
//! 2. `create_board`    — 声明式一键创建标准 `.telluma` 画布（支持 4 种自动布局与分组包裹）
//! 3. `inspect_board`   — 读取已有 `.telluma` 画布的精简结构摘要
//! 4. `edit_board`      — 对已有 `.telluma` 画布做批量增量增删改
//! 5. `relayout_board`  — 对已有 `.telluma` 画布重新运行自动布局
//! 6. `export_html`     — 将 `.telluma` 直接导出为单文件离线播放 `.html`
//! 7. `open_in_telluma` — 在桌面 Telluma 客户端中打开画布供人工微调

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use gpui::{Hsla, Rgba};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::engine::{
    AssetStore, HtmlExportOptions, LayoutAnchors, LayoutMode, Rect, apply_layout, compute_edges,
    default_node_width, display_name_from_path, drafts_dir, ensure_html_extension,
    ensure_telluma_extension, estimate_node_height, infer_existing_frame_wraps, load_archive,
    save_archive, settings_file_path, write_board_html,
};
use crate::model::{
    AppSettings, BOARD_VERSION, Board, CanvasSignature, Chapter, ChapterId, CodeLang, Edge, EdgeId,
    FreeContent, FreeElement, FreeId, MarkdownBlock, Node, NodeContent, NodeId, ShapeKind, Side,
    StyleId, TemplateId, TextSize, parse_card_markdown,
};
use crate::platform::{self, TextRasterSpec};
use crate::theme::Template;
use crate::ui::thumbnail::render_board_thumbnail_png;

/// 内嵌于 Telluma 二进制中的官方 Agent 创作 Skill（单一真源：`skills/telluma/SKILL.md`）。
pub const TELLUMA_SKILL_MD: &str = include_str!("../skills/telluma/SKILL.md");

const DEFAULT_PROTOCOL_VERSION: &str = "2024-11-05";

// =============================================================================
// 多客户端 Agent 接入辅助（Antigravity / Codex / 通用标准，供设置窗口共用）
// =============================================================================

/// 设置页「Agent 接入」支持的目标客户端。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentClient {
    Antigravity,
    Codex,
    Generic,
}

/// 接入生效范围：全局或指定项目目录。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentScope {
    Global,
    Project,
}

/// 手动配置预览格式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnippetFormat {
    Json,
    Toml,
    Command,
}

/// 解析当前 Telluma 可执行文件路径（打包后指向 `Telluma.app/Contents/MacOS/Telluma`）。
pub fn resolved_mcp_executable_path() -> PathBuf {
    std::env::current_exe().unwrap_or_else(|_| {
        PathBuf::from("/Applications/Telluma.app/Contents/MacOS/Telluma")
    })
}

fn escape_toml_basic_string(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// 生成标准 MCP `mcpServers` JSON 配置片段（适用于 Antigravity / Claude Code / Cursor / 通用客户端）。
pub fn build_mcp_config_snippet(exe_path: &Path) -> String {
    let val = json!({
        "mcpServers": {
            "telluma": {
                "command": exe_path.to_string_lossy(),
                "args": ["--mcp"]
            }
        }
    });
    serde_json::to_string_pretty(&val).unwrap_or_default()
}

/// 生成标准 TOML MCP 配置片段（适用于 OpenAI Codex CLI 等 TOML 客户端）。
pub fn build_mcp_toml_snippet(exe_path: &Path) -> String {
    let escaped = escape_toml_basic_string(&exe_path.to_string_lossy());
    format!(
        "[mcp_servers.telluma]\ncommand = \"{escaped}\"\nargs = [\"--mcp\"]"
    )
}

/// 生成单行 stdio MCP 启动命令（适用于任何支持命令行 MCP 的客户端或自定义 Harness）。
pub fn build_mcp_command_snippet(exe_path: &Path) -> String {
    let raw = exe_path.to_string_lossy();
    if raw.chars().any(char::is_whitespace) {
        format!("\"{raw}\" --mcp")
    } else {
        format!("{raw} --mcp")
    }
}

/// 生成一段通用自然语言配置指令，粘贴给任意 Agent（DeepSeek Harness / Codex / Claude Code / Cursor 等）
/// 即可让它按当前框架规范自动完成 Telluma MCP 与 Skill 的配置。
pub fn build_agent_bootstrap_prompt(exe_path: &Path, project_dir: Option<&Path>) -> String {
    build_agent_bootstrap_prompt_for(exe_path, project_dir, crate::i18n::Lang::Zh)
}

/// 按当前界面语言生成通用 Agent 自动配置指令。
pub fn build_agent_bootstrap_prompt_for(
    exe_path: &Path,
    project_dir: Option<&Path>,
    lang: crate::i18n::Lang,
) -> String {
    let exe_str = exe_path.to_string_lossy();
    match lang {
        crate::i18n::Lang::Zh => {
            let scope_desc = match project_dir {
                Some(dir) => format!("当前项目目录（`{}`）", dir.display()),
                None => "当前 Agent 环境（优先写入当前项目；若不支持项目级 MCP 则写入全局配置）"
                    .to_string(),
            };
            format!(
                "请按照你当前 Agent 客户端的官方配置规范，为我在{scope_desc}中接入 Telluma MCP 服务并安装 Telluma 创作 Skill：\n\
\n\
1. **配置 Telluma stdio MCP 服务**（服务名 `telluma`）：\n\
   - `command`: `{exe_str}`\n\
   - `args`: `[\"--mcp\"]`\n\
   - 合并写入现有 MCP 配置，保留其余已有服务。\n\
\n\
2. **安装 Telluma Skill**：\n\
   - 将下方完整内容写入你当前客户端可识别的 Skill 目录（如 `.agents/skills/telluma/SKILL.md` 或客户端全局 skills 目录）：\n\
\n\
```markdown\n\
{TELLUMA_SKILL_MD}\n\
```\n\
\n\
配置完成后，请告诉我写入的文件路径，并提示我是否需要刷新或重启 MCP 生效。"
            )
        }
        crate::i18n::Lang::En => {
            let scope_desc = match project_dir {
                Some(dir) => format!("this project directory (`{}`)", dir.display()),
                None => "my current agent environment (preferring project-level config, or global config if project-level MCP is unsupported)".to_string(),
            };
            format!(
                "Following your agent client's official configuration conventions, please set up the Telluma MCP server and install the Telluma authoring Skill for {scope_desc}:\n\
\n\
1. **Configure the Telluma stdio MCP server** (server name: `telluma`):\n\
   - `command`: `{exe_str}`\n\
   - `args`: `[\"--mcp\"]`\n\
   - Merge into existing MCP config while preserving all other servers.\n\
\n\
2. **Install the Telluma Skill**:\n\
   - Write the full Skill below to the skill directory recognized by your client (e.g. `.agents/skills/telluma/SKILL.md` or your client's global skills directory):\n\
\n\
```markdown\n\
{TELLUMA_SKILL_MD}\n\
```\n\
\n\
Once done, let me know the written file paths and whether I need to reload or restart MCP."
            )
        }
    }
}

/// 检查指定 JSON 配置文件是否已包含 `mcpServers.telluma`。
pub fn is_json_mcp_installed_at(path: &Path) -> bool {
    let Ok(raw) = fs::read_to_string(path) else {
        return false;
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return false;
    };
    val.get("mcpServers")
        .and_then(|s| s.get("telluma"))
        .is_some()
}

/// 检查指定 TOML 配置文件（如 Codex `config.toml`）是否已包含 `[mcp_servers.telluma]` 区块。
pub fn is_codex_mcp_installed_at(path: &Path) -> bool {
    let Ok(raw) = fs::read_to_string(path) else {
        return false;
    };
    raw.lines().any(is_codex_telluma_header)
}

fn is_codex_telluma_header(line: &str) -> bool {
    let t = line.trim();
    t == "[mcp_servers.telluma]"
        || t == "[mcp_servers.\"telluma\"]"
        || t == "[mcp_servers.'telluma']"
}

// --- Antigravity 路径与安装 ---

/// Antigravity 全局 MCP 配置文件路径：`~/.gemini/config/mcp_config.json`。
pub fn antigravity_mcp_config_path() -> Option<PathBuf> {
    Some(dirs::home_dir()?.join(".gemini").join("config").join("mcp_config.json"))
}

/// Antigravity 全局 Telluma Skill 安装路径：`~/.gemini/config/skills/telluma/SKILL.md`。
pub fn antigravity_skill_path() -> Option<PathBuf> {
    Some(
        dirs::home_dir()?
            .join(".gemini")
            .join("config")
            .join("skills")
            .join("telluma")
            .join("SKILL.md"),
    )
}

/// Antigravity 项目级 Plugin 目录：`<project>/.agents/plugins/telluma`。
pub fn antigravity_project_plugin_dir(project_dir: &Path) -> PathBuf {
    project_dir.join(".agents").join("plugins").join("telluma")
}

/// 检查 Antigravity 全局 `mcp_config.json` 中是否已配置 `telluma` MCP 服务。
pub fn is_antigravity_mcp_installed() -> bool {
    antigravity_mcp_config_path().is_some_and(|p| is_json_mcp_installed_at(&p))
}

/// 检查 Antigravity 全局 Telluma Skill 是否已安装。
pub fn is_antigravity_skill_installed() -> bool {
    antigravity_skill_path().is_some_and(|p| p.is_file())
}

/// 检查指定项目目录下是否已安装 Antigravity 项目级 Telluma Plugin。
pub fn is_antigravity_project_plugin_installed(project_dir: &Path) -> bool {
    let dir = antigravity_project_plugin_dir(project_dir);
    dir.join("plugin.json").is_file()
        && is_json_mcp_installed_at(&dir.join("mcp_config.json"))
        && dir
            .join("skills")
            .join("telluma")
            .join("SKILL.md")
            .is_file()
}

/// 安全将 `telluma` MCP 配置合并写入 `~/.gemini/config/mcp_config.json`（保留其余已有 MCP 服务）。
pub fn install_antigravity_mcp_config(exe_path: &Path) -> Result<PathBuf, String> {
    let path = antigravity_mcp_config_path().ok_or_else(|| "无法定位用户主目录".to_string())?;
    install_mcp_config_to_path(&path, exe_path)?;
    Ok(path)
}

/// 将内嵌的 Telluma Skill 写入 `~/.gemini/config/skills/telluma/SKILL.md`。
pub fn install_antigravity_skill() -> Result<PathBuf, String> {
    let path = antigravity_skill_path().ok_or_else(|| "无法定位用户主目录".to_string())?;
    install_skill_to_path(&path)?;
    Ok(path)
}

/// 将 Telluma MCP + Skill 打包安装为 Antigravity 项目级 Plugin：
/// `<project>/.agents/plugins/telluma/{plugin.json, mcp_config.json, skills/telluma/SKILL.md}`。
pub fn install_antigravity_project_plugin(
    project_dir: &Path,
    exe_path: &Path,
) -> Result<PathBuf, String> {
    let plugin_dir = antigravity_project_plugin_dir(project_dir);
    fs::create_dir_all(&plugin_dir).map_err(|e| format!("创建插件目录失败：{e}"))?;

    let manifest = json!({
        "name": "telluma"
    });
    let manifest_str = serde_json::to_string_pretty(&manifest)
        .map_err(|e| format!("序列化 plugin.json 失败：{e}"))?;
    let manifest_path = plugin_dir.join("plugin.json");
    let tmp = manifest_path.with_extension(format!("json.{}.tmp", Uuid::new_v4()));
    fs::write(&tmp, format!("{manifest_str}\n").as_bytes())
        .map_err(|e| format!("写入 plugin.json 失败：{e}"))?;
    fs::rename(&tmp, &manifest_path).map_err(|e| format!("保存 plugin.json 失败：{e}"))?;

    install_mcp_config_to_path(&plugin_dir.join("mcp_config.json"), exe_path)?;
    install_skill_to_path(
        &plugin_dir
            .join("skills")
            .join("telluma")
            .join("SKILL.md"),
    )?;
    Ok(plugin_dir)
}

// --- OpenAI Codex 路径与安装 ---

/// Codex 全局 MCP 配置文件路径：`~/.codex/config.toml`。
pub fn codex_global_mcp_config_path() -> Option<PathBuf> {
    Some(dirs::home_dir()?.join(".codex").join("config.toml"))
}

/// Codex / 开放标准全局 Skill 路径：`~/.agents/skills/telluma/SKILL.md`。
pub fn codex_global_skill_path() -> Option<PathBuf> {
    Some(
        dirs::home_dir()?
            .join(".agents")
            .join("skills")
            .join("telluma")
            .join("SKILL.md"),
    )
}

/// Codex 项目级 MCP 配置文件路径：`<project>/.codex/config.toml`。
pub fn codex_project_mcp_config_path(project_dir: &Path) -> PathBuf {
    project_dir.join(".codex").join("config.toml")
}

/// 通用开放标准项目级 Skill 路径（Codex / Antigravity / Agent Skills 标准共用）：
/// `<project>/.agents/skills/telluma/SKILL.md`。
pub fn standard_project_skill_path(project_dir: &Path) -> PathBuf {
    project_dir
        .join(".agents")
        .join("skills")
        .join("telluma")
        .join("SKILL.md")
}

/// 通用标准项目级 MCP 路径（Claude Code 等 `.mcp.json` 标准）：`<project>/.mcp.json`。
pub fn generic_project_mcp_config_path(project_dir: &Path) -> PathBuf {
    project_dir.join(".mcp.json")
}

/// 检查 Codex 全局 `config.toml` 中是否已配置 `[mcp_servers.telluma]`。
pub fn is_codex_global_mcp_installed() -> bool {
    codex_global_mcp_config_path().is_some_and(|p| is_codex_mcp_installed_at(&p))
}

/// 检查 Codex 全局 Skill（`~/.agents/skills/telluma/SKILL.md`）是否已安装。
pub fn is_codex_global_skill_installed() -> bool {
    codex_global_skill_path().is_some_and(|p| p.is_file())
}

/// 安全将 `[mcp_servers.telluma]` 合并写入 `~/.codex/config.toml`。
pub fn install_codex_global_mcp_config(exe_path: &Path) -> Result<PathBuf, String> {
    let path = codex_global_mcp_config_path().ok_or_else(|| "无法定位用户主目录".to_string())?;
    install_codex_mcp_config_to_path(&path, exe_path)?;
    Ok(path)
}

/// 将 Telluma Skill 写入 `~/.agents/skills/telluma/SKILL.md`。
pub fn install_codex_global_skill() -> Result<PathBuf, String> {
    let path = codex_global_skill_path().ok_or_else(|| "无法定位用户主目录".to_string())?;
    install_skill_to_path(&path)?;
    Ok(path)
}

/// 安全将 `[mcp_servers.telluma]` 合并写入 `<project>/.codex/config.toml`。
pub fn install_codex_project_mcp_config(
    project_dir: &Path,
    exe_path: &Path,
) -> Result<PathBuf, String> {
    let path = codex_project_mcp_config_path(project_dir);
    install_codex_mcp_config_to_path(&path, exe_path)?;
    Ok(path)
}

/// 将 Telluma MCP 合并写入通用项目级 `<project>/.mcp.json`。
pub fn install_generic_project_mcp_config(
    project_dir: &Path,
    exe_path: &Path,
) -> Result<PathBuf, String> {
    let path = generic_project_mcp_config_path(project_dir);
    install_mcp_config_to_path(&path, exe_path)?;
    Ok(path)
}

/// 将 Telluma Skill 安装到开放标准项目目录 `<project>/.agents/skills/telluma/SKILL.md`。
pub fn install_project_skill(project_dir: &Path) -> Result<PathBuf, String> {
    let path = standard_project_skill_path(project_dir);
    install_skill_to_path(&path)?;
    Ok(path)
}

/// 将 `[mcp_servers.telluma]` 区块安全更新/追加至指定 TOML 配置文件（保留原有注释与其他配置）。
pub fn install_codex_mcp_config_to_path(config_path: &Path, exe_path: &Path) -> Result<(), String> {
    let existing = if config_path.is_file() {
        fs::read_to_string(config_path).map_err(|e| format!("读取现有 config.toml 失败：{e}"))?
    } else {
        String::new()
    };

    let section = build_mcp_toml_snippet(exe_path);
    let mut out_lines: Vec<String> = Vec::new();
    let mut replaced = false;
    let mut skipping = false;

    for line in existing.lines() {
        let trimmed = line.trim();
        if skipping {
            // 遇到下一个 TOML table 头部时结束跳过
            if trimmed.starts_with('[') && trimmed.ends_with(']') {
                skipping = false;
                if !out_lines.last().is_some_and(|l| l.is_empty()) {
                    out_lines.push(String::new());
                }
                out_lines.push(line.to_string());
            }
            continue;
        }
        if is_codex_telluma_header(trimmed) {
            if !replaced {
                for s_line in section.lines() {
                    out_lines.push(s_line.to_string());
                }
                replaced = true;
            }
            skipping = true;
            continue;
        }
        out_lines.push(line.to_string());
    }

    if !replaced {
        while out_lines.last().is_some_and(|l| l.trim().is_empty()) {
            out_lines.pop();
        }
        if !out_lines.is_empty() {
            out_lines.push(String::new());
        }
        for s_line in section.lines() {
            out_lines.push(s_line.to_string());
        }
    }

    let mut final_content = out_lines.join("\n");
    if !final_content.ends_with('\n') {
        final_content.push('\n');
    }

    if let Some(parent) = config_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| format!("创建目录失败：{e}"))?;
    }
    let tmp = config_path.with_extension(format!("toml.{}.tmp", Uuid::new_v4()));
    fs::write(&tmp, final_content.as_bytes())
        .map_err(|e| format!("写入临时 TOML 失败：{e}"))?;
    fs::rename(&tmp, config_path).map_err(|e| format!("替换 config.toml 失败：{e}"))?;
    Ok(())
}

/// 将 `telluma` MCP 条目合并写入指定 JSON 配置文件路径（纯逻辑便于单测）。
pub fn install_mcp_config_to_path(config_path: &Path, exe_path: &Path) -> Result<(), String> {
    let mut root = if config_path.is_file() {
        let raw = fs::read_to_string(config_path)
            .map_err(|e| format!("读取现有配置文件失败：{e}"))?;
        if raw.trim().is_empty() {
            json!({})
        } else {
            serde_json::from_str::<Value>(&raw)
                .map_err(|e| format!("现有 MCP JSON 文件格式非法：{e}"))?
        }
    } else {
        json!({})
    };

    let Some(obj) = root.as_object_mut() else {
        return Err("MCP 配置文件根节点必须为 JSON 对象".to_string());
    };
    let servers = obj
        .entry("mcpServers".to_string())
        .or_insert_with(|| json!({}));
    let Some(servers_obj) = servers.as_object_mut() else {
        return Err("mcpServers 字段必须为 JSON 对象".to_string());
    };

    servers_obj.insert(
        "telluma".to_string(),
        json!({
            "command": exe_path.to_string_lossy(),
            "args": ["--mcp"]
        }),
    );

    if let Some(parent) = config_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| format!("创建目录失败：{e}"))?;
    }
    let formatted = serde_json::to_string_pretty(&root)
        .map_err(|e| format!("序列化 JSON 失败：{e}"))?;
    let tmp = config_path.with_extension(format!("json.{}.tmp", Uuid::new_v4()));
    fs::write(&tmp, format!("{formatted}\n").as_bytes())
        .map_err(|e| format!("写入临时文件失败：{e}"))?;
    fs::rename(&tmp, config_path).map_err(|e| format!("替换配置文件失败：{e}"))?;
    Ok(())
}

/// 将内嵌的 Telluma Skill 原子写入指定路径（便于单测）。
pub fn install_skill_to_path(skill_path: &Path) -> Result<(), String> {
    if let Some(parent) = skill_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| format!("创建 Skill 目录失败：{e}"))?;
    }
    let tmp = skill_path.with_extension(format!("md.{}.tmp", Uuid::new_v4()));
    fs::write(&tmp, TELLUMA_SKILL_MD.as_bytes())
        .map_err(|e| format!("写入 Skill 文件失败：{e}"))?;
    fs::rename(&tmp, skill_path).map_err(|e| format!("安装 Skill 失败：{e}"))?;
    Ok(())
}

// =============================================================================
// MCP stdio JSON-RPC 2.0 主循环
// =============================================================================

/// 运行 Telluma MCP stdio 服务端，逐行读取 JSON-RPC 2.0 请求并将响应写入 `stdout`。
pub fn run_stdio_server() {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());

    for line_res in stdin.lock().lines() {
        let Ok(line) = line_res else {
            break;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(reply) = handle_jsonrpc_line(trimmed) {
            if serde_json::to_writer(&mut out, &reply).is_err()
                || out.write_all(b"\n").is_err()
                || out.flush().is_err()
            {
                break;
            }
        }
    }
}

/// 处理单条 JSON-RPC 2.0 消息；通知类请求返回 `None`。
pub fn handle_jsonrpc_line(raw: &str) -> Option<Value> {
    let req: Value = match serde_json::from_str(raw) {
        Ok(v) => v,
        Err(err) => {
            return Some(jsonrpc_error(Value::Null, -32700, format!("JSON 解析失败: {err}")));
        }
    };

    let id = req.get("id").cloned();
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
    let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

    // JSON-RPC Notification（无 id）不回包
    if id.is_none() {
        return None;
    }
    let id = id.unwrap_or(Value::Null);

    match method {
        "initialize" => {
            let requested = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or(DEFAULT_PROTOCOL_VERSION);
            Some(jsonrpc_ok(
                id,
                json!({
                    "protocolVersion": requested,
                    "capabilities": {
                        "tools": { "listChanged": false }
                    },
                    "serverInfo": {
                        "name": "telluma",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }),
            ))
        }
        "ping" => Some(jsonrpc_ok(id, json!({}))),
        "tools/list" => Some(jsonrpc_ok(id, json!({ "tools": build_tools_schema() }))),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            let tool_res = dispatch_tool(name, args);
            match tool_res {
                Ok(payload) => {
                    let text = serde_json::to_string_pretty(&payload).unwrap_or_default();
                    Some(jsonrpc_ok(
                        id,
                        json!({
                            "content": [{ "type": "text", "text": text }],
                            "isError": false
                        }),
                    ))
                }
                Err(msg) => Some(jsonrpc_ok(
                    id,
                    json!({
                        "content": [{ "type": "text", "text": msg }],
                        "isError": true
                    }),
                )),
            }
        }
        other => Some(jsonrpc_error(id, -32601, format!("不支持的 MCP 方法: {other}"))),
    }
}

fn jsonrpc_ok(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    })
}

fn jsonrpc_error(id: Value, code: i64, message: String) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message
        }
    })
}

// =============================================================================
// 动态工具 Schema（直接读取当前 Template 枚举，永不过期）
// =============================================================================

fn build_tools_schema() -> Value {
    let beige = Template::for_id(TemplateId::Beige);
    let style_enum: Vec<&str> = beige.card_styles.iter().map(|s| s.id.as_str()).collect();
    let layout_enum: Vec<&str> = LayoutMode::ALL.iter().map(|m| m.as_str()).collect();
    let lang_enum = ["python", "typescript", "javascript", "rust", "shell", "json"];

    Value::Array(vec![
        json!({
            "name": "list_templates",
            "description": "查询当前 Telluma 支持的所有模板、每个模板下的可用卡片配色槽位（含色值与适用语义）、卡片类型、代码语言、自由元素、自动布局模式与 Markdown 语法。创建画布前建议先调用一次。",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }
        }),
        json!({
            "name": "list_recent_boards",
            "description": "列出 Telluma 最近打开的 .telluma 画布及未命名草稿（按最近使用/修改时间倒序）。当用户提到某个已有画布但未给出完整路径时，应优先调用此工具查找，无需全盘搜索文件系统。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "default": 20, "description": "最多返回条数（1~50，默认 20）" },
                    "query": { "type": "string", "description": "可选：按画布名称或路径子串过滤（不区分大小写）" },
                    "include_drafts": { "type": "boolean", "default": true, "description": "是否一并列出 Telluma 自动保存草稿目录中的 .telluma 文件" }
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": "create_board",
            "description": "一次性声明式创建完整的标准 .telluma 演示画布文件。使用简短语义 key 定义卡片、连线、分组框与播放步序，坐标 x/y 可完全省略，由 Telluma 内置 CoreText 测高与自动布局引擎防重叠排布。",
            "inputSchema": {
                "type": "object",
                "required": ["path", "nodes"],
                "properties": {
                    "path": { "type": "string", "description": "输出 .telluma 文件路径（推荐传入绝对路径，如当前项目目录下的 /path/to/project/xxx.telluma；支持 ~ 开头，自动创建缺失父目录并补全 .telluma 后缀）" },
                    "template": { "type": "string", "enum": ["beige"], "default": "beige" },
                    "layout": {
                        "type": "string",
                        "enum": layout_enum,
                        "default": "flow_horizontal",
                        "description": "自动布局模式：flow_horizontal（左到右叙事流）、flow_vertical（上到下分层流）、radial（第1步居中、360°放射扩散）、manual（保留手动坐标）"
                    },
                    "nodes": {
                        "type": "array",
                        "description": "卡片列表，每张卡声明唯一短 key（用于连线、分组与步序引用）",
                        "items": {
                            "type": "object",
                            "required": ["key", "kind"],
                            "properties": {
                                "key": { "type": "string" },
                                "kind": { "type": "string", "enum": ["text", "sticky", "code", "image"] },
                                "style": { "type": "string", "enum": style_enum, "description": "卡片样式槽位，可通过 list_templates 查看全部" },
                                "size": { "type": "string", "enum": ["s", "m", "l"], "description": "仅 text 卡片有效" },
                                "markdown": { "type": "string", "description": "text/sticky/image 卡片的 Markdown 正文" },
                                "lang": { "type": "string", "enum": lang_enum, "description": "仅 code 卡片有效" },
                                "code": { "type": "string", "description": "仅 code 卡片有效" },
                                "title": { "type": "string", "description": "code 卡片标题" },
                                "file": { "type": "string", "description": "code 卡片文件名" },
                                "line_numbers": { "type": "boolean", "description": "code 卡片是否显示行号" },
                                "image_path": { "type": "string", "description": "仅 image 卡片有效：本地图片绝对路径，将自动内嵌进 .telluma" },
                                "x": { "type": "number", "description": "可选：手动 X 坐标" },
                                "y": { "type": "number", "description": "可选：手动 Y 坐标" },
                                "w": { "type": "number", "description": "可选：自定义宽度（省略时按内容自动推荐）" },
                                "min_h": { "type": "number" },
                                "rotation": { "type": "number", "description": "可选旋转角度（便签默认 -1.8°）" }
                            }
                        }
                    },
                    "edges": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "required": ["from", "to"],
                            "properties": {
                                "from": { "type": "string", "description": "起点卡片 key" },
                                "to": { "type": "string", "description": "终点卡片 key" },
                                "label": { "type": "string", "description": "可选短标签（2~5字最佳）" },
                                "from_side": { "type": "string", "enum": ["auto", "top", "right", "bottom", "left"] },
                                "to_side": { "type": "string", "enum": ["auto", "top", "right", "bottom", "left"] }
                            }
                        }
                    },
                    "frees": {
                        "type": "array",
                        "description": "自由元素：分组框（支持 wrap_nodes 自动包裹）、自由标签（支持 above_node/below_node 锚定）、椭圆圈注（支持 around_node 锚定）",
                        "items": {
                            "type": "object",
                            "required": ["kind"],
                            "properties": {
                                "kind": { "type": "string", "enum": ["frame", "label", "ellipse"] },
                                "title": { "type": "string", "description": "frame 分组框标题" },
                                "text": { "type": "string", "description": "label 自由文字内容" },
                                "wrap_nodes": { "type": "array", "items": { "type": "string" }, "description": "frame 自动包裹的卡片 key 列表" },
                                "above_node": { "type": "string", "description": "label 自动锚定到指定卡片上方" },
                                "below_node": { "type": "string", "description": "label 自动锚定到指定卡片下方" },
                                "around_node": { "type": "string", "description": "ellipse 自动圈住指定卡片" },
                                "x": { "type": "number" },
                                "y": { "type": "number" },
                                "w": { "type": "number" },
                                "h": { "type": "number" }
                            }
                        }
                    },
                    "steps": {
                        "type": "array",
                        "description": "播放顺序：二维卡片 key 数组，同一步内的多张卡将同屏揭示。省略时按节点顺序一人一步。",
                        "items": { "type": "array", "items": { "type": "string" } }
                    },
                    "step_names": {
                        "type": "array",
                        "description": "可选：与 steps 对齐的自定义步骤可读名称（仅显示在编辑态播放顺序面板，空字符串回退到卡片自动提炼名）。",
                        "items": { "type": "string" }
                    },
                    "chapters": {
                        "type": "array",
                        "description": "可选：播放顺序父级章节分段列表（按 start_step 划分，配合 show_progress 在播放态顶部显示分段进度条）。",
                        "items": {
                            "type": "object",
                            "required": ["title", "start_step"],
                            "properties": {
                                "title": { "type": "string", "description": "章节名称（简短 2–8 字为佳）" },
                                "start_step": { "type": "integer", "minimum": 0, "description": "该章节起始的 0-based 步骤索引" }
                            }
                        }
                    },
                    "show_progress": {
                        "type": "boolean",
                        "description": "可选：是否在播放态顶部显示按章节分段的极简进度条（默认 false；严格要求存在有效章节时才显示）。"
                    }
                }
            }
        }),
        json!({
            "name": "inspect_board",
            "description": "读取已有 .telluma 画布文件，返回精简结构摘要（模板、节点 ID/类型/样式/位置/文案、连线、自由元素与当前播放步序）。",
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": {
                    "path": { "type": "string", "description": ".telluma 文件路径" }
                }
            }
        }),
        json!({
            "name": "edit_board",
            "description": "对已有 .telluma 画布做批量增量修改（增删改卡片、连线、自由元素与播放步序），可选在改完后重新自动布局。",
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": {
                    "path": { "type": "string", "description": ".telluma 文件路径" },
                    "add_nodes": { "type": "array", "items": { "type": "object" }, "description": "新增卡片（结构同 create_board.nodes）" },
                    "update_nodes": {
                        "type": "array",
                        "description": "按 node UUID 更新已有卡片字段",
                        "items": {
                            "type": "object",
                            "required": ["id"],
                            "properties": {
                                "id": { "type": "string" },
                                "style": { "type": "string", "enum": style_enum },
                                "size": { "type": "string", "enum": ["s", "m", "l"] },
                                "markdown": { "type": "string" },
                                "code": { "type": "string" },
                                "title": { "type": "string" },
                                "file": { "type": "string" },
                                "lang": { "type": "string", "enum": lang_enum },
                                "line_numbers": { "type": "boolean" },
                                "x": { "type": "number" },
                                "y": { "type": "number" },
                                "w": { "type": "number" }
                            }
                        }
                    },
                    "delete_nodes": { "type": "array", "items": { "type": "string" }, "description": "待删除的节点 UUID 列表（自动清理关联连线与步骤）" },
                    "add_edges": { "type": "array", "items": { "type": "object" }, "description": "新增连线（from/to 支持已有节点 UUID 或本次 add_nodes 的 key）" },
                    "delete_edges": { "type": "array", "items": { "type": "string" }, "description": "待删除连线 UUID 列表" },
                    "add_frees": { "type": "array", "items": { "type": "object" }, "description": "新增自由元素" },
                    "delete_frees": { "type": "array", "items": { "type": "string" }, "description": "待删除自由元素 UUID 列表" },
                    "set_steps": {
                        "type": "array",
                        "description": "可选：重新指定完整播放顺序（元素为节点 UUID 或本次 add_nodes 的 key）",
                        "items": { "type": "array", "items": { "type": "string" } }
                    },
                    "set_step_names": {
                        "type": "array",
                        "description": "可选：替换与步骤对齐的自定义步骤可读名称列表（传 [] 清空）",
                        "items": { "type": "string" }
                    },
                    "set_chapters": {
                        "type": "array",
                        "description": "可选：替换播放顺序父级章节分段列表（传 [] 清空全部章节）",
                        "items": {
                            "type": "object",
                            "required": ["title", "start_step"],
                            "properties": {
                                "title": { "type": "string" },
                                "start_step": { "type": "integer", "minimum": 0 }
                            }
                        }
                    },
                    "show_progress": {
                        "type": "boolean",
                        "description": "可选：开关播放态顶部章节进度条"
                    },
                    "relayout": { "type": "string", "enum": layout_enum, "description": "可选：修改完成后重新运行自动布局" }
                }
            }
        }),
        json!({
            "name": "relayout_board",
            "description": "对已有 .telluma 画布按指定布局模式（flow_horizontal / flow_vertical / radial）一键重新整理所有卡片与分组框。",
            "inputSchema": {
                "type": "object",
                "required": ["path", "layout"],
                "properties": {
                    "path": { "type": "string", "description": ".telluma 文件路径" },
                    "layout": { "type": "string", "enum": ["flow_horizontal", "flow_vertical", "radial"] }
                }
            }
        }),
        json!({
            "name": "export_html",
            "description": "将指定 .telluma 画布导出为单个离线播放模式 .html 演示文件（支持全屏、翻页笔、自由缩放平移与触屏手势）。",
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": {
                    "path": { "type": "string", "description": "源 .telluma 文件路径" },
                    "output_path": { "type": "string", "description": "可选输出 .html 绝对路径（支持 ~ 开头，自动创建父目录；省略时生成在同目录同名 .html）" },
                    "include_signature": { "type": "boolean", "default": true, "description": "是否包含本机全局署名快照" },
                    "open_in_browser": { "type": "boolean", "default": false, "description": "导出后是否在默认浏览器中打开" }
                }
            }
        }),
        json!({
            "name": "open_in_telluma",
            "description": "调用桌面 Telluma 应用打开指定 .telluma 画布，方便用户即时查看、微调或进入播放录屏。",
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": {
                    "path": { "type": "string", "description": ".telluma 文件路径" }
                }
            }
        }),
    ])
}

// =============================================================================
// 工具分发与实现
// =============================================================================

fn dispatch_tool(name: &str, args: Value) -> Result<Value, String> {
    match name {
        "list_templates" => tool_list_templates(),
        "list_recent_boards" => tool_list_recent_boards(args),
        "create_board" => tool_create_board(args),
        "inspect_board" => tool_inspect_board(args),
        "edit_board" => tool_edit_board(args),
        "relayout_board" => tool_relayout_board(args),
        "export_html" => tool_export_html(args),
        "open_in_telluma" => tool_open_in_telluma(args),
        other => Err(format!("未知工具: {other}")),
    }
}

#[derive(Deserialize, Default)]
struct ListRecentBoardsInput {
    #[serde(default = "default_recent_limit")]
    limit: usize,
    #[serde(default)]
    query: Option<String>,
    #[serde(default = "default_true_flag")]
    include_drafts: bool,
}

fn default_recent_limit() -> usize {
    20
}

fn default_true_flag() -> bool {
    true
}

fn file_modified_epoch_secs(path: &Path) -> u64 {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn canonical_key(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn tool_list_recent_boards(args: Value) -> Result<Value, String> {
    let input: ListRecentBoardsInput =
        serde_json::from_value(args).map_err(|e| format!("参数解析失败: {e}"))?;
    let limit = input.limit.clamp(1, 50);
    let query = input
        .query
        .as_deref()
        .map(str::trim)
        .filter(|q| !q.is_empty());
    Ok(collect_recent_boards(
        &settings_file_path(),
        &drafts_dir(),
        limit,
        query,
        input.include_drafts,
    ))
}

fn collect_recent_boards(
    settings_path: &Path,
    drafts_root: &Path,
    limit: usize,
    query: Option<&str>,
    include_drafts: bool,
) -> Value {
    let settings = AppSettings::load_from_path(settings_path);
    let q_lower = query.map(|q| q.to_lowercase());

    struct BoardItem {
        name: String,
        path: PathBuf,
        step_count: Option<usize>,
        last_opened_epoch_secs: u64,
        modified_epoch_secs: u64,
        source: &'static str,
    }

    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut items: Vec<BoardItem> = Vec::new();

    for entry in &settings.recent_files {
        if !entry.path.is_file() {
            continue;
        }
        if entry.is_draft && !include_drafts {
            continue;
        }
        let key = canonical_key(&entry.path);
        if !seen.insert(key) {
            continue;
        }
        let modified = file_modified_epoch_secs(&entry.path);
        items.push(BoardItem {
            name: entry.display_name(crate::i18n::Lang::Zh),
            path: entry.path.clone(),
            step_count: Some(entry.step_count),
            last_opened_epoch_secs: entry.last_opened_epoch_secs,
            modified_epoch_secs: modified,
            source: if entry.is_draft { "draft" } else { "recent" },
        });
    }

    if include_drafts && let Ok(rd) = fs::read_dir(drafts_root) {
        for entry in rd.flatten() {
            let path = entry.path();
            let is_telluma = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("telluma"));
            if !is_telluma || !path.is_file() {
                continue;
            }
            let key = canonical_key(&path);
            if !seen.insert(key) {
                continue;
            }
            let modified = file_modified_epoch_secs(&path);
            items.push(BoardItem {
                name: display_name_from_path(&path),
                path,
                step_count: None,
                last_opened_epoch_secs: 0,
                modified_epoch_secs: modified,
                source: "draft",
            });
        }
    }

    if let Some(q) = &q_lower {
        items.retain(|it| {
            it.name.to_lowercase().contains(q)
                || it.path.to_string_lossy().to_lowercase().contains(q)
        });
    }

    items.sort_by(|a, b| {
        let a_ts = a.last_opened_epoch_secs.max(a.modified_epoch_secs);
        let b_ts = b.last_opened_epoch_secs.max(b.modified_epoch_secs);
        b_ts.cmp(&a_ts).then_with(|| a.name.cmp(&b.name))
    });
    items.truncate(limit);

    let boards_json: Vec<Value> = items
        .iter()
        .map(|it| {
            json!({
                "name": it.name,
                "path": it.path.to_string_lossy(),
                "step_count": it.step_count,
                "last_opened_epoch_secs": it.last_opened_epoch_secs,
                "modified_epoch_secs": it.modified_epoch_secs,
                "source": it.source,
            })
        })
        .collect();

    let last_opened = settings
        .last_opened_path
        .as_ref()
        .filter(|p| p.is_file())
        .map(|p| p.to_string_lossy().to_string());

    json!({
        "last_opened_path": last_opened,
        "count": boards_json.len(),
        "boards": boards_json,
    })
}

fn hsla_to_hex(color: Hsla) -> String {
    let rgba: Rgba = color.into();
    format!(
        "#{:02X}{:02X}{:02X}",
        (rgba.r.clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgba.g.clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgba.b.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

fn style_recommended_use(id: &str) -> &'static str {
    match id {
        StyleId::DEFAULT_ID => "普通正文主卡（默认）",
        StyleId::SOFT_ID => "开场封面、导语或柔和总结卡",
        StyleId::DARK_ID => "核心转折、底层机制或对比主卡",
        StyleId::ACCENT_ID => "核心高潮 / 结论强调（整图建议最多 1~2 张）",
        StyleId::STICKY_ID => "便签卡：发问、钩子、金句或批注",
        StyleId::SAGE_ID => "低饱和绿：优点 / 成功 / 推荐方案 / 输出",
        StyleId::SKY_ID => "低饱和蓝：系统模块 / 架构组件 / 概念定义",
        StyleId::ROSE_ID => "低饱和红：风险 / 痛点 / 报错 / 反例警示",
        StyleId::LAVENDER_ID => "低饱和紫：AI / 提示词 / 进阶思考 / 外部工具",
        _ => "扩展样式",
    }
}

fn tool_list_templates() -> Result<Value, String> {
    let beige = Template::for_id(TemplateId::Beige);
    let styles: Vec<Value> = beige
        .card_styles
        .iter()
        .map(|s| {
            json!({
                "id": s.id.as_str(),
                "name": s.name,
                "bg": hsla_to_hex(s.bg),
                "text": hsla_to_hex(s.text),
                "tag": hsla_to_hex(s.tag),
                "body": hsla_to_hex(s.body),
                "radius": s.radius,
                "recommended_use": style_recommended_use(s.id.as_str())
            })
        })
        .collect();

    let layouts: Vec<Value> = LayoutMode::ALL
        .iter()
        .map(|m| {
            json!({
                "id": m.as_str(),
                "description": m.description()
            })
        })
        .collect();

    Ok(json!({
        "templates": [
            {
                "id": "beige",
                "name": beige.name,
                "canvas_bg": hsla_to_hex(beige.canvas_bg),
                "default_text_style": beige.default_text_style.as_str(),
                "default_sticky_style": beige.default_sticky_style.as_str(),
                "default_image_style": beige.default_image_style.as_str(),
                "card_styles": styles
            }
        ],
        "node_kinds": [
            { "kind": "text", "description": "Markdown 文本卡片，支持 size: s / m / l" },
            { "kind": "sticky", "description": "便签卡（默认淡黄 + 轻微倾斜），适合提问/金句" },
            { "kind": "code", "description": "深色语法高亮代码卡，支持 python/typescript/javascript/rust/shell/json" },
            { "kind": "image", "description": "图片卡（支持本地 image_path 内嵌 + 下方 Markdown 图注）" }
        ],
        "free_kinds": ["frame", "label", "ellipse"],
        "layout_modes": layouts,
        "markdown_syntax": {
            "blocks": [
                "> 眉标",
                "# 一级标题",
                "## 二级标题",
                "### 三级标题",
                "--- 分割线",
                "| 列一 | 列二 | + | --- | ---: | 轻量表格",
                "- 无序列表（支持行首 2 空格或 Tab 二级缩进，可与有序/待办混搭）",
                "1. 有序列表（支持二级缩进）",
                "- [ ] / - [x] 任务清单（支持二级缩进）"
            ],
            "inline": ["**加粗**", "*斜体*", "~~删除线~~", "==荧光高亮==", "`行内代码`", "[显示文字](https://...) 链接", "裸 https:// 网址自动识别"]
        }
    }))
}

#[derive(Deserialize)]
struct ChapterInput {
    title: String,
    start_step: usize,
}

#[derive(Deserialize)]
struct CreateBoardInput {
    path: String,
    #[serde(default)]
    template: TemplateId,
    #[serde(default)]
    layout: LayoutMode,
    nodes: Vec<NodeInput>,
    #[serde(default)]
    edges: Vec<EdgeInput>,
    #[serde(default)]
    frees: Vec<FreeInput>,
    #[serde(default)]
    steps: Option<Vec<Vec<String>>>,
    #[serde(default)]
    step_names: Vec<String>,
    #[serde(default)]
    chapters: Vec<ChapterInput>,
    #[serde(default)]
    show_progress: bool,
}

#[derive(Deserialize)]
struct NodeInput {
    key: String,
    kind: String,
    #[serde(default)]
    style: Option<String>,
    #[serde(default)]
    size: Option<TextSize>,
    #[serde(default)]
    markdown: Option<String>,
    #[serde(default)]
    lang: Option<CodeLang>,
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    file: Option<String>,
    #[serde(default)]
    line_numbers: Option<bool>,
    #[serde(default)]
    image_path: Option<String>,
    #[serde(default)]
    x: Option<f32>,
    #[serde(default)]
    y: Option<f32>,
    #[serde(default)]
    w: Option<f32>,
    #[serde(default)]
    min_h: Option<f32>,
    #[serde(default)]
    rotation: Option<f32>,
}

#[derive(Deserialize)]
struct EdgeInput {
    from: String,
    to: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    from_side: Side,
    #[serde(default)]
    to_side: Side,
}

#[derive(Deserialize)]
struct FreeInput {
    kind: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    wrap_nodes: Vec<String>,
    #[serde(default)]
    above_node: Option<String>,
    #[serde(default)]
    below_node: Option<String>,
    #[serde(default)]
    around_node: Option<String>,
    #[serde(default)]
    x: Option<f32>,
    #[serde(default)]
    y: Option<f32>,
    #[serde(default)]
    w: Option<f32>,
    #[serde(default)]
    h: Option<f32>,
}

fn tool_create_board(args: Value) -> Result<Value, String> {
    let input: CreateBoardInput =
        serde_json::from_value(args).map_err(|e| format!("参数解析失败: {e}"))?;
    if input.nodes.is_empty() {
        return Err("nodes 不能为空：至少需要 1 张卡片".to_string());
    }

    let target_path = ensure_telluma_extension(&expand_tilde(&input.path));
    let template = Template::for_id(input.template);
    let mut assets = AssetStore::new();
    let mut image_dims: HashMap<String, (u32, u32)> = HashMap::new();
    let mut key_to_id: HashMap<String, NodeId> = HashMap::new();
    let mut ordered_keys: Vec<String> = Vec::with_capacity(input.nodes.len());
    let mut nodes: Vec<Node> = Vec::with_capacity(input.nodes.len());

    for spec in &input.nodes {
        if spec.key.trim().is_empty() {
            return Err("每个节点都必须提供非空 key".to_string());
        }
        if key_to_id.contains_key(&spec.key) {
            return Err(format!("存在重复的节点 key: {}", spec.key));
        }
        let node = build_node_from_input(spec, &template, &mut assets, &mut image_dims)?;
        key_to_id.insert(spec.key.clone(), node.id);
        ordered_keys.push(spec.key.clone());
        nodes.push(node);
    }

    let mut edges = Vec::with_capacity(input.edges.len());
    for e in &input.edges {
        let from = *key_to_id
            .get(&e.from)
            .ok_or_else(|| format!("连线起点 key 不存在: {}", e.from))?;
        let to = *key_to_id
            .get(&e.to)
            .ok_or_else(|| format!("连线终点 key 不存在: {}", e.to))?;
        if from == to {
            return Err(format!("不允许自环连线: {}", e.from));
        }
        edges.push(Edge {
            id: EdgeId::new(),
            from,
            to,
            label: e.label.clone(),
            from_side: e.from_side,
            to_side: e.to_side,
        });
    }

    let mut frees = Vec::with_capacity(input.frees.len());
    let mut anchors = LayoutAnchors::default();
    for f in &input.frees {
        let free = build_free_from_input(f, &key_to_id, &mut anchors)?;
        frees.push(free);
    }

    let steps = build_steps_from_keys(input.steps, &ordered_keys, &key_to_id)?;
    let step_names = normalize_step_names(input.step_names, steps.len());
    let chapters = build_chapters_from_input(input.chapters, steps.len());

    let mut board = Board {
        version: BOARD_VERSION,
        template: input.template,
        nodes,
        frees,
        edges,
        steps,
        step_names,
        chapters,
        show_progress: input.show_progress,
        signature: CanvasSignature::default(),
    };

    let node_rects = apply_layout(&mut board, input.layout, &anchors, |n| {
        measure_node_height_accurate(n, &template, &image_dims)
    });

    board
        .validate()
        .map_err(|e| format!("画布校验未通过: {e}"))?;

    let edge_geos = compute_edges(&board, &node_rects);
    let thumb = render_board_thumbnail_png(&board, &node_rects, &edge_geos, &template);
    save_archive(&target_path, &board, &assets, thumb.as_deref())
        .map_err(|e| format!("写入 .telluma 失败: {e}"))?;

    let bounds = Rect::union_all(node_rects.values().copied()).unwrap_or_default();
    let id_map: HashMap<String, String> = key_to_id
        .into_iter()
        .map(|(k, v)| (k, v.to_string()))
        .collect();

    Ok(json!({
        "ok": true,
        "path": target_path.to_string_lossy(),
        "layout": input.layout.as_str(),
        "node_count": board.nodes.len(),
        "edge_count": board.edges.len(),
        "free_count": board.frees.len(),
        "step_count": board.steps.len(),
        "key_to_id": id_map,
        "bounds": { "x": bounds.x, "y": bounds.y, "w": bounds.w, "h": bounds.h }
    }))
}

fn tool_inspect_board(args: Value) -> Result<Value, String> {
    let raw_path = args
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| "缺少必需参数: path".to_string())?;
    let path = ensure_telluma_extension(&expand_tilde(raw_path));
    let archive = load_archive(&path).map_err(|e| format!("读取画布失败: {e}"))?;
    let board = &archive.board;

    let nodes: Vec<Value> = board
        .nodes
        .iter()
        .map(|n| {
            let (kind, preview) = match &n.content {
                NodeContent::Text { size, markdown } => (
                    format!("text({size:?})").to_lowercase(),
                    truncate_preview(markdown, 140),
                ),
                NodeContent::Sticky { markdown } => {
                    ("sticky".to_string(), truncate_preview(markdown, 140))
                }
                NodeContent::Image { asset, markdown, .. } => (
                    "image".to_string(),
                    format!(
                        "[{}] {}",
                        asset.as_deref().unwrap_or("无图"),
                        truncate_preview(markdown, 100)
                    ),
                ),
                NodeContent::Code {
                    lang, title, file, code, ..
                } => (
                    format!("code({})", lang.display_name()),
                    format!(
                        "{} {} ({} 行)",
                        title,
                        file,
                        code.split('\n').count()
                    )
                    .trim()
                    .to_string(),
                ),
            };
            json!({
                "id": n.id.to_string(),
                "kind": kind,
                "style": n.style.as_str(),
                "display_name": n.display_name(),
                "x": n.x,
                "y": n.y,
                "w": n.w,
                "preview": preview
            })
        })
        .collect();

    let edges: Vec<Value> = board
        .edges
        .iter()
        .map(|e| {
            json!({
                "id": e.id.to_string(),
                "from": e.from.to_string(),
                "to": e.to.to_string(),
                "label": e.label
            })
        })
        .collect();

    let frees: Vec<Value> = board
        .frees
        .iter()
        .map(|f| {
            let (kind, text) = match &f.content {
                FreeContent::Frame { title } => ("frame", title.as_str()),
                FreeContent::Label { text } => ("label", text.as_str()),
                FreeContent::Shape { .. } => ("ellipse", ""),
            };
            json!({
                "id": f.id.to_string(),
                "kind": kind,
                "text": text,
                "x": f.x,
                "y": f.y,
                "w": f.w,
                "h": f.h
            })
        })
        .collect();

    let steps: Vec<Vec<String>> = board
        .steps
        .iter()
        .map(|g| g.iter().map(|id| id.to_string()).collect())
        .collect();

    let chapters: Vec<Value> = board
        .chapters
        .iter()
        .map(|ch| {
            json!({
                "id": ch.id.to_string(),
                "title": ch.title,
                "start_step": ch.start_step
            })
        })
        .collect();

    Ok(json!({
        "path": path.to_string_lossy(),
        "template": "beige",
        "node_count": board.nodes.len(),
        "edge_count": board.edges.len(),
        "step_count": board.steps.len(),
        "show_progress": board.show_progress,
        "nodes": nodes,
        "edges": edges,
        "frees": frees,
        "steps": steps,
        "step_names": board.step_names,
        "chapters": chapters
    }))
}

#[derive(Deserialize)]
struct EditBoardInput {
    path: String,
    #[serde(default)]
    add_nodes: Vec<NodeInput>,
    #[serde(default)]
    update_nodes: Vec<UpdateNodeInput>,
    #[serde(default)]
    delete_nodes: Vec<String>,
    #[serde(default)]
    add_edges: Vec<EdgeInput>,
    #[serde(default)]
    delete_edges: Vec<String>,
    #[serde(default)]
    add_frees: Vec<FreeInput>,
    #[serde(default)]
    delete_frees: Vec<String>,
    #[serde(default)]
    set_steps: Option<Vec<Vec<String>>>,
    #[serde(default)]
    set_step_names: Option<Vec<String>>,
    #[serde(default)]
    set_chapters: Option<Vec<ChapterInput>>,
    #[serde(default)]
    show_progress: Option<bool>,
    #[serde(default)]
    relayout: Option<LayoutMode>,
}

#[derive(Deserialize)]
struct UpdateNodeInput {
    id: String,
    #[serde(default)]
    style: Option<String>,
    #[serde(default)]
    size: Option<TextSize>,
    #[serde(default)]
    markdown: Option<String>,
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    file: Option<String>,
    #[serde(default)]
    lang: Option<CodeLang>,
    #[serde(default)]
    line_numbers: Option<bool>,
    #[serde(default)]
    x: Option<f32>,
    #[serde(default)]
    y: Option<f32>,
    #[serde(default)]
    w: Option<f32>,
}

fn tool_edit_board(args: Value) -> Result<Value, String> {
    let input: EditBoardInput =
        serde_json::from_value(args).map_err(|e| format!("参数解析失败: {e}"))?;
    let path = ensure_telluma_extension(&expand_tilde(&input.path));
    let mut archive = load_archive(&path).map_err(|e| format!("读取画布失败: {e}"))?;
    let template = Template::for_id(archive.board.template);
    let mut image_dims: HashMap<String, (u32, u32)> = HashMap::new();

    // 1. 删除指定节点、连线、自由元素
    if !input.delete_nodes.is_empty() {
        let del: HashSet<NodeId> = input
            .delete_nodes
            .iter()
            .filter_map(|s| Uuid::parse_str(s).ok().map(NodeId))
            .collect();
        archive.board.nodes.retain(|n| !del.contains(&n.id));
        archive
            .board
            .edges
            .retain(|e| !del.contains(&e.from) && !del.contains(&e.to));
        for step in &mut archive.board.steps {
            step.retain(|id| !del.contains(id));
        }
        for idx in (0..archive.board.steps.len()).rev() {
            if archive.board.steps[idx].is_empty() {
                archive.board.steps.remove(idx);
                if idx < archive.board.step_names.len() {
                    archive.board.step_names.remove(idx);
                }
                for ch in &mut archive.board.chapters {
                    if ch.start_step > idx {
                        ch.start_step -= 1;
                    }
                }
            }
        }
        archive.board.step_names =
            normalize_step_names(archive.board.step_names.clone(), archive.board.steps.len());
    }
    if !input.delete_edges.is_empty() {
        let del: HashSet<EdgeId> = input
            .delete_edges
            .iter()
            .filter_map(|s| Uuid::parse_str(s).ok().map(EdgeId))
            .collect();
        archive.board.edges.retain(|e| !del.contains(&e.id));
    }
    if !input.delete_frees.is_empty() {
        let del: HashSet<FreeId> = input
            .delete_frees
            .iter()
            .filter_map(|s| Uuid::parse_str(s).ok().map(FreeId))
            .collect();
        archive.board.frees.retain(|f| !del.contains(&f.id));
    }

    // 2. 更新已有节点
    for upd in &input.update_nodes {
        let target_id = Uuid::parse_str(&upd.id)
            .map(NodeId)
            .map_err(|_| format!("非法节点 UUID: {}", upd.id))?;
        let node = archive
            .board
            .nodes
            .iter_mut()
            .find(|n| n.id == target_id)
            .ok_or_else(|| format!("节点不存在: {}", upd.id))?;
        if let Some(style) = &upd.style {
            node.style = StyleId::new(style.clone());
        }
        if let Some(x) = upd.x {
            node.x = x;
        }
        if let Some(y) = upd.y {
            node.y = y;
        }
        if let Some(w) = upd.w {
            node.w = w.max(120.0);
        }
        match &mut node.content {
            NodeContent::Text { size, markdown } => {
                if let Some(sz) = upd.size {
                    *size = sz;
                }
                if let Some(md) = &upd.markdown {
                    *markdown = md.clone();
                }
            }
            NodeContent::Sticky { markdown } | NodeContent::Image { markdown, .. } => {
                if let Some(md) = &upd.markdown {
                    *markdown = md.clone();
                }
            }
            NodeContent::Code {
                lang,
                code,
                title,
                file,
                line_numbers,
            } => {
                if let Some(l) = upd.lang {
                    *lang = l;
                }
                if let Some(c) = &upd.code {
                    *code = c.clone();
                }
                if let Some(t) = &upd.title {
                    *title = t.clone();
                }
                if let Some(f) = &upd.file {
                    *file = f.clone();
                }
                if let Some(ln) = upd.line_numbers {
                    *line_numbers = ln;
                }
            }
        }
    }

    // 3. 新增节点（默认放在现有画布右侧防重叠，若启用 relayout 会重新整理）
    let mut ref_map: HashMap<String, NodeId> = archive
        .board
        .nodes
        .iter()
        .map(|n| (n.id.to_string(), n.id))
        .collect();
    let mut added_ids: HashMap<String, String> = HashMap::new();
    let mut next_x = archive
        .board
        .nodes
        .iter()
        .map(|n| n.x + n.w)
        .fold(0.0_f32, f32::max)
        + 160.0;

    for spec in &input.add_nodes {
        let mut node =
            build_node_from_input(spec, &template, &mut archive.assets, &mut image_dims)?;
        if spec.x.is_none() {
            node.x = next_x.round();
            next_x += node.w + 160.0;
        }
        ref_map.insert(spec.key.clone(), node.id);
        ref_map.insert(node.id.to_string(), node.id);
        added_ids.insert(spec.key.clone(), node.id.to_string());
        if input.set_steps.is_none() {
            archive.board.steps.push(vec![node.id]);
        }
        archive.board.nodes.push(node);
    }

    // 4. 新增连线与自由元素
    for e in &input.add_edges {
        let from = resolve_node_ref(&e.from, &ref_map)?;
        let to = resolve_node_ref(&e.to, &ref_map)?;
        if from == to {
            return Err(format!("不允许自环连线: {}", e.from));
        }
        archive.board.edges.push(Edge {
            id: EdgeId::new(),
            from,
            to,
            label: e.label.clone(),
            from_side: e.from_side,
            to_side: e.to_side,
        });
    }

    let mut anchors = LayoutAnchors::default();
    for f in &input.add_frees {
        let free = build_free_from_input(f, &ref_map, &mut anchors)?;
        archive.board.frees.push(free);
    }

    // 5. 可选重设步骤顺序
    if let Some(step_refs) = input.set_steps {
        let mut steps = Vec::with_capacity(step_refs.len());
        let mut seen = HashSet::new();
        for group in step_refs {
            let mut ids = Vec::new();
            for item in group {
                let nid = resolve_node_ref(&item, &ref_map)?;
                if seen.insert(nid) {
                    ids.push(nid);
                }
            }
            if !ids.is_empty() {
                steps.push(ids);
            }
        }
        // 把未提及的现有节点补在末尾，满足 Board::validate 完整性
        for node in &archive.board.nodes {
            if seen.insert(node.id) {
                steps.push(vec![node.id]);
            }
        }
        archive.board.steps = steps;
        archive.board.step_names =
            normalize_step_names(archive.board.step_names.clone(), archive.board.steps.len());
        let step_len = archive.board.steps.len();
        for ch in &mut archive.board.chapters {
            ch.start_step = ch.start_step.min(step_len);
        }
    }

    if let Some(names) = input.set_step_names {
        archive.board.step_names = normalize_step_names(names, archive.board.steps.len());
    }
    if let Some(chapters) = input.set_chapters {
        archive.board.chapters = build_chapters_from_input(chapters, archive.board.steps.len());
    }
    if let Some(show) = input.show_progress {
        archive.board.show_progress = show;
    }

    // 6. 可选重排或应用新自由元素锚定
    let heights_before: HashMap<NodeId, f32> = archive
        .board
        .nodes
        .iter()
        .map(|n| (n.id, measure_node_height_accurate(n, &template, &image_dims)))
        .collect();
    if input.relayout.is_some() {
        for existing in infer_existing_frame_wraps(&archive.board, &heights_before) {
            if !anchors.frame_wraps.iter().any(|(fid, _)| *fid == existing.0) {
                anchors.frame_wraps.push(existing);
            }
        }
    }
    let layout_mode = input.relayout.unwrap_or(LayoutMode::Manual);
    let node_rects = apply_layout(&mut archive.board, layout_mode, &anchors, |n| {
        measure_node_height_accurate(n, &template, &image_dims)
    });

    archive
        .board
        .validate()
        .map_err(|e| format!("修改后画布校验失败: {e}"))?;
    let edge_geos = compute_edges(&archive.board, &node_rects);
    let thumb = render_board_thumbnail_png(&archive.board, &node_rects, &edge_geos, &template);
    save_archive(&path, &archive.board, &archive.assets, thumb.as_deref())
        .map_err(|e| format!("保存画布失败: {e}"))?;

    Ok(json!({
        "ok": true,
        "path": path.to_string_lossy(),
        "added_nodes": added_ids,
        "node_count": archive.board.nodes.len(),
        "edge_count": archive.board.edges.len(),
        "step_count": archive.board.steps.len()
    }))
}

fn tool_relayout_board(args: Value) -> Result<Value, String> {
    let raw_path = args
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| "缺少必需参数: path".to_string())?;
    let mode_val = args
        .get("layout")
        .cloned()
        .ok_or_else(|| "缺少必需参数: layout".to_string())?;
    let layout: LayoutMode =
        serde_json::from_value(mode_val).map_err(|e| format!("非法布局模式: {e}"))?;

    let path = ensure_telluma_extension(&expand_tilde(raw_path));
    let mut archive = load_archive(&path).map_err(|e| format!("读取画布失败: {e}"))?;
    let template = Template::for_id(archive.board.template);
    let image_dims = HashMap::new();

    let heights_before: HashMap<NodeId, f32> = archive
        .board
        .nodes
        .iter()
        .map(|n| (n.id, measure_node_height_accurate(n, &template, &image_dims)))
        .collect();
    let anchors = LayoutAnchors {
        frame_wraps: infer_existing_frame_wraps(&archive.board, &heights_before),
        ..Default::default()
    };

    let node_rects = apply_layout(&mut archive.board, layout, &anchors, |n| {
        measure_node_height_accurate(n, &template, &image_dims)
    });
    archive
        .board
        .validate()
        .map_err(|e| format!("重排后画布校验失败: {e}"))?;

    let edge_geos = compute_edges(&archive.board, &node_rects);
    let thumb = render_board_thumbnail_png(&archive.board, &node_rects, &edge_geos, &template);
    save_archive(&path, &archive.board, &archive.assets, thumb.as_deref())
        .map_err(|e| format!("保存画布失败: {e}"))?;

    Ok(json!({
        "ok": true,
        "path": path.to_string_lossy(),
        "layout": layout.as_str(),
        "node_count": archive.board.nodes.len()
    }))
}

fn tool_export_html(args: Value) -> Result<Value, String> {
    let raw_path = args
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| "缺少必需参数: path".to_string())?;
    let src_path = ensure_telluma_extension(&expand_tilde(raw_path));
    let archive = load_archive(&src_path).map_err(|e| format!("读取画布失败: {e}"))?;

    let out_path = match args.get("output_path").and_then(Value::as_str) {
        Some(p) if !p.trim().is_empty() => ensure_html_extension(&expand_tilde(p)),
        _ => src_path.with_extension("html"),
    };
    let include_signature = args
        .get("include_signature")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let open_in_browser = args
        .get("open_in_browser")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let settings = AppSettings::load_from_path(&settings_file_path());
    let lang = crate::i18n::Lang::resolve(settings.language, platform::system_language());
    let title = src_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_else(|| lang.html_default_title())
        .to_string();

    let options = HtmlExportOptions {
        title,
        include_signature,
        signature: Some(settings.signature),
        image_dims: HashMap::new(),
        accent_css: "#007AFF".to_string(),
        lang,
        theme_mode: None,
    };
    write_board_html(&out_path, &archive.board, &archive.assets, &options)
        .map_err(|e| format!("导出 HTML 失败: {e}"))?;

    if open_in_browser {
        platform::open_file_in_browser(&out_path);
    }

    Ok(json!({
        "ok": true,
        "source_path": src_path.to_string_lossy(),
        "output_path": out_path.to_string_lossy()
    }))
}

fn tool_open_in_telluma(args: Value) -> Result<Value, String> {
    let raw_path = args
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| "缺少必需参数: path".to_string())?;
    let path = ensure_telluma_extension(&expand_tilde(raw_path));
    if !path.is_file() {
        return Err(format!("文件不存在: {}", path.to_string_lossy()));
    }

    #[cfg(target_os = "macos")]
    {
        let status = std::process::Command::new("open")
            .args(["-a", "Telluma"])
            .arg(&path)
            .status();
        if !matches!(status, Ok(s) if s.success()) {
            let _ = std::process::Command::new("open").arg(&path).spawn();
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        platform::open_file_in_browser(&path);
    }

    Ok(json!({
        "ok": true,
        "opened": path.to_string_lossy()
    }))
}

// =============================================================================
// 内部节点构建与 CoreText 精确测高
// =============================================================================

fn build_node_from_input(
    spec: &NodeInput,
    template: &Template,
    assets: &mut AssetStore,
    image_dims: &mut HashMap<String, (u32, u32)>,
) -> Result<Node, String> {
    let (content, default_style, default_rot) = match spec.kind.as_str() {
        "text" => (
            NodeContent::Text {
                size: spec.size.unwrap_or(TextSize::M),
                markdown: spec.markdown.clone().unwrap_or_default(),
            },
            template.default_text_style.clone(),
            0.0,
        ),
        "sticky" => (
            NodeContent::Sticky {
                markdown: spec.markdown.clone().unwrap_or_default(),
            },
            template.default_sticky_style.clone(),
            -1.8,
        ),
        "code" => (
            NodeContent::Code {
                lang: spec.lang.unwrap_or(CodeLang::Python),
                code: spec.code.clone().unwrap_or_default(),
                title: spec.title.clone().unwrap_or_default(),
                file: spec.file.clone().unwrap_or_default(),
                line_numbers: spec.line_numbers.unwrap_or(true),
            },
            StyleId::dark(),
            0.0,
        ),
        "image" => {
            let asset_key = if let Some(raw_img) = spec.image_path.as_deref()
                && !raw_img.trim().is_empty()
            {
                let img_path = expand_tilde(raw_img);
                let bytes = fs::read(&img_path)
                    .map_err(|e| format!("读取本地图片失败 ({raw_img}): {e}"))?;
                let ext = img_path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("png");
                let key = assets.insert_bytes(bytes.clone(), ext);
                if let Ok(dims) = image::image_dimensions(&img_path) {
                    image_dims.insert(key.clone(), dims);
                }
                Some(key)
            } else {
                None
            };
            (
                NodeContent::Image {
                    asset: asset_key,
                    crop: None,
                    markdown: spec.markdown.clone().unwrap_or_default(),
                },
                template.default_image_style.clone(),
                0.0,
            )
        }
        other => return Err(format!("不支持的卡片类型 kind: {other}")),
    };

    let style = if spec.kind == "code" {
        StyleId::dark()
    } else if let Some(s) = &spec.style {
        template.card_style(&StyleId::new(s.clone())).id.clone()
    } else {
        default_style
    };

    let w = spec
        .w
        .unwrap_or_else(|| default_node_width(&content))
        .max(120.0);

    Ok(Node {
        id: NodeId::new(),
        x: spec.x.unwrap_or(0.0),
        y: spec.y.unwrap_or(0.0),
        w,
        min_h: spec.min_h.unwrap_or(0.0).max(0.0),
        rotation: spec.rotation.unwrap_or(default_rot),
        style,
        group_id: None,
        content,
    })
}

fn build_free_from_input(
    spec: &FreeInput,
    ref_map: &HashMap<String, NodeId>,
    anchors: &mut LayoutAnchors,
) -> Result<FreeElement, String> {
    let fid = FreeId::new();
    let (content, default_w, default_h) = match spec.kind.as_str() {
        "frame" => {
            if !spec.wrap_nodes.is_empty() {
                let mut ids = Vec::with_capacity(spec.wrap_nodes.len());
                for k in &spec.wrap_nodes {
                    ids.push(resolve_node_ref(k, ref_map)?);
                }
                anchors.frame_wraps.push((fid, ids));
            }
            (
                FreeContent::Frame {
                    title: spec.title.clone().unwrap_or_default(),
                },
                480.0,
                320.0,
            )
        }
        "label" => {
            if let Some(target) = &spec.above_node {
                let nid = resolve_node_ref(target, ref_map)?;
                anchors.label_anchors.push((fid, nid, true));
            } else if let Some(target) = &spec.below_node {
                let nid = resolve_node_ref(target, ref_map)?;
                anchors.label_anchors.push((fid, nid, false));
            }
            let text = spec.text.clone().unwrap_or_default();
            let est_w = (text.chars().count() as f32 * 34.0).max(120.0);
            (FreeContent::Label { text }, est_w, 44.0)
        }
        "ellipse" => {
            if let Some(target) = &spec.around_node {
                let nid = resolve_node_ref(target, ref_map)?;
                anchors.shape_anchors.push((fid, nid));
            }
            (
                FreeContent::Shape {
                    shape: ShapeKind::Ellipse,
                },
                240.0,
                160.0,
            )
        }
        other => return Err(format!("不支持的自由元素类型 kind: {other}")),
    };

    Ok(FreeElement {
        id: fid,
        x: spec.x.unwrap_or(0.0),
        y: spec.y.unwrap_or(0.0),
        w: spec.w.unwrap_or(default_w).max(20.0),
        h: spec.h.unwrap_or(default_h).max(20.0),
        group_id: None,
        content,
    })
}

fn normalize_step_names(mut names: Vec<String>, step_count: usize) -> Vec<String> {
    names.truncate(step_count);
    for name in &mut names {
        *name = name.trim().to_string();
    }
    while names.last().is_some_and(|s| s.is_empty()) {
        names.pop();
    }
    names
}

fn build_chapters_from_input(input: Vec<ChapterInput>, step_count: usize) -> Vec<Chapter> {
    let mut chapters: Vec<Chapter> = input
        .into_iter()
        .map(|c| Chapter {
            id: ChapterId::new(),
            title: c.title.trim().to_string(),
            start_step: c.start_step.min(step_count),
        })
        .collect();
    chapters.sort_by_key(|c| c.start_step);
    chapters
}

fn build_steps_from_keys(
    explicit: Option<Vec<Vec<String>>>,
    ordered_keys: &[String],
    key_to_id: &HashMap<String, NodeId>,
) -> Result<Vec<Vec<NodeId>>, String> {
    let Some(raw_steps) = explicit else {
        return Ok(ordered_keys.iter().map(|k| vec![key_to_id[k]]).collect());
    };
    let mut steps = Vec::with_capacity(raw_steps.len());
    let mut seen_any = HashSet::new();
    for group in raw_steps {
        let mut seen_in_group = HashSet::new();
        let mut ids = Vec::new();
        for key in group {
            let &nid = key_to_id
                .get(&key)
                .ok_or_else(|| format!("steps 中引用了不存在的节点 key: {key}"))?;
            if seen_in_group.insert(nid) {
                seen_any.insert(nid);
                ids.push(nid);
            }
        }
        if !ids.is_empty() {
            steps.push(ids);
        }
    }
    // 未显式列入 steps 的卡片自动追加在末尾，保证每张卡片均可播放
    for k in ordered_keys {
        let nid = key_to_id[k];
        if seen_any.insert(nid) {
            steps.push(vec![nid]);
        }
    }
    Ok(steps)
}

fn resolve_node_ref(key_or_uuid: &str, ref_map: &HashMap<String, NodeId>) -> Result<NodeId, String> {
    if let Some(&id) = ref_map.get(key_or_uuid) {
        return Ok(id);
    }
    Err(format!("找不到对应的节点 key 或 UUID: {key_or_uuid}"))
}

fn expand_tilde(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("~/")
        && let Some(home) = dirs::home_dir()
    {
        return home.join(rest);
    }
    if trimmed == "~"
        && let Some(home) = dirs::home_dir()
    {
        return home;
    }
    PathBuf::from(trimmed)
}

fn truncate_preview(s: &str, max_chars: usize) -> String {
    let compact: String = s.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" / ");
    if compact.chars().count() <= max_chars {
        compact
    } else {
        let mut out: String = compact.chars().take(max_chars).collect();
        out.push('…');
        out
    }
}

/// 在 macOS 上直接调用 CoreText 精确测高（与客户端 `card_cache.rs` 同度规），非 macOS 自动兜底估算。
fn measure_node_height_accurate(
    node: &Node,
    template: &Template,
    image_dims: &HashMap<String, (u32, u32)>,
) -> f32 {
    #[cfg(target_os = "macos")]
    {
        let content_h = match &node.content {
            NodeContent::Text { size, markdown } => {
                let m = &template.text_metrics;
                let preset = m.preset(*size);
                let inner_w = (node.w - preset.padding * 2.0).max(20.0);
                preset.padding * 2.0
                    + measure_markdown_coretext(
                        markdown,
                        inner_w,
                        m.tag_size,
                        preset.title_size,
                        600.0,
                        m.title_line_height,
                        preset.body_size,
                        m.body_line_height,
                        m.list_line_height,
                        m.block_gap,
                        m.list_item_gap,
                        m.list_number_width + m.list_number_gap,
                    )
            }
            NodeContent::Sticky { markdown } => {
                let m = &template.sticky_metrics;
                let tm = &template.text_metrics;
                let inner_w = (node.w - m.padding * 2.0).max(20.0);
                m.padding * 2.0
                    + measure_markdown_coretext(
                        markdown,
                        inner_w,
                        tm.tag_size,
                        m.title_size,
                        600.0,
                        m.title_line_height,
                        16.0,
                        1.5,
                        1.45,
                        m.block_gap,
                        6.0,
                        tm.list_number_width + tm.list_number_gap,
                    )
            }
            NodeContent::Image { asset, markdown, .. } => {
                let m = &template.image_metrics;
                let tm = &template.text_metrics;
                let inner_w = (node.w - m.padding * 2.0).max(20.0);
                let dims = asset.as_deref().and_then(|k| image_dims.get(k).copied());
                let img_h = match dims {
                    Some((iw, ih)) if iw > 0 && ih > 0 => {
                        (inner_w * (ih as f32 / iw as f32)).clamp(120.0, 960.0)
                    }
                    _ => m.image_height,
                };
                let md_h = measure_markdown_coretext(
                    markdown,
                    (inner_w - 12.0).max(20.0),
                    tm.tag_size,
                    m.caption_size,
                    600.0,
                    1.35,
                    m.sub_size,
                    1.4,
                    1.4,
                    5.0,
                    4.0,
                    22.0,
                );
                let meta_h = if md_h > 0.0 {
                    m.block_gap + md_h + 4.0
                } else {
                    0.0
                };
                m.padding * 2.0 + img_h + meta_h
            }
            NodeContent::Code { .. } => {
                return estimate_node_height(node, None);
            }
        };
        content_h.ceil().max(node.min_h).max(60.0)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = template;
        let dims = match &node.content {
            NodeContent::Image { asset, .. } => {
                asset.as_deref().and_then(|k| image_dims.get(k).copied())
            }
            _ => None,
        };
        estimate_node_height(node, dims)
    }
}

#[cfg(target_os = "macos")]
#[allow(clippy::too_many_arguments)]
fn measure_markdown_coretext(
    markdown: &str,
    inner_w: f32,
    tag_size: f32,
    title_size: f32,
    title_weight: f32,
    title_lh: f32,
    body_size: f32,
    body_lh: f32,
    list_lh: f32,
    block_gap: f32,
    list_gap: f32,
    item_x_off: f32,
) -> f32 {
    let mut y = 0.0_f32;
    let mut prev_is_list = false;
    let mut has_prev = false;
    let list_line_px = body_size * list_lh;

    let measure = |text: &str, size: f32, weight: f32, lh: f32, max_w: f32| -> f32 {
        platform::measure_text_block(&TextRasterSpec {
            text,
            mono: false,
            font_size: size,
            font_weight: weight,
            line_height: lh,
            color: [0.0, 0.0, 0.0, 1.0],
            max_width: Some(max_w),
            spans: &[],
            scale: 2.0,
        })
        .1
    };

    for block in parse_card_markdown(markdown) {
        let is_list = matches!(
            block,
            MarkdownBlock::BulletItem { .. }
                | MarkdownBlock::OrderedItem { .. }
                | MarkdownBlock::ChecklistItem { .. }
        );
        if has_prev {
            y += if is_list && prev_is_list {
                list_gap
            } else {
                block_gap
            };
        }
        match block {
            MarkdownBlock::Tag(t) => y += measure(&t, tag_size, 500.0, tag_size * 1.35, inner_w),
            MarkdownBlock::Heading1(t) => {
                y += measure(&t, title_size, title_weight, title_size * title_lh, inner_w)
            }
            MarkdownBlock::Heading2(t) => {
                let sz = (title_size * 0.78).max(body_size + 1.5);
                y += measure(&t, sz, title_weight, sz * title_lh, inner_w);
            }
            MarkdownBlock::Heading3(t) => {
                let sz = (title_size * 0.64).max(body_size + 1.0);
                y += measure(&t, sz, title_weight, sz * title_lh, inner_w);
            }
            MarkdownBlock::Divider => y += 8.0,
            MarkdownBlock::Table { headers, rows, .. } => {
                let col_count = headers.len().max(1);
                let col_w = ((inner_w - 12.0 * (col_count.saturating_sub(1) as f32))
                    / col_count as f32)
                    .max(24.0);
                let tbl_font = (body_size - 1.5).clamp(13.0, 16.5);
                let tbl_lh = tbl_font * 1.4;
                let head_h = headers
                    .iter()
                    .map(|c| {
                        let plain = crate::engine::parse_inline_markup(c).text;
                        measure(&plain, tbl_font, 600.0, tbl_lh, col_w)
                    })
                    .fold(tbl_lh, f32::max)
                    + 12.0;
                y += head_h;
                for row in &rows {
                    let row_h = row
                        .iter()
                        .take(col_count)
                        .map(|c| {
                            let plain = crate::engine::parse_inline_markup(c).text;
                            measure(&plain, tbl_font, 500.0, tbl_lh, col_w)
                        })
                        .fold(tbl_lh, f32::max)
                        + 16.0;
                    y += row_h;
                }
            }
            MarkdownBlock::Paragraph(t) => {
                let plain = crate::engine::parse_inline_markup(&t).text;
                y += measure(&plain, body_size, 500.0, body_size * body_lh, inner_w);
            }
            MarkdownBlock::BulletItem { indent, text: t }
            | MarkdownBlock::OrderedItem {
                indent, text: t, ..
            }
            | MarkdownBlock::ChecklistItem {
                indent, text: t, ..
            } => {
                let sub_indent = if indent > 0 { item_x_off } else { 0.0 };
                let row_item_w = (inner_w - sub_indent - item_x_off).max(20.0);
                let plain = crate::engine::parse_inline_markup(&t).text;
                let h = measure(&plain, body_size, 500.0, list_line_px, row_item_w);
                y += h.max(list_line_px);
            }
        }
        has_prev = true;
        prev_is_list = is_list;
    }
    y
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call_mcp(method: &str, params: Value) -> Value {
        let req = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": method,
            "params": params
        });
        handle_jsonrpc_line(&req.to_string()).expect("must return response")
    }

    fn call_tool_json(name: &str, arguments: Value) -> Value {
        let resp = call_mcp("tools/call", json!({ "name": name, "arguments": arguments }));
        let result = &resp["result"];
        assert_eq!(result["isError"], false, "tool {name} failed: {result}");
        let text = result["content"][0]["text"].as_str().unwrap();
        serde_json::from_str(text).expect("tool text must be json")
    }

    #[test]
    fn mcp_end_to_end_templates_create_inspect_edit_relayout_and_export() {
        // 1. initialize & tools/list
        let init = call_mcp("initialize", json!({ "protocolVersion": "2024-11-05" }));
        assert_eq!(init["result"]["serverInfo"]["name"], "telluma");

        let list = call_mcp("tools/list", json!({}));
        let tools = list["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 8);

        // 2. list_templates exposes all 9 beige styles & 4 layout modes dynamically
        let caps = call_tool_json("list_templates", json!({}));
        let styles = caps["templates"][0]["card_styles"].as_array().unwrap();
        assert_eq!(styles.len(), 9);
        let layouts = caps["layout_modes"].as_array().unwrap();
        assert_eq!(layouts.len(), 4);
        assert!(layouts.iter().any(|l| l["id"] == "radial"));

        // 3. create_board with radial 360° layout + wrapped frame
        let tmp_dir = std::env::temp_dir().join(format!("telluma-mcp-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp_dir).unwrap();
        let board_path = tmp_dir.join("radial-demo.telluma");

        let created = call_tool_json(
            "create_board",
            json!({
                "path": board_path.to_string_lossy(),
                "layout": "radial",
                "nodes": [
                    { "key": "core", "kind": "text", "size": "l", "style": "soft", "markdown": "# 核心主题\n360° 扩散" },
                    { "key": "a", "kind": "text", "style": "sage", "markdown": "# 优势\n- 快\n- 稳" },
                    { "key": "b", "kind": "text", "style": "sky", "markdown": "# 架构\n- 分层" },
                    { "key": "c", "kind": "text", "style": "rose", "markdown": "# 风险\n- 注意点" },
                    { "key": "d", "kind": "code", "lang": "rust", "title": "示例", "code": "fn main() {}" }
                ],
                "edges": [
                    { "from": "core", "to": "a", "label": "优势" },
                    { "from": "core", "to": "b", "label": "结构" },
                    { "from": "core", "to": "c", "label": "注意" },
                    { "from": "core", "to": "d", "label": "代码" }
                ],
                "frees": [
                    { "kind": "frame", "title": "代码区", "wrap_nodes": ["d"] }
                ],
                "steps": [["core"], ["a"], ["b"], ["c"], ["d"]],
                "step_names": ["核心开场", "优势拆解", "架构分层", "风险提示", "代码实战"],
                "chapters": [
                    { "title": "总览", "start_step": 0 },
                    { "title": "拆解与代码", "start_step": 1 }
                ],
                "show_progress": true
            }),
        );
        assert_eq!(created["node_count"], 5);
        assert_eq!(created["step_count"], 5);
        assert!(board_path.is_file());

        // 4. inspect_board
        let inspected = call_tool_json("inspect_board", json!({ "path": board_path.to_string_lossy() }));
        assert_eq!(inspected["node_count"], 5);
        assert_eq!(inspected["show_progress"], true);
        assert_eq!(inspected["chapters"].as_array().unwrap().len(), 2);
        assert_eq!(inspected["step_names"][0], "核心开场");

        // 5. edit_board (update text + add sticky + update chapters + relayout horizontal)
        let core_id = created["key_to_id"]["core"].as_str().unwrap().to_string();
        let edited = call_tool_json(
            "edit_board",
            json!({
                "path": board_path.to_string_lossy(),
                "update_nodes": [{ "id": core_id, "markdown": "# 核心主题（已更新）" }],
                "add_nodes": [{ "key": "note", "kind": "sticky", "markdown": "# 补充思考" }],
                "add_edges": [{ "from": core_id, "to": "note", "label": "延伸" }],
                "set_chapters": [
                    { "title": "背景", "start_step": 0 },
                    { "title": "实战", "start_step": 3 }
                ],
                "show_progress": true,
                "relayout": "flow_horizontal"
            }),
        );
        assert_eq!(edited["node_count"], 6);
        assert_eq!(edited["edge_count"], 5);

        // 6. relayout_board back to radial
        let relaid = call_tool_json(
            "relayout_board",
            json!({ "path": board_path.to_string_lossy(), "layout": "radial" }),
        );
        assert_eq!(relaid["layout"], "radial");

        // 7. export_html
        let html_path = tmp_dir.join("radial-demo.html");
        let exported = call_tool_json(
            "export_html",
            json!({
                "path": board_path.to_string_lossy(),
                "output_path": html_path.to_string_lossy(),
                "include_signature": false
            }),
        );
        assert_eq!(exported["ok"], true);
        let html = fs::read_to_string(&html_path).unwrap();
        assert!(html.contains("style-sage"));
        assert!(html.contains("核心主题（已更新）"));
        assert!(html.contains("id=\"chapter-progress\""));
        assert!(html.contains("实战"));

        // 8. Antigravity config merge preserves unrelated servers & skill install writes SKILL.md
        let cfg_path = tmp_dir.join("mcp_config.json");
        fs::write(&cfg_path, r#"{ "mcpServers": { "other": { "command": "foo" } } }"#).unwrap();
        install_mcp_config_to_path(&cfg_path, Path::new("/Applications/Telluma.app/Contents/MacOS/Telluma"))
            .unwrap();
        let merged: Value = serde_json::from_str(&fs::read_to_string(&cfg_path).unwrap()).unwrap();
        assert!(merged["mcpServers"]["other"].is_object());
        assert_eq!(
            merged["mcpServers"]["telluma"]["args"],
            json!(["--mcp"])
        );

        let skill_path = tmp_dir.join("skills/telluma/SKILL.md");
        install_skill_to_path(&skill_path).unwrap();
        assert!(fs::read_to_string(&skill_path).unwrap().contains("name: telluma"));

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn multi_client_project_and_toml_installers_preserve_existing_configs() {
        let tmp_dir = std::env::temp_dir().join(format!("telluma-agent-inst-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp_dir).unwrap();
        let exe = Path::new("/Applications/Telluma.app/Contents/MacOS/Telluma");

        // 1. Antigravity project plugin (.agents/plugins/telluma/)
        assert!(!is_antigravity_project_plugin_installed(&tmp_dir));
        let plugin_dir = install_antigravity_project_plugin(&tmp_dir, exe).unwrap();
        assert!(is_antigravity_project_plugin_installed(&tmp_dir));
        let plugin_manifest: Value =
            serde_json::from_str(&fs::read_to_string(plugin_dir.join("plugin.json")).unwrap())
                .unwrap();
        assert_eq!(plugin_manifest["name"], "telluma");
        assert!(is_json_mcp_installed_at(&plugin_dir.join("mcp_config.json")));

        // 2. Codex TOML upsert: preserves comments, top-level keys, sibling MCP sections, and updates in-place
        let codex_toml = codex_project_mcp_config_path(&tmp_dir);
        fs::create_dir_all(codex_toml.parent().unwrap()).unwrap();
        fs::write(
            &codex_toml,
            "# User comment\nmodel = \"o3\"\n\n[mcp_servers.other]\ncommand = \"npx\"\nargs = [\"-y\", \"foo\"]\n",
        )
        .unwrap();
        assert!(!is_codex_mcp_installed_at(&codex_toml));
        install_codex_project_mcp_config(&tmp_dir, exe).unwrap();
        assert!(is_codex_mcp_installed_at(&codex_toml));
        let raw_first = fs::read_to_string(&codex_toml).unwrap();
        assert!(raw_first.contains("# User comment"));
        assert!(raw_first.contains("[mcp_servers.other]"));
        assert!(raw_first.contains("[mcp_servers.telluma]"));
        assert!(raw_first.contains("args = [\"--mcp\"]"));

        // Updating again with a new path replaces existing section without duplication
        let new_exe = Path::new("/Users/dev/Telluma");
        install_codex_project_mcp_config(&tmp_dir, new_exe).unwrap();
        let raw_second = fs::read_to_string(&codex_toml).unwrap();
        assert_eq!(raw_second.matches("[mcp_servers.telluma]").count(), 1);
        assert!(raw_second.contains("/Users/dev/Telluma"));
        assert!(raw_second.contains("[mcp_servers.other]"));

        // 3. Generic project (.mcp.json + .agents/skills/telluma/SKILL.md)
        install_generic_project_mcp_config(&tmp_dir, exe).unwrap();
        install_project_skill(&tmp_dir).unwrap();
        assert!(is_json_mcp_installed_at(&generic_project_mcp_config_path(&tmp_dir)));
        assert!(standard_project_skill_path(&tmp_dir).is_file());

        // 4. Snippets & universal bootstrap prompt
        assert!(build_mcp_toml_snippet(exe).contains("[mcp_servers.telluma]"));
        assert_eq!(
            build_mcp_command_snippet(Path::new("/Applications/My App/Telluma")),
            "\"/Applications/My App/Telluma\" --mcp"
        );
        let prompt = build_agent_bootstrap_prompt(exe, Some(&tmp_dir));
        assert!(prompt.contains("Telluma --mcp") || prompt.contains("--mcp"));
        assert!(prompt.contains("name: telluma"));

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn list_recent_boards_returns_recent_and_drafts_sorted_and_filtered() {
        let tmp_dir = std::env::temp_dir().join(format!("telluma-recent-{}", Uuid::new_v4()));
        let drafts = tmp_dir.join("drafts");
        fs::create_dir_all(&drafts).unwrap();

        let board_a = tmp_dir.join("Architecture.telluma");
        let board_b = tmp_dir.join("Roadmap.telluma");
        let draft_c = drafts.join("未命名草稿.telluma");
        fs::write(&board_a, b"a").unwrap();
        fs::write(&board_b, b"b").unwrap();
        fs::write(&draft_c, b"c").unwrap();

        let mut settings = AppSettings::default();
        settings.last_opened_path = Some(board_a.clone());
        settings.recent_files.push(crate::model::RecentFileEntry {
            path: board_a.clone(),
            name: "Architecture".into(),
            last_opened_epoch_secs: 2_000_000_000,
            step_count: 6,
            is_draft: false,
        });
        settings.recent_files.push(crate::model::RecentFileEntry {
            path: board_b.clone(),
            name: "Roadmap".into(),
            last_opened_epoch_secs: 1_900_000_000,
            step_count: 4,
            is_draft: false,
        });
        let settings_path = tmp_dir.join("settings.json");
        settings.save_to_path(&settings_path).unwrap();

        let all = collect_recent_boards(&settings_path, &drafts, 20, None, true);
        assert_eq!(all["count"], 3);
        assert_eq!(all["last_opened_path"], board_a.to_string_lossy().as_ref());
        let boards = all["boards"].as_array().unwrap();
        assert_eq!(boards[0]["name"], "Architecture");
        assert_eq!(boards[0]["source"], "recent");
        assert_eq!(boards[0]["step_count"], 6);
        assert!(boards.iter().any(|b| b["source"] == "draft" && b["name"] == "未命名草稿"));

        // Filter by query (case-insensitive)
        let filtered = collect_recent_boards(&settings_path, &drafts, 20, Some("road"), true);
        assert_eq!(filtered["count"], 1);
        assert_eq!(filtered["boards"][0]["name"], "Roadmap");

        // Exclude drafts
        let no_drafts = collect_recent_boards(&settings_path, &drafts, 20, None, false);
        assert_eq!(no_drafts["count"], 2);

        let _ = fs::remove_dir_all(&tmp_dir);
    }
}
