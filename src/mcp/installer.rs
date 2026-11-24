//! 多客户端 Agent 接入辅助（Antigravity / Codex / 通用标准，供设置窗口共用）。

use super::*;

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

/// 按当前界面语言生成通用 Agent 自动配置指令（包含完整 `SKILL.md` 与 `references/styles/*.md`）。
pub fn build_agent_bootstrap_prompt_for(
    exe_path: &Path,
    project_dir: Option<&Path>,
    lang: crate::i18n::Lang,
) -> String {
    let exe_str = exe_path.to_string_lossy();
    let mut files_bundle = String::new();
    for &(rel_path, content) in TELLUMA_SKILL_FILES {
        files_bundle.push_str(&format!("\n#### `{rel_path}`\n```markdown\n{content}```\n"));
    }
    match lang {
        crate::i18n::Lang::Zh => {
            let scope_desc = match project_dir {
                Some(dir) => format!("当前项目目录（`{}`）", dir.display()),
                None => "当前 Agent 环境（优先写入当前项目；若不支持项目级 MCP 则写入全局配置）"
                    .to_string(),
            };
            format!(
                "请按照你当前 Agent 客户端的官方配置规范，为我在{scope_desc}中接入 Telluma MCP 服务并安装 Telluma 创作 Skill 目录：\n\
\n\
1. **配置 Telluma stdio MCP 服务**（服务名 `telluma`）：\n\
   - `command`: `{exe_str}`\n\
   - `args`: `[\"--mcp\"]`\n\
   - 合并写入现有 MCP 配置，保留其余已有服务。\n\
\n\
2. **安装 Telluma Skill 目录**（例如 `.agents/skills/telluma/` 或客户端全局 skills 目录下的 `telluma/`，若 `references/styles/` 中已有用户自定义风格文件请务必保留）：\n\
{files_bundle}\n\
配置完成后，请告诉我写入的文件路径，并提示我是否需要刷新或重启 MCP 生效。"
            )
        }
        crate::i18n::Lang::En => {
            let scope_desc = match project_dir {
                Some(dir) => format!("this project directory (`{}`)", dir.display()),
                None => "my current agent environment (preferring project-level config, or global config if project-level MCP is unsupported)".to_string(),
            };
            format!(
                "Following your agent client's official configuration conventions, please set up the Telluma MCP server and install the Telluma authoring Skill directory for {scope_desc}:\n\
\n\
1. **Configure the Telluma stdio MCP server** (server name: `telluma`):\n\
   - `command`: `{exe_str}`\n\
   - `args`: `[\"--mcp\"]`\n\
   - Merge into existing MCP config while preserving all other servers.\n\
\n\
2. **Install the Telluma Skill directory** (e.g. `.agents/skills/telluma/` or `telluma/` inside your client's global skills directory; preserve any existing user-created files under `references/styles/`):\n\
{files_bundle}\n\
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

/// 将内嵌的完整 Telluma Skill 目录（`SKILL.md` + `references/styles/*.md`）原子写入目标位置。
///
/// 传入路径仍为 `.../telluma/SKILL.md` 保持调用方简洁；仅更新官方内置文件，
/// **绝不删除或覆盖用户在 `references/styles/` 下新增的自定义风格 `.md` 文件**。
pub fn install_skill_to_path(skill_path: &Path) -> Result<(), String> {
    let skill_dir = skill_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(skill_dir).map_err(|e| format!("创建 Skill 目录失败：{e}"))?;

    for &(rel_path, content) in TELLUMA_SKILL_FILES {
        let dest = if rel_path == "SKILL.md" {
            skill_path.to_path_buf()
        } else {
            skill_dir.join(rel_path)
        };
        if let Some(parent) = dest.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|e| format!("创建 Skill 子目录失败：{e}"))?;
        }
        let tmp = dest.with_extension(format!("md.{}.tmp", Uuid::new_v4()));
        fs::write(&tmp, content.as_bytes()).map_err(|e| format!("写入 Skill 文件失败：{e}"))?;
        fs::rename(&tmp, &dest).map_err(|e| format!("安装 Skill 失败：{e}"))?;
    }
    Ok(())
}

