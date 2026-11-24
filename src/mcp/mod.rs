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


mod installer;
mod measure;
mod schema;
mod tools;

pub use installer::*;
use measure::*;
use schema::*;
use tools::*;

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
    save_archive, settings_file_path, sniff_image_dimensions, write_board_html,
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
pub const TELLUMA_SKILL_MD: &str = include_str!("../../skills/telluma/SKILL.md");

const DEFAULT_PROTOCOL_VERSION: &str = "2024-11-05";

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

    #[test]
    fn mcp_image_dimension_sniffing_preserves_tall_jpeg_height_across_relayout() {
        let tmp_dir = std::env::temp_dir().join(format!("telluma-mcp-img-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp_dir).unwrap();

        // Synthetic minimal JPEG (400x800 tall portrait) — `image` crate only has PNG feature,
        // so this verifies our header sniffer handles non-PNG formats across create + relayout.
        let mut jpg = vec![0xff, 0xd8, 0xff, 0xc0, 0x00, 0x0b, 0x08];
        jpg.extend_from_slice(&800u16.to_be_bytes());
        jpg.extend_from_slice(&400u16.to_be_bytes());
        jpg.extend_from_slice(&[0x03, 0x01, 0x11, 0x00, 0xff, 0xd9]);
        let jpg_path = tmp_dir.join("tall.jpg");
        fs::write(&jpg_path, &jpg).unwrap();

        let board_path = tmp_dir.join("img_board.telluma");
        let created = tool_create_board(json!({
            "path": board_path.to_string_lossy(),
            "layout": "flow_vertical",
            "nodes": [
                {
                    "key": "img",
                    "kind": "image",
                    "w": 360.0,
                    "image_path": jpg_path.to_string_lossy(),
                    "markdown": "Portrait screenshot"
                },
                {
                    "key": "below",
                    "kind": "text",
                    "markdown": "# Follow-up"
                }
            ],
            "steps": [["img"], ["below"]]
        }))
        .expect("create board with jpeg");
        assert_eq!(created["ok"], true);

        let before = load_archive(&board_path).unwrap();
        let y_below_before = before.board.nodes[1].y;
        // Portrait 400x800 inside 360px card is much taller than default 188px slot.
        assert!(
            y_below_before > 420.0,
            "expected portrait JPEG height to push next vertical step down, got y={y_below_before}"
        );

        let relayout = tool_relayout_board(json!({
            "path": board_path.to_string_lossy(),
            "layout": "flow_vertical"
        }))
        .expect("relayout board");
        assert_eq!(relayout["ok"], true);

        let after = load_archive(&board_path).unwrap();
        let y_below_after = after.board.nodes[1].y;
        assert!(
            (y_below_after - y_below_before).abs() < 1.0,
            "relayout must retain exact portrait JPEG height: before={y_below_before}, after={y_below_after}"
        );

        let _ = fs::remove_dir_all(&tmp_dir);
    }
}
