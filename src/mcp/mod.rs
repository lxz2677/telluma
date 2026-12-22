//! Telluma 内置 MCP（Model Context Protocol）标准 stdio 服务端与 Agent 接入工具。
//!
//! 通过 `Telluma --mcp` 启动，无需初始化任何 GUI 窗口，直接复用 Telluma 自身的
//! `model/`、`engine/`（自动布局、校验、ZIP 归档、HTML 导出）、CoreText 精确测高与
//! 缩略图生成器，向 Antigravity / Codex / DeepSeek Harness / Claude Code 等外部 Agent 提供 9 个语义化工具：
//!
//! 1. `list_templates`     — 动态查询当前模板、卡片/小组件类型、配色槽位、代码语言与布局模式
//! 2. `list_recent_boards` — 查询最近打开画布与草稿列表
//! 3. `create_board`       — 声明式一键创建标准 `.telluma` 画布（支持二维布局、单步构图、分组与讲稿）
//! 4. `inspect_board`      — 读取已有 `.telluma` 画布摘要、实测卡片高度 `h` 或完整内容
//! 5. `edit_board`         — 对已有 `.telluma` 画布做批量增量增删改（卡片/连线/自由元素/编组/步序/模板）
//! 6. `relayout_board`     — 对已有 `.telluma` 画布重新运行二维/放射/线性自动布局
//! 7. `render_preview`     — 离屏渲染全图或指定步骤的真实高清 PNG 预览
//! 8. `export_html`        — 将 `.telluma` 直接导出为单文件离线播放 `.html`（支持初始深浅主题与讲稿）
//! 9. `open_in_telluma`    — 在桌面 Telluma 客户端中打开或热更新画布供人工微调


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
    AssetStore, HtmlExportOptions, LayoutAnchors, LayoutMode, Rect, StepArrange, StepDirection,
    StepLayoutSpec, apply_layout, compute_edges, default_node_width_with_image,
    display_name_from_path, drafts_dir, encode_base64, ensure_html_extension,
    ensure_telluma_extension, estimate_node_height, infer_existing_frame_wraps,
    is_supported_video_path, load_archive, min_node_height_floor, recommended_video_card_width,
    save_archive, settings_file_path, sniff_image_dimensions, write_board_html,
};
use crate::model::{
    AppSettings, BOARD_VERSION, BarItem, Board, CanvasSignature, CardSurface, Chapter, ChapterId,
    CodeLang, Edge, EdgeId, FreeContent, FreeElement, FreeId, ImageFrame, MarkdownBlock, Node,
    NodeContent, NodeId, ShapeKind, Side, StyleId, TemplateId, TextAlign, TextSize, ThemeMode,
    VideoFrame, VideoPlayback, VideoSpeed, is_video_trimmed, normalize_video_trim,
    parse_card_markdown, video_poster_target_ms,
};
use crate::platform::{self, TextRasterSpec};
use crate::theme::Template;
use crate::ui::thumbnail::{
    PreviewAspect, PreviewMode, render_board_preview_png, render_board_thumbnail_png,
};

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
                Ok(reply) => {
                    let text = serde_json::to_string_pretty(&reply.json).unwrap_or_default();
                    let mut content = vec![json!({ "type": "text", "text": text })];
                    if let Some(png_bytes) = reply.png_image {
                        content.push(json!({
                            "type": "image",
                            "data": encode_base64(&png_bytes),
                            "mimeType": "image/png"
                        }));
                    }
                    Some(jsonrpc_ok(
                        id,
                        json!({
                            "content": content,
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
        assert_eq!(tools.len(), 9);

        // 2. list_templates exposes all 9 beige styles, 6 layout modes, 7 step_arranges & 8 step_directions
        let caps = call_tool_json("list_templates", json!({}));
        let styles = caps["templates"][0]["card_styles"].as_array().unwrap();
        assert_eq!(styles.len(), 9);
        let layouts = caps["layout_modes"].as_array().unwrap();
        assert_eq!(layouts.len(), 6);
        assert!(layouts.iter().any(|l| l["id"] == "story_map"));
        assert!(layouts.iter().any(|l| l["id"] == "chapter_map"));
        assert!(layouts.iter().any(|l| l["id"] == "radial"));
        assert_eq!(caps["step_arranges"].as_array().unwrap().len(), 7);
        assert_eq!(caps["step_directions"].as_array().unwrap().len(), 8);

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

        // 8. Antigravity config merge preserves unrelated servers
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

        // 3. Generic project (.mcp.json)
        install_generic_project_mcp_config(&tmp_dir, exe).unwrap();
        assert!(is_json_mcp_installed_at(&generic_project_mcp_config_path(&tmp_dir)));

        // 4. Snippets & universal bootstrap prompt (decoupled skills.sh command)
        assert!(build_mcp_toml_snippet(exe).contains("[mcp_servers.telluma]"));
        assert_eq!(
            build_mcp_command_snippet(Path::new("/Applications/My App/Telluma")),
            "\"/Applications/My App/Telluma\" --mcp"
        );
        let prompt = build_agent_bootstrap_prompt(exe, Some(&tmp_dir));
        assert!(prompt.contains("--mcp"));
        assert!(prompt.contains("npx skills add lxz2677/telluma-skills"));
        assert!(!prompt.contains("npx skills add lxz2677/telluma-skills -g"));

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

    #[test]
    fn mcp_revisit_steps_full_inspect_update_frees_edges_image_lock_groups_and_theme_export() {
        // 1. Dynamic frame style enum in tools/list schema matches Template::frame_styles
        let list = call_mcp("tools/list", json!({}));
        let tools = list["result"]["tools"].as_array().unwrap();
        let create_schema = tools.iter().find(|t| t["name"] == "create_board").unwrap();
        let frame_enum = create_schema["inputSchema"]["properties"]["frees"]["items"]["properties"]
            ["style"]["enum"]
            .as_array()
            .unwrap();
        let beige = Template::for_id(TemplateId::Beige);
        assert_eq!(frame_enum.len(), beige.frame_styles.len());
        assert!(frame_enum.iter().any(|v| v == "lavender"));

        let tmp_dir = std::env::temp_dir().join(format!("telluma-mcp-v2-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp_dir).unwrap();
        let board_path = tmp_dir.join("upgrades.telluma");

        // Synthetic minimal JPEG (320x240)
        let mut jpg = vec![0xff, 0xd8, 0xff, 0xc0, 0x00, 0x0b, 0x08];
        jpg.extend_from_slice(&240u16.to_be_bytes());
        jpg.extend_from_slice(&320u16.to_be_bytes());
        jpg.extend_from_slice(&[0x03, 0x01, 0x11, 0x00, 0xff, 0xd9]);
        let jpg_path = tmp_dir.join("sample.jpg");
        fs::write(&jpg_path, &jpg).unwrap();

        let long_md = format!("# 总览标题\n{}", "超长正文内容用于测试完整读取不会被截断。".repeat(12));

        // 2. create_board with keyed frame, lock_groups, and revisit step
        let created = call_tool_json(
            "create_board",
            json!({
                "path": board_path.to_string_lossy(),
                "layout": "flow_horizontal",
                "nodes": [
                    { "key": "overview", "kind": "text", "markdown": long_md },
                    { "key": "code", "kind": "code", "lang": "rust", "title": "核心函数", "file": "main.rs", "code": "fn hello() {\n    println!(\"hi\");\n}" },
                    { "key": "pic", "kind": "image", "markdown": "等待插图" }
                ],
                "edges": [
                    { "from": "overview", "to": "code", "label": "实现" }
                ],
                "frees": [
                    { "key": "zone_a", "kind": "frame", "title": "核心区", "style": "sky", "wrap_nodes": ["overview"] }
                ],
                "lock_groups": [
                    ["zone_a", "overview"]
                ],
                "steps": [["overview"], ["code"], ["pic"], ["overview"]],
                "step_notes": ["先给观众看一眼全局图。", "接着切进核心代码。", "", "最后回到全局收尾。"]
            }),
        );
        assert_eq!(created["step_count"], 4);
        assert!(created["free_key_to_id"]["zone_a"].is_string());

        let overview_id = created["key_to_id"]["overview"].as_str().unwrap().to_string();
        let code_id = created["key_to_id"]["code"].as_str().unwrap().to_string();
        let pic_id = created["key_to_id"]["pic"].as_str().unwrap().to_string();
        let frame_id = created["free_key_to_id"]["zone_a"].as_str().unwrap().to_string();

        // 3. inspect_board compact vs include_full_content=true
        let compact = call_tool_json("inspect_board", json!({ "path": board_path.to_string_lossy() }));
        assert!(compact["nodes"][0].get("markdown").is_none());
        assert!(compact["nodes"][0]["group_id"].is_string());
        assert_eq!(compact["nodes"][0]["group_id"], compact["frees"][0]["group_id"]);
        assert_eq!(compact["step_notes"][0], "先给观众看一眼全局图。");
        assert_eq!(compact["step_notes"][3], "最后回到全局收尾。");
        let edge_id = compact["edges"][0]["id"].as_str().unwrap().to_string();

        let full = call_tool_json(
            "inspect_board",
            json!({ "path": board_path.to_string_lossy(), "include_full_content": true }),
        );
        assert_eq!(full["nodes"][0]["markdown"].as_str().unwrap(), long_md);
        assert!(full["nodes"][1]["code"].as_str().unwrap().contains("println!"));
        assert_eq!(full["nodes"][1]["file"], "main.rs");
        assert_eq!(full["nodes"][1]["line_numbers"], true);
        assert_eq!(full["edges"][0]["from_side"], "auto");

        // 4. edit_board: update_frees + update_edges + update_nodes.image_path + unlock_items + revisit set_steps
        let edited = call_tool_json(
            "edit_board",
            json!({
                "path": board_path.to_string_lossy(),
                "update_nodes": [
                    { "id": pic_id, "image_path": jpg_path.to_string_lossy(), "markdown": "已插图" }
                ],
                "update_edges": [
                    { "id": edge_id, "label": "深入源码", "from_side": "right", "to_side": "left" }
                ],
                "update_frees": [
                    { "id": frame_id, "title": "总览分区", "style": "sage" }
                ],
                "unlock_items": [frame_id],
                "set_steps": [[overview_id], [code_id, pic_id], [overview_id]],
                "set_step_notes": ["开场总览讲稿", "代码与插图合并讲解", "回到总览总结"]
            }),
        );
        assert_eq!(edited["step_count"], 3, "set_steps must preserve revisit occurrence");

        let after_edit = call_tool_json(
            "inspect_board",
            json!({ "path": board_path.to_string_lossy(), "include_full_content": true }),
        );
        assert_eq!(after_edit["steps"].as_array().unwrap().len(), 3);
        assert_eq!(after_edit["steps"][0][0], overview_id);
        assert_eq!(after_edit["steps"][2][0], overview_id);
        assert_eq!(after_edit["step_notes"][1], "代码与插图合并讲解");
        assert_eq!(after_edit["edges"][0]["label"], "深入源码");
        assert_eq!(after_edit["edges"][0]["from_side"], "right");
        assert_eq!(after_edit["edges"][0]["to_side"], "left");
        assert_eq!(after_edit["frees"][0]["text"], "总览分区");
        assert_eq!(after_edit["frees"][0]["style"], "sage");
        // Unlocking one of 2 members must also prune the singleton group on the remaining member
        assert!(after_edit["frees"][0].get("group_id").is_none());
        assert!(after_edit["nodes"][0].get("group_id").is_none());
        // Image card now has an embedded asset
        assert!(after_edit["nodes"][2]["asset"].as_str().unwrap().starts_with("assets/"));

        // 5. export_html with theme_mode: "dark"
        let html_path = tmp_dir.join("dark.html");
        let exported = call_tool_json(
            "export_html",
            json!({
                "path": board_path.to_string_lossy(),
                "output_path": html_path.to_string_lossy(),
                "include_signature": false,
                "theme_mode": "dark"
            }),
        );
        assert_eq!(exported["theme_mode"], "dark");
        let html = fs::read_to_string(&html_path).unwrap();
        assert!(html.contains("data-theme=\"dark\""));

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn mcp_create_inspect_edit_supports_surface_align_frame_and_rotation() {
        let tmp_dir = std::env::temp_dir().join(format!("telluma-mcp-d1a1-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp_dir).unwrap();
        let board_path = tmp_dir.join("d1a1.telluma");

        let created = call_tool_json(
            "create_board",
            json!({
                "path": board_path.to_string_lossy(),
                "nodes": [
                    {
                        "key": "hero",
                        "kind": "text",
                        "size": "l",
                        "style": "accent",
                        "surface": "plain",
                        "align": "center",
                        "markdown": "# 裸排居中大标题"
                    },
                    {
                        "key": "shot",
                        "kind": "image",
                        "frame": "window",
                        "rotation": -2.5,
                        "markdown": "# 窗口截图"
                    }
                ]
            }),
        );
        let hero_id = created["key_to_id"]["hero"].as_str().unwrap().to_string();
        let shot_id = created["key_to_id"]["shot"].as_str().unwrap().to_string();

        let inspected = call_tool_json(
            "inspect_board",
            json!({ "path": board_path.to_string_lossy() }),
        );
        assert_eq!(inspected["nodes"][0]["surface"], "plain");
        assert_eq!(inspected["nodes"][0]["align"], "center");
        assert_eq!(inspected["nodes"][1]["frame"], "window");
        assert_eq!(inspected["nodes"][1]["rotation"], -2.5);

        let _ = call_tool_json(
            "edit_board",
            json!({
                "path": board_path.to_string_lossy(),
                "update_nodes": [
                    { "id": hero_id, "surface": "callout", "align": "left", "rotation": 2.5 },
                    { "id": shot_id, "frame": "polaroid" }
                ]
            }),
        );

        let updated = call_tool_json(
            "inspect_board",
            json!({ "path": board_path.to_string_lossy(), "include_full_content": true }),
        );
        assert_eq!(updated["nodes"][0]["surface"], "callout");
        assert_eq!(updated["nodes"][0]["align"], "left");
        assert_eq!(updated["nodes"][0]["rotation"], 2.5);
        assert_eq!(updated["nodes"][1]["frame"], "polaroid");

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn mcp_create_inspect_edit_supports_stat_bar_and_stamp() {
        let tmp_dir = std::env::temp_dir().join(format!("telluma-mcp-d1a2-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp_dir).unwrap();
        let board_path = tmp_dir.join("d1a2.telluma");

        let created = call_tool_json(
            "create_board",
            json!({
                "path": board_path.to_string_lossy(),
                "nodes": [
                    {
                        "key": "fps",
                        "kind": "stat",
                        "style": "soft",
                        "label": "渲染帧率",
                        "value": "120 FPS",
                        "note": "原生 Metal 渲染"
                    },
                    {
                        "key": "bench",
                        "kind": "bar",
                        "title": "启动速度对比",
                        "items": [
                            { "label": "Telluma", "value": 180, "display": "180 ms" },
                            { "label": "Electron", "value": 1400, "display": "1.4 s" }
                        ]
                    },
                    {
                        "key": "badge",
                        "kind": "stamp",
                        "text": "实测通过"
                    }
                ],
                "steps": [["fps", "badge"], ["bench"]]
            }),
        );
        let fps_id = created["key_to_id"]["fps"].as_str().unwrap().to_string();
        let bench_id = created["key_to_id"]["bench"].as_str().unwrap().to_string();
        let badge_id = created["key_to_id"]["badge"].as_str().unwrap().to_string();

        let full = call_tool_json(
            "inspect_board",
            json!({ "path": board_path.to_string_lossy(), "include_full_content": true }),
        );
        assert_eq!(full["nodes"][0]["kind"], "stat");
        assert_eq!(full["nodes"][0]["value"], "120 FPS");
        assert_eq!(full["nodes"][1]["kind"], "bar");
        assert_eq!(full["nodes"][1]["items"].as_array().unwrap().len(), 2);
        assert_eq!(full["nodes"][2]["kind"], "stamp");
        assert_eq!(full["nodes"][2]["text"], "实测通过");
        assert_eq!(full["nodes"][2]["rotation"], -4.0);

        let _ = call_tool_json(
            "edit_board",
            json!({
                "path": board_path.to_string_lossy(),
                "update_nodes": [
                    { "id": fps_id, "value": "240 FPS" },
                    { "id": bench_id, "title": "冷启动对比" },
                    { "id": badge_id, "text": "已验证", "style": "sage" }
                ]
            }),
        );

        let after = call_tool_json(
            "inspect_board",
            json!({ "path": board_path.to_string_lossy(), "include_full_content": true }),
        );
        assert_eq!(after["nodes"][0]["value"], "240 FPS");
        assert_eq!(after["nodes"][1]["title"], "冷启动对比");
        assert_eq!(after["nodes"][2]["text"], "已验证");
        assert_eq!(after["nodes"][2]["style"], "sage");

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn mcp_multi_template_list_create_inspect_edit_and_export() {
        let caps = call_tool_json("list_templates", json!({}));
        let templates = caps["templates"].as_array().unwrap();
        let ids: Vec<&str> = templates
            .iter()
            .filter_map(|t| t["id"].as_str())
            .collect();
        assert_eq!(ids, vec!["beige", "slate", "editorial"]);
        for t in templates {
            assert_eq!(t["card_styles"].as_array().unwrap().len(), 9);
            assert_eq!(t["frame_styles"].as_array().unwrap().len(), 5);
        }

        let tmp_dir = std::env::temp_dir().join(format!("telluma-mcp-d1b-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp_dir).unwrap();
        let board_path = tmp_dir.join("multi-tpl.telluma");

        let created = call_tool_json(
            "create_board",
            json!({
                "path": board_path.to_string_lossy(),
                "template": "slate",
                "nodes": [
                    { "key": "a", "kind": "text", "size": "l", "style": "soft", "markdown": "# Slate 架构\n冷静清爽" },
                    { "key": "b", "kind": "code", "lang": "rust", "title": "Engine", "code": "fn run() {}" }
                ],
                "edges": [{ "from": "a", "to": "b" }]
            }),
        );
        assert_eq!(created["template"], "slate");

        let inspected = call_tool_json(
            "inspect_board",
            json!({ "path": board_path.to_string_lossy() }),
        );
        assert_eq!(inspected["template"], "slate");

        let edited = call_tool_json(
            "edit_board",
            json!({
                "path": board_path.to_string_lossy(),
                "template": "editorial"
            }),
        );
        assert_eq!(edited["template"], "editorial");

        let after = call_tool_json(
            "inspect_board",
            json!({ "path": board_path.to_string_lossy() }),
        );
        assert_eq!(after["template"], "editorial");

        let exported = call_tool_json(
            "export_html",
            json!({ "path": board_path.to_string_lossy() }),
        );
        let html_path = exported["output_path"].as_str().unwrap();
        let html = fs::read_to_string(html_path).unwrap();
        assert!(html.contains(r#"data-template="editorial""#));

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn mcp_render_preview_returns_image_and_writes_optional_png() {
        let tmp_dir = std::env::temp_dir().join(format!("telluma-mcp-preview-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp_dir).unwrap();
        let board_path = tmp_dir.join("preview-demo.telluma");

        let _ = call_tool_json(
            "create_board",
            json!({
                "path": board_path.to_string_lossy(),
                "template": "slate",
                "nodes": [
                    { "key": "a", "kind": "text", "size": "l", "style": "soft", "markdown": "# 预览测试\n第一步" },
                    { "key": "b", "kind": "stat", "style": "sky", "label": "延迟", "value": "8 ms", "note": "离线实测" }
                ],
                "edges": [{ "from": "a", "to": "b", "label": "指标" }],
                "steps": [["a"], ["b"]]
            }),
        );

        // 1. Overview mode (default 1280×800) returns text metadata + base64 PNG image block
        let ov_resp = call_mcp(
            "tools/call",
            json!({
                "name": "render_preview",
                "arguments": { "path": board_path.to_string_lossy() }
            }),
        );
        assert_eq!(ov_resp["result"]["isError"], false);
        let ov_content = ov_resp["result"]["content"].as_array().unwrap();
        assert_eq!(ov_content.len(), 2);
        let ov_meta: Value = serde_json::from_str(ov_content[0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(ov_meta["mode"], "overview");
        assert_eq!(ov_meta["template"], "slate");
        assert_eq!(ov_meta["width"], 1280);
        assert_eq!(ov_meta["height"], 800);
        assert_eq!(ov_content[1]["type"], "image");
        assert_eq!(ov_content[1]["mimeType"], "image/png");
        assert!(ov_content[1]["data"].as_str().unwrap().len() > 200);

        // 2. Step mode (16:9 dark mode) with optional output_path writes crisp PNG on disk
        let png_out = tmp_dir.join("exports").join("step1-dark");
        let st_resp = call_mcp(
            "tools/call",
            json!({
                "name": "render_preview",
                "arguments": {
                    "path": board_path.to_string_lossy(),
                    "mode": "step",
                    "step_index": 1,
                    "theme_mode": "dark",
                    "width": 1920,
                    "output_path": png_out.to_string_lossy()
                }
            }),
        );
        assert_eq!(st_resp["result"]["isError"], false);
        let st_content = st_resp["result"]["content"].as_array().unwrap();
        let st_meta: Value = serde_json::from_str(st_content[0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(st_meta["mode"], "step");
        assert_eq!(st_meta["step_index"], 1);
        assert_eq!(st_meta["theme_mode"], "dark");
        assert_eq!(st_meta["width"], 1920);
        assert_eq!(st_meta["height"], 1080);
        let saved_path = PathBuf::from(st_meta["output_path"].as_str().unwrap());
        assert!(saved_path.extension().is_some_and(|e| e == "png"));
        let saved_bytes = fs::read(&saved_path).unwrap();
        assert_eq!(sniff_image_dimensions(&saved_bytes), Some((1920, 1080)));

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn mcp_story_map_chapter_map_step_layouts_wide_image_and_measured_height() {
        let tmp_dir = std::env::temp_dir().join(format!("telluma-mcp-2d-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp_dir).unwrap();

        // Synthetic 16:9 wide JPEG (1280x720) to verify smart wide-image default width (600px)
        let mut wide_jpg = vec![0xff, 0xd8, 0xff, 0xc0, 0x00, 0x0b, 0x08];
        wide_jpg.extend_from_slice(&720u16.to_be_bytes());
        wide_jpg.extend_from_slice(&1280u16.to_be_bytes());
        wide_jpg.extend_from_slice(&[0x03, 0x01, 0x11, 0x00, 0xff, 0xd9]);
        let wide_path = tmp_dir.join("wide-ui.jpg");
        fs::write(&wide_path, &wide_jpg).unwrap();

        let board_path = tmp_dir.join("training-2d.telluma");
        let created = call_tool_json(
            "create_board",
            json!({
                "path": board_path.to_string_lossy(),
                "layout": "story_map",
                "nodes": [
                    { "key": "cover", "kind": "text", "size": "l", "style": "soft", "markdown": "# 质研平台培训\n从上手到实战" },
                    { "key": "hook", "kind": "sticky", "markdown": "# 先想一个问题\n访谈资料太散怎么办？" },
                    { "key": "shot1", "kind": "image", "frame": "window", "image_path": wide_path.to_string_lossy(), "markdown": "主工作台总览" },
                    { "key": "tip1", "kind": "text", "surface": "callout", "style": "sky", "markdown": "# 关键入口\n上传录音自动转写" },
                    { "key": "warn1", "kind": "sticky", "markdown": "# 避坑\n记得先选语言" },
                    { "key": "shot2", "kind": "image", "frame": "window", "image_path": wide_path.to_string_lossy(), "markdown": "编码视图" },
                    { "key": "step2a", "kind": "text", "markdown": "# 一步打标\n选中段落直接归类" },
                    { "key": "step2b", "kind": "stat", "style": "sage", "label": "提效", "value": "3.5x", "note": "人工整理时间缩减" }
                ],
                "edges": [
                    { "from": "cover", "to": "hook" },
                    { "from": "cover", "to": "shot1", "label": "工作台" },
                    { "from": "cover", "to": "shot2", "label": "编码" }
                ],
                "steps": [
                    ["cover"],
                    ["hook"],
                    ["shot1", "tip1", "warn1"],
                    ["cover"],
                    ["shot2", "step2a", "step2b"]
                ],
                "step_layouts": [
                    null,
                    "below",
                    { "from": "cover", "dir": "above_right", "arrange": "hero_left" },
                    {},
                    { "dir": "below_right", "arrange": "hero_top" }
                ],
                "chapters": [
                    { "title": "开场", "start_step": 0 },
                    { "title": "工作台", "start_step": 2 },
                    { "title": "编码分析", "start_step": 4 }
                ],
                "show_progress": true
            }),
        );
        assert_eq!(created["layout"], "story_map");
        assert_eq!(created["step_count"], 5);

        let inspected = call_tool_json(
            "inspect_board",
            json!({ "path": board_path.to_string_lossy() }),
        );
        let nodes = inspected["nodes"].as_array().unwrap();
        // Every node in inspect_board now reports real measured height `h`
        for n in nodes {
            assert!(n["h"].as_f64().unwrap() > 40.0, "missing measured h on {n}");
        }
        // Wide 16:9 image automatically picked 600px default width
        assert_eq!(nodes[2]["w"].as_f64().unwrap(), 600.0);
        // Step 2 (hero_left) placed above-right of cover, Step 4 (hero_top) placed below-right of cover
        let cover_y = nodes[0]["y"].as_f64().unwrap();
        let shot1_x = nodes[2]["x"].as_f64().unwrap();
        let tip1_x = nodes[3]["x"].as_f64().unwrap();
        let warn1_y = nodes[4]["y"].as_f64().unwrap();
        let tip1_y = nodes[3]["y"].as_f64().unwrap();
        assert!(shot1_x < tip1_x, "hero_left puts screenshot left of side stack");
        assert!(tip1_y < warn1_y, "hero_left stacks side cards vertically");
        let shot2_y = nodes[5]["y"].as_f64().unwrap();
        let step2a_y = nodes[6]["y"].as_f64().unwrap();
        assert!(shot2_y < step2a_y, "hero_top puts screenshot above bottom row");
        assert!(shot2_y > cover_y, "step 4 branches below_right off revisited cover");

        // Relayout existing board to chapter_map with custom step_layouts shorthand
        let relaid = call_tool_json(
            "relayout_board",
            json!({
                "path": board_path.to_string_lossy(),
                "layout": "chapter_map",
                "step_layouts": [null, null, "hero_right", null, "hero_top"]
            }),
        );
        assert_eq!(relaid["layout"], "chapter_map");

        let after_relaid = call_tool_json(
            "inspect_board",
            json!({ "path": board_path.to_string_lossy() }),
        );
        let rn = after_relaid["nodes"].as_array().unwrap();
        // After switching step 2 to hero_right, shot1 sits to the RIGHT of tip1
        assert!(rn[2]["x"].as_f64().unwrap() > rn[3]["x"].as_f64().unwrap());

        // Invalid `from` pointing to a future step returns clean MCP error
        let bad = call_mcp(
            "tools/call",
            json!({
                "name": "relayout_board",
                "arguments": {
                    "path": board_path.to_string_lossy(),
                    "layout": "story_map",
                    "step_layouts": [{ "from": 2, "dir": "right" }]
                }
            }),
        );
        assert_eq!(bad["result"]["isError"], true);

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn skills_sh_command_and_bootstrap_prompt_are_concise_and_accurate() {
        assert_eq!(
            build_skill_install_command(AgentScope::Global),
            "npx skills add lxz2677/telluma-skills -g"
        );
        assert_eq!(
            build_skill_install_command(AgentScope::Project),
            "npx skills add lxz2677/telluma-skills"
        );

        let exe = Path::new("/Applications/Telluma.app/Contents/MacOS/Telluma");
        let zh = build_agent_bootstrap_prompt_for(exe, None, crate::i18n::Lang::Zh);
        let en = build_agent_bootstrap_prompt_for(exe, None, crate::i18n::Lang::En);
        for prompt in [&zh, &en] {
            assert!(prompt.contains("/Applications/Telluma.app/Contents/MacOS/Telluma"));
            assert!(prompt.contains("\"--mcp\""));
            assert!(prompt.contains("cordis.patch.yml"));
            assert!(prompt.contains("npx skills add lxz2677/telluma-skills -g"));
            assert!(prompt.len() < 1000, "bootstrap prompt should stay concise");
        }
    }

    #[test]
    fn mcp_list_templates_exposes_exact_design_tokens_and_video_capabilities() {
        let caps = call_tool_json("list_templates", json!({}));

        // Video capabilities exposed top-level and inside node_kinds
        let node_kinds = caps["node_kinds"].as_array().unwrap();
        assert!(
            node_kinds.iter().any(|k| k["kind"] == "video"),
            "node_kinds must expose video"
        );
        assert_eq!(caps["video_frames"], json!(["seamless", "card", "window"]));
        assert_eq!(caps["video_playbacks"], json!(["hold", "loop"]));

        // Exact design tokens for every built-in template (Light & Dark)
        let templates = caps["templates"].as_array().unwrap();
        assert_eq!(templates.len(), 3);

        let beige = templates.iter().find(|t| t["id"] == "beige").unwrap();
        let beige_light = &beige["themes"]["light"];
        let beige_dark = &beige["themes"]["dark"];
        assert_eq!(beige_light["canvas_bg"], "#FAF9F5");
        assert_eq!(beige_light["highlight"], "#CC785C");
        assert_eq!(beige_light["edge"], "#CC785C");
        assert!(
            beige_light["dot_color"]
                .as_str()
                .unwrap()
                .starts_with("rgba(")
        );
        let beige_light_styles = beige_light["card_styles"].as_array().unwrap();
        assert_eq!(beige_light_styles.len(), 9);
        let beige_accent = beige_light_styles
            .iter()
            .find(|s| s["id"] == "accent")
            .unwrap();
        assert_eq!(beige_accent["bg"], "#B85C3F");
        assert_eq!(beige_accent["focus_ring"], "#B85C3F");
        assert_eq!(beige_accent["radius"], 16.0);
        let beige_default = beige_light_styles
            .iter()
            .find(|s| s["id"] == "default")
            .unwrap();
        assert_eq!(beige_default["border"], "#E6DFD8");
        assert_eq!(beige_light["code_theme"]["outer_bg"], "#181715");
        assert_eq!(beige_light["code_theme"]["code_bg"], "#1F1E1B");
        assert_eq!(beige_light["code_theme"]["keyword"], "#E8A55A");
        assert_eq!(beige_light["code_theme"]["string"], "#5DB8A6");
        assert_eq!(beige_light["code_theme"]["function"], "#E8B4A0");
        assert_eq!(beige_light["code_theme"]["property"], "#9BC4E2");
        assert_eq!(beige_light["code_theme"]["number"], "#E08E79");

        // Dark variant & other built-in templates dynamically match Template::resolve
        assert_eq!(beige_dark["canvas_bg"], "#171614");
        for id in TemplateId::ALL {
            let tpl_json = templates.iter().find(|t| t["id"] == id.as_str()).unwrap();
            for (mode_key, mode) in [("light", ThemeMode::Light), ("dark", ThemeMode::Dark)] {
                let expected = Template::resolve(id, mode);
                let theme_obj = &tpl_json["themes"][mode_key];
                assert_eq!(theme_obj["canvas_bg"], hsla_to_css(expected.canvas_bg));
                assert_eq!(theme_obj["dot_color"], hsla_to_css(expected.dot_color));
                assert_eq!(theme_obj["highlight"], hsla_to_css(expected.highlight));
                assert_eq!(theme_obj["edge"], hsla_to_css(expected.edge));
                assert_eq!(theme_obj["card_styles"].as_array().unwrap().len(), 9);
                assert_eq!(
                    theme_obj["code_theme"]["outer_bg"],
                    hsla_to_css(expected.code_theme.outer_bg)
                );
            }
        }

        // tools/list schema exposes video kind and video fields
        let list = call_mcp("tools/list", json!({}));
        let tools = list["result"]["tools"].as_array().unwrap();
        let create_schema = tools.iter().find(|t| t["name"] == "create_board").unwrap();
        let node_props = &create_schema["inputSchema"]["properties"]["nodes"]["items"]["properties"];
        assert!(
            node_props["kind"]["enum"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v == "video")
        );
        assert!(node_props["video_path"].is_object());
        assert_eq!(node_props["playback"]["enum"], json!(["hold", "loop"]));
        assert_eq!(node_props["muted"]["type"], "boolean");
    }

    #[test]
    fn mcp_video_validation_and_placeholder_lifecycle() {
        let tmp_dir = std::env::temp_dir().join(format!("telluma-mcp-vid-val-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp_dir).unwrap();
        let board_path = tmp_dir.join("video-val.telluma");

        // 1. Missing video file fails cleanly
        let bad_missing = call_mcp(
            "tools/call",
            json!({
                "name": "create_board",
                "arguments": {
                    "path": board_path.to_string_lossy(),
                    "nodes": [{ "key": "v", "kind": "video", "video_path": tmp_dir.join("nope.mp4").to_string_lossy() }]
                }
            }),
        );
        assert_eq!(bad_missing["result"]["isError"], true);

        // 2. Unsupported extension fails cleanly
        let bad_ext_file = tmp_dir.join("clip.avi");
        fs::write(&bad_ext_file, b"not a video").unwrap();
        let bad_ext = call_mcp(
            "tools/call",
            json!({
                "name": "create_board",
                "arguments": {
                    "path": board_path.to_string_lossy(),
                    "nodes": [{ "key": "v", "kind": "video", "video_path": bad_ext_file.to_string_lossy() }]
                }
            }),
        );
        assert_eq!(bad_ext["result"]["isError"], true);

        // 3. Invalid frame for video fails cleanly
        let bad_frame = call_mcp(
            "tools/call",
            json!({
                "name": "create_board",
                "arguments": {
                    "path": board_path.to_string_lossy(),
                    "nodes": [{ "key": "v", "kind": "video", "frame": "polaroid" }]
                }
            }),
        );
        assert_eq!(bad_frame["result"]["isError"], true);

        // 4. Placeholder video node creates, inspects, and updates cleanly
        let created = call_tool_json(
            "create_board",
            json!({
                "path": board_path.to_string_lossy(),
                "nodes": [
                    { "key": "t", "kind": "text", "markdown": "# Intro" },
                    { "key": "v", "kind": "video" }
                ]
            }),
        );
        let text_id = created["key_to_id"]["t"].as_str().unwrap().to_string();
        let vid_id = created["key_to_id"]["v"].as_str().unwrap().to_string();

        let inspected = call_tool_json(
            "inspect_board",
            json!({ "path": board_path.to_string_lossy() }),
        );
        let v_node = &inspected["nodes"][1];
        assert_eq!(v_node["kind"], "video");
        assert_eq!(v_node["frame"], "seamless");
        assert_eq!(v_node["playback"], "hold");
        assert_eq!(v_node["muted"], true);
        assert_eq!(v_node["duration_ms"], 0);
        assert_eq!(v_node["has_asset"], false);
        assert_eq!(v_node["has_poster"], false);
        assert_eq!(v_node["w"], 560.0);
        let seamless_h = v_node["h"].as_f64().unwrap();
        assert!(seamless_h >= 300.0);

        // Passing video_path on a non-video node fails cleanly
        let bad_non_video = call_mcp(
            "tools/call",
            json!({
                "name": "edit_board",
                "arguments": {
                    "path": board_path.to_string_lossy(),
                    "update_nodes": [{ "id": text_id, "playback": "loop" }]
                }
            }),
        );
        assert_eq!(bad_non_video["result"]["isError"], true);

        // Switching frame to window + caption increases measured height
        let _ = call_tool_json(
            "edit_board",
            json!({
                "path": board_path.to_string_lossy(),
                "update_nodes": [{
                    "id": vid_id,
                    "frame": "window",
                    "playback": "loop",
                    "muted": false,
                    "markdown": "# 动态演示\n窗口标题栏与底部说明"
                }]
            }),
        );
        let full = call_tool_json(
            "inspect_board",
            json!({ "path": board_path.to_string_lossy(), "include_full_content": true }),
        );
        let v_after = &full["nodes"][1];
        assert_eq!(v_after["frame"], "window");
        assert_eq!(v_after["playback"], "loop");
        assert_eq!(v_after["muted"], false);
        assert_eq!(v_after["markdown"], "# 动态演示\n窗口标题栏与底部说明");
        assert!(
            v_after["h"].as_f64().unwrap() > seamless_h + 40.0,
            "window header + caption must increase measured video card height"
        );

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn mcp_video_end_to_end_with_real_remotion_mp4() {
        let mp4_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/guide/attention-zh.mp4");
        assert!(
            mp4_path.is_file(),
            "bundled guide video fixture must exist: {}",
            mp4_path.display()
        );

        let tmp_dir = std::env::temp_dir().join(format!("telluma-mcp-vid-e2e-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp_dir).unwrap();
        let board_path = tmp_dir.join("remotion-video.telluma");

        // 1. create_board with real Remotion MP4 (omitting w so recommended_video_card_width runs)
        let created = call_tool_json(
            "create_board",
            json!({
                "path": board_path.to_string_lossy(),
                "template": "beige",
                "layout": "story_map",
                "nodes": [
                    {
                        "key": "intro",
                        "kind": "text",
                        "size": "l",
                        "style": "soft",
                        "markdown": "# Transformer 注意力机制\n动态原理演示"
                    },
                    {
                        "key": "anim",
                        "kind": "video",
                        "video_path": mp4_path.to_string_lossy(),
                        "frame": "seamless",
                        "playback": "hold",
                        "muted": true
                    },
                    {
                        "key": "takeaway",
                        "kind": "text",
                        "surface": "callout",
                        "style": "accent",
                        "markdown": "# 核心直觉\n每个 Token 按相关性动态加权聚合上下文"
                    }
                ],
                "edges": [
                    { "from": "intro", "to": "anim", "label": "演进" },
                    { "from": "anim", "to": "takeaway", "label": "结论" }
                ],
                "steps": [["intro"], ["anim"], ["takeaway"]]
            }),
        );
        assert_eq!(created["ok"], true);
        assert_eq!(created["node_count"], 3);
        let anim_id = created["key_to_id"]["anim"].as_str().unwrap().to_string();

        // 2. inspect_board (compact + full)
        let compact = call_tool_json(
            "inspect_board",
            json!({ "path": board_path.to_string_lossy() }),
        );
        let c_nodes = compact["nodes"].as_array().unwrap();
        let c_anim = &c_nodes[1];
        assert_eq!(c_anim["kind"], "video");
        assert_eq!(c_anim["frame"], "seamless");
        assert_eq!(c_anim["playback"], "hold");
        assert_eq!(c_anim["muted"], true);
        assert!(c_anim["duration_ms"].as_u64().unwrap() > 500);
        assert_eq!(c_anim["has_asset"], true);
        assert_eq!(c_anim["has_poster"], true);
        assert!(c_anim.get("markdown").is_none());
        let anim_w = c_anim["w"].as_f64().unwrap();
        let anim_h_seamless = c_anim["h"].as_f64().unwrap();
        assert_eq!(anim_w, 560.0);
        assert!(anim_h_seamless > 200.0 && anim_h_seamless < 500.0);

        // Verify zero overlap across all nodes
        let rects: Vec<Rect> = c_nodes
            .iter()
            .map(|n| {
                Rect::new(
                    n["x"].as_f64().unwrap() as f32,
                    n["y"].as_f64().unwrap() as f32,
                    n["w"].as_f64().unwrap() as f32,
                    n["h"].as_f64().unwrap() as f32,
                )
            })
            .collect();
        for i in 0..rects.len() {
            for j in (i + 1)..rects.len() {
                assert!(
                    !rects[i].intersects(rects[j]),
                    "story_map placed overlapping nodes: {:?} vs {:?}",
                    rects[i],
                    rects[j]
                );
            }
        }

        // 3. edit_board: update frame/playback/speed/trim/caption/rotation + add second card with same MP4 (SHA-256 dedup) + relayout
        let edited = call_tool_json(
            "edit_board",
            json!({
                "path": board_path.to_string_lossy(),
                "update_nodes": [{
                    "id": anim_id,
                    "frame": "window",
                    "playback": "loop",
                    "speed": "1.5x",
                    "trim_start_ms": 400,
                    "trim_end_ms": 2200,
                    "muted": false,
                    "rotation": -1.5,
                    "markdown": "# Attention 权重弧线\n95% 末帧即完整终态"
                }],
                "add_nodes": [{
                    "key": "anim_copy",
                    "kind": "video",
                    "video_path": mp4_path.to_string_lossy(),
                    "frame": "card",
                    "speed": 2.0,
                    "markdown": "# 卡片外框模式"
                }],
                "relayout": "chapter_map"
            }),
        );
        assert_eq!(edited["node_count"], 4);

        let full = call_tool_json(
            "inspect_board",
            json!({ "path": board_path.to_string_lossy(), "include_full_content": true }),
        );
        let f_nodes = full["nodes"].as_array().unwrap();
        let f_anim = &f_nodes[1];
        let f_copy = &f_nodes[3];
        assert_eq!(f_anim["frame"], "window");
        assert_eq!(f_anim["playback"], "loop");
        assert_eq!(f_anim["speed"], "1.5x");
        assert_eq!(f_anim["trim_start_ms"], 400);
        assert_eq!(f_anim["trim_end_ms"], 2200);
        assert_eq!(f_anim["muted"], false);
        assert_eq!(f_anim["rotation"], -1.5);
        assert_eq!(f_anim["markdown"], "# Attention 权重弧线\n95% 末帧即完整终态");
        assert!(f_anim["asset"].as_str().unwrap().starts_with("assets/"));
        assert!(f_anim["poster"].as_str().unwrap().starts_with("assets/"));
        assert_eq!(f_copy["speed"], "2x");
        assert_eq!(f_copy["trim_start_ms"], 0);
        assert_eq!(f_copy["trim_end_ms"], 0);
        // SHA-256 deduplication ensures both video nodes share the exact same asset key,
        // while trimming updates `f_anim`'s poster cleanly to the trimmed end-frame.
        assert_eq!(f_anim["asset"], f_copy["asset"]);
        assert_ne!(f_anim["poster"], f_copy["poster"]);
        assert!(
            f_anim["h"].as_f64().unwrap() > anim_h_seamless + 40.0,
            "window frame + caption must enlarge measured height"
        );

        let tpl_list = call_tool_json("list_templates", json!({}));
        assert_eq!(
            tpl_list["video_speeds"],
            json!(["1x", "1.25x", "1.5x", "2x"])
        );

        // Zero overlap after chapter_map relayout
        let rects_after: Vec<Rect> = f_nodes
            .iter()
            .map(|n| {
                Rect::new(
                    n["x"].as_f64().unwrap() as f32,
                    n["y"].as_f64().unwrap() as f32,
                    n["w"].as_f64().unwrap() as f32,
                    n["h"].as_f64().unwrap() as f32,
                )
            })
            .collect();
        for i in 0..rects_after.len() {
            for j in (i + 1)..rects_after.len() {
                assert!(
                    !rects_after[i].intersects(rects_after[j]),
                    "chapter_map placed overlapping nodes: {:?} vs {:?}",
                    rects_after[i],
                    rects_after[j]
                );
            }
        }

        // 4. render_preview: overview (light) and step (dark) both render crisp PNGs with posters
        let ov_png_path = tmp_dir.join("preview-overview-light.png");
        let ov = call_mcp(
            "tools/call",
            json!({
                "name": "render_preview",
                "arguments": {
                    "path": board_path.to_string_lossy(),
                    "mode": "overview",
                    "theme_mode": "light",
                    "output_path": ov_png_path.to_string_lossy()
                }
            }),
        );
        assert_eq!(ov["result"]["isError"], false);
        assert_eq!(ov["result"]["content"][1]["mimeType"], "image/png");
        assert_eq!(
            sniff_image_dimensions(&fs::read(&ov_png_path).unwrap()),
            Some((1280, 800))
        );

        let st_png_path = tmp_dir.join("preview-step1-dark.png");
        let st = call_mcp(
            "tools/call",
            json!({
                "name": "render_preview",
                "arguments": {
                    "path": board_path.to_string_lossy(),
                    "mode": "step",
                    "step_index": 1,
                    "theme_mode": "dark",
                    "output_path": st_png_path.to_string_lossy()
                }
            }),
        );
        assert_eq!(st["result"]["isError"], false);
        assert_eq!(st["result"]["content"][1]["mimeType"], "image/png");
        assert_eq!(
            sniff_image_dimensions(&fs::read(&st_png_path).unwrap()),
            Some((1280, 720))
        );

        // 5. export_html embeds MP4 + poster data URIs and video markup
        let html_path = tmp_dir.join("remotion-video.html");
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
        assert!(html.contains("<video"));
        assert!(html.contains("data:video/mp4;base64,"));
        assert!(html.contains("data:image/png;base64,"));
        assert!(html.contains("Attention 权重弧线"));

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn mcp_render_preview_supports_9_16_portrait_step_png() {
        let tmp_dir = std::env::temp_dir().join(format!("telluma-mcp-portrait-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp_dir).unwrap();
        let board_path = tmp_dir.join("portrait-demo.telluma");

        let created = call_tool_json(
            "create_board",
            json!({
                "path": board_path.to_string_lossy(),
                "layout": "flow_vertical",
                "nodes": [
                    { "key": "hook", "kind": "text", "size": "l", "style": "soft", "markdown": "# 竖屏开场\n9:16 短视频视角" },
                    { "key": "detail", "kind": "text", "markdown": "# 核心要点\n- 自动居中黄金区" }
                ],
                "steps": [["hook"], ["detail"]]
            }),
        );
        assert_eq!(created["ok"], true);

        // Default portrait step render (720×1280, exact 9:16).
        let portrait_png = tmp_dir.join("step0-portrait.png");
        let resp = call_mcp(
            "tools/call",
            json!({
                "name": "render_preview",
                "arguments": {
                    "path": board_path.to_string_lossy(),
                    "mode": "step",
                    "step_index": 0,
                    "aspect": "9:16",
                    "output_path": portrait_png.to_string_lossy()
                }
            }),
        );
        assert_eq!(resp["result"]["isError"], false, "portrait preview failed: {resp}");
        assert_eq!(resp["result"]["content"][1]["mimeType"], "image/png");
        let meta: Value =
            serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(meta["aspect"], "9:16");
        let (w, h) = sniff_image_dimensions(&fs::read(&portrait_png).unwrap())
            .expect("valid PNG dimensions");
        assert!(h > w, "expected portrait PNG (h > w), got {w}x{h}");
        assert_eq!(w * 16, h * 9, "expected exact 9:16 ratio, got {w}x{h}");
        assert_eq!((w, h), (720, 1280));
        assert_eq!(meta["width"], 720);
        assert_eq!(meta["height"], 1280);

        // Custom 1080p vertical portrait render (1080×1920, exact 9:16).
        let hd_portrait_png = tmp_dir.join("step1-portrait-1080.png");
        let resp_hd = call_mcp(
            "tools/call",
            json!({
                "name": "render_preview",
                "arguments": {
                    "path": board_path.to_string_lossy(),
                    "mode": "step",
                    "step_index": 1,
                    "aspect": "9:16",
                    "width": 1080,
                    "output_path": hd_portrait_png.to_string_lossy()
                }
            }),
        );
        assert_eq!(resp_hd["result"]["isError"], false);
        assert_eq!(
            sniff_image_dimensions(&fs::read(&hd_portrait_png).unwrap()),
            Some((1080, 1920))
        );

        // Overview keeps 16:10 unaffected.
        let ov_png = tmp_dir.join("overview.png");
        let resp_ov = call_mcp(
            "tools/call",
            json!({
                "name": "render_preview",
                "arguments": {
                    "path": board_path.to_string_lossy(),
                    "mode": "overview",
                    "aspect": "9:16",
                    "output_path": ov_png.to_string_lossy()
                }
            }),
        );
        assert_eq!(resp_ov["result"]["isError"], false);
        assert_eq!(
            sniff_image_dimensions(&fs::read(&ov_png).unwrap()),
            Some((1280, 800))
        );

        let _ = fs::remove_dir_all(&tmp_dir);
    }
}
