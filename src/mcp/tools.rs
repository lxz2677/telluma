//! MCP 工具分发与 9 个语义化画布工具实现。

use super::*;

pub(super) struct ToolReply {
    pub(super) json: Value,
    pub(super) png_image: Option<Vec<u8>>,
}

impl ToolReply {
    fn json_only(json: Value) -> Self {
        Self {
            json,
            png_image: None,
        }
    }
}

// =============================================================================
// 工具分发与实现
// =============================================================================

pub(super) fn dispatch_tool(name: &str, args: Value) -> Result<ToolReply, String> {
    match name {
        "list_templates" => tool_list_templates().map(ToolReply::json_only),
        "list_recent_boards" => tool_list_recent_boards(args).map(ToolReply::json_only),
        "create_board" => tool_create_board(args).map(ToolReply::json_only),
        "inspect_board" => tool_inspect_board(args).map(ToolReply::json_only),
        "edit_board" => tool_edit_board(args).map(ToolReply::json_only),
        "relayout_board" => tool_relayout_board(args).map(ToolReply::json_only),
        "render_preview" => tool_render_preview(args),
        "export_html" => tool_export_html(args).map(ToolReply::json_only),
        "open_in_telluma" => tool_open_in_telluma(args).map(ToolReply::json_only),
        other => Err(format!("未知工具: {other}")),
    }
}

#[derive(Deserialize, Default)]
pub(super) struct ListRecentBoardsInput {
    #[serde(default = "default_recent_limit")]
    limit: usize,
    #[serde(default)]
    query: Option<String>,
    #[serde(default = "default_true_flag")]
    include_drafts: bool,
}

pub(super) fn default_recent_limit() -> usize {
    20
}

pub(super) fn default_true_flag() -> bool {
    true
}

pub(super) fn file_modified_epoch_secs(path: &Path) -> u64 {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub(super) fn canonical_key(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

pub(super) fn tool_list_recent_boards(args: Value) -> Result<Value, String> {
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

pub(super) fn collect_recent_boards(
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

pub(super) fn hsla_to_css(color: Hsla) -> String {
    let rgba: Rgba = color.into();
    let r = (rgba.r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (rgba.g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (rgba.b.clamp(0.0, 1.0) * 255.0).round() as u8;
    let a = rgba.a.clamp(0.0, 1.0);
    if a >= 0.999 {
        format!("#{r:02X}{g:02X}{b:02X}")
    } else {
        let a_fmt = format!("{a:.2}");
        let a_trimmed = a_fmt.trim_end_matches('0').trim_end_matches('.');
        format!("rgba({r}, {g}, {b}, {a_trimmed})")
    }
}

fn serialize_theme_tokens(tpl: &Template) -> Value {
    let card_styles: Vec<Value> = tpl
        .card_styles
        .iter()
        .map(|s| {
            json!({
                "id": s.id.as_str(),
                "name": s.name,
                "bg": hsla_to_css(s.bg),
                "border": s.border.map(hsla_to_css),
                "text": hsla_to_css(s.text),
                "tag": hsla_to_css(s.tag),
                "body": hsla_to_css(s.body),
                "focus_ring": hsla_to_css(s.focus_ring),
                "radius": s.radius,
            })
        })
        .collect();

    let ct = &tpl.code_theme;
    json!({
        "canvas_bg": hsla_to_css(tpl.canvas_bg),
        "dot_color": hsla_to_css(tpl.dot_color),
        "highlight": hsla_to_css(tpl.highlight),
        "edge": hsla_to_css(tpl.edge),
        "card_styles": card_styles,
        "code_theme": {
            "outer_bg": hsla_to_css(ct.outer_bg),
            "code_bg": hsla_to_css(ct.code_bg),
            "keyword": hsla_to_css(ct.colors.keyword),
            "string": hsla_to_css(ct.colors.string),
            "function": hsla_to_css(ct.colors.function),
            "property": hsla_to_css(ct.colors.property),
            "number": hsla_to_css(ct.colors.number),
        }
    })
}

pub(super) fn style_recommended_use(id: &str) -> &'static str {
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

pub(super) fn template_recommended_use(id: TemplateId) -> &'static str {
    match id {
        TemplateId::Beige => "暖米纸张（默认）：温润人文、柔和圆角与陶土红强调，适合演讲叙事、教学拆解与通用分享",
        TemplateId::Slate => "工程岩灰：理性清爽的冷灰画布、利落圆角与钴蓝强调，适合技术架构、代码评审与工程复盘",
        TemplateId::Editorial => "画报墨白：极简瑞士画报白底、锐利微圆角、墨黑线框与朱红强调，适合观点宣言、品牌叙事与设计评审",
    }
}

pub(super) fn tool_list_templates() -> Result<Value, String> {
    let templates: Vec<Value> = TemplateId::ALL
        .iter()
        .map(|&id| {
            let light = Template::resolve(id, ThemeMode::Light);
            let dark = Template::resolve(id, ThemeMode::Dark);
            let styles: Vec<Value> = light
                .card_styles
                .iter()
                .map(|s| {
                    json!({
                        "id": s.id.as_str(),
                        "name": s.name,
                        "bg": hsla_to_css(s.bg),
                        "border": s.border.map(hsla_to_css),
                        "text": hsla_to_css(s.text),
                        "tag": hsla_to_css(s.tag),
                        "body": hsla_to_css(s.body),
                        "focus_ring": hsla_to_css(s.focus_ring),
                        "radius": s.radius,
                        "recommended_use": style_recommended_use(s.id.as_str())
                    })
                })
                .collect();

            let frame_styles: Vec<Value> = light
                .frame_styles
                .iter()
                .map(|s| {
                    json!({
                        "id": s.id.as_str(),
                        "name": s.name,
                        "border": hsla_to_css(s.border),
                        "swatch": hsla_to_css(s.swatch),
                        "recommended_use": if s.id.as_str() == StyleId::DEFAULT_ID {
                            "默认中性背景分区"
                        } else {
                            style_recommended_use(s.id.as_str())
                        }
                    })
                })
                .collect();

            json!({
                "id": id.as_str(),
                "name": light.name,
                "description": template_recommended_use(id),
                "canvas_bg": hsla_to_css(light.canvas_bg),
                "default_text_style": light.default_text_style.as_str(),
                "default_sticky_style": light.default_sticky_style.as_str(),
                "default_image_style": light.default_image_style.as_str(),
                "card_styles": styles,
                "frame_styles": frame_styles,
                "themes": {
                    "light": serialize_theme_tokens(&light),
                    "dark": serialize_theme_tokens(&dark),
                }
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

    let step_arranges: Vec<Value> = StepArrange::ALL
        .iter()
        .map(|a| {
            json!({
                "id": a.as_str(),
                "description": a.description()
            })
        })
        .collect();

    let step_directions: Vec<&str> = StepDirection::ALL.iter().map(|d| d.as_str()).collect();

    Ok(json!({
        "templates": templates,
        "node_kinds": [
            { "kind": "text", "description": "Markdown 文本卡片，支持 size (s/m/l)、surface (solid/outline/plain/callout)、align (left/center) 与微倾角 rotation" },
            { "kind": "sticky", "description": "便签卡（默认淡黄 + 轻微倾斜），适合提问/金句" },
            { "kind": "code", "description": "深色语法高亮代码卡，支持 python/typescript/javascript/rust/shell/json" },
            { "kind": "image", "description": "图片卡（支持本地 image_path 内嵌、frame: none/window/polaroid 与下方 Markdown 图注；宽图自动推荐宽尺寸）" },
            { "kind": "video", "description": "视频动效卡（支持本地 video_path .mp4/.mov/.m4v 内嵌，自动提取 95% 末帧封面 PNG 与时长；frame: seamless 无框融底 / card / window；playback: hold 播完定格 / loop 循环；speed: 1x/1.25x/1.5x/2x；trim_start_ms / trim_end_ms 无损掐头去尾；muted 默认 true；card/window 下支持可选 Markdown 图注）" },
            { "kind": "stat", "description": "指标大字卡：突出一个核心数字（label 眉标 + value 超大指标 + note 可选简短说明）" },
            { "kind": "bar", "description": "极简对比条：title + items ([{ label, value, display }]) 2–6 行横向比例条自动归一化" },
            { "kind": "stamp", "description": "印章贴纸：紧凑微倾角胶囊徽章（text 短词，默认 accent 样式、-4° 倾角）" }
        ],
        "video_frames": [
            VideoFrame::Seamless.as_str(),
            VideoFrame::Card.as_str(),
            VideoFrame::Window.as_str(),
        ],
        "video_playbacks": [
            VideoPlayback::Hold.as_str(),
            VideoPlayback::Loop.as_str(),
        ],
        "video_speeds": [
            VideoSpeed::X1.as_str(),
            VideoSpeed::X1_25.as_str(),
            VideoSpeed::X1_5.as_str(),
            VideoSpeed::X2.as_str(),
        ],
        "free_kinds": ["frame", "label", "ellipse"],
        "layout_modes": layouts,
        "step_arranges": step_arranges,
        "step_directions": step_directions,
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
pub(super) struct ChapterInput {
    pub(super) title: String,
    pub(super) start_step: usize,
}

#[derive(Deserialize)]
pub(super) struct CreateBoardInput {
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
    lock_groups: Vec<Vec<String>>,
    #[serde(default)]
    steps: Option<Vec<Vec<String>>>,
    #[serde(default)]
    step_layouts: Vec<Value>,
    #[serde(default)]
    step_names: Vec<String>,
    #[serde(default)]
    step_notes: Vec<String>,
    #[serde(default)]
    chapters: Vec<ChapterInput>,
    #[serde(default)]
    show_progress: bool,
}

#[derive(Deserialize)]
pub(super) struct NodeInput {
    pub(super) key: String,
    pub(super) kind: String,
    #[serde(default)]
    pub(super) style: Option<String>,
    #[serde(default)]
    pub(super) size: Option<TextSize>,
    #[serde(default)]
    pub(super) surface: Option<CardSurface>,
    #[serde(default)]
    pub(super) align: Option<TextAlign>,
    #[serde(default)]
    pub(super) frame: Option<String>,
    #[serde(default)]
    pub(super) playback: Option<VideoPlayback>,
    #[serde(default)]
    pub(super) speed: Option<Value>,
    #[serde(default)]
    pub(super) trim_start_ms: Option<u32>,
    #[serde(default)]
    pub(super) trim_end_ms: Option<u32>,
    #[serde(default)]
    pub(super) muted: Option<bool>,
    #[serde(default)]
    pub(super) markdown: Option<String>,
    #[serde(default)]
    pub(super) lang: Option<CodeLang>,
    #[serde(default)]
    pub(super) code: Option<String>,
    #[serde(default)]
    pub(super) title: Option<String>,
    #[serde(default)]
    pub(super) file: Option<String>,
    #[serde(default)]
    pub(super) line_numbers: Option<bool>,
    #[serde(default)]
    pub(super) image_path: Option<String>,
    #[serde(default)]
    pub(super) video_path: Option<String>,
    #[serde(default)]
    pub(super) label: Option<String>,
    #[serde(default)]
    pub(super) value: Option<String>,
    #[serde(default)]
    pub(super) note: Option<String>,
    #[serde(default)]
    pub(super) items: Option<Vec<BarItem>>,
    #[serde(default)]
    pub(super) text: Option<String>,
    #[serde(default)]
    pub(super) x: Option<f32>,
    #[serde(default)]
    pub(super) y: Option<f32>,
    #[serde(default)]
    pub(super) w: Option<f32>,
    #[serde(default)]
    pub(super) min_h: Option<f32>,
    #[serde(default)]
    pub(super) rotation: Option<f32>,
}

#[derive(Deserialize)]
pub(super) struct EdgeInput {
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
pub(super) struct FreeInput {
    pub(super) kind: String,
    #[serde(default)]
    pub(super) key: Option<String>,
    #[serde(default)]
    pub(super) title: Option<String>,
    #[serde(default)]
    pub(super) style: Option<String>,
    #[serde(default)]
    pub(super) text: Option<String>,
    #[serde(default)]
    pub(super) wrap_nodes: Vec<String>,
    #[serde(default)]
    pub(super) above_node: Option<String>,
    #[serde(default)]
    pub(super) below_node: Option<String>,
    #[serde(default)]
    pub(super) around_node: Option<String>,
    #[serde(default)]
    pub(super) x: Option<f32>,
    #[serde(default)]
    pub(super) y: Option<f32>,
    #[serde(default)]
    pub(super) w: Option<f32>,
    #[serde(default)]
    pub(super) h: Option<f32>,
}

pub(super) fn tool_create_board(args: Value) -> Result<Value, String> {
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
    let mut free_key_to_id: HashMap<String, FreeId> = HashMap::new();
    let mut anchors = LayoutAnchors::default();
    for f in &input.frees {
        let free = build_free_from_input(f, &template, &key_to_id, &mut anchors)?;
        if let Some(k) = f.key.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            if key_to_id.contains_key(k) || free_key_to_id.contains_key(k) {
                return Err(format!("存在重复的自由元素 key: {k}"));
            }
            free_key_to_id.insert(k.to_string(), free.id);
        }
        frees.push(free);
    }

    let steps = build_steps_from_keys(input.steps, &ordered_keys, &key_to_id)?;
    anchors.step_specs = parse_step_layouts(&input.step_layouts, &steps, &key_to_id)?;
    let step_names = normalize_step_names(input.step_names, steps.len());
    let step_notes = normalize_step_notes(input.step_notes, steps.len());
    let chapters = build_chapters_from_input(input.chapters, steps.len());

    let mut board = Board {
        version: BOARD_VERSION,
        template: input.template,
        nodes,
        frees,
        edges,
        steps,
        step_names,
        step_notes,
        chapters,
        show_progress: input.show_progress,
        signature: CanvasSignature::default(),
    };

    if !input.lock_groups.is_empty() {
        apply_lock_groups(&mut board, &input.lock_groups, &key_to_id, &free_key_to_id)?;
    }

    let node_rects = apply_layout(&mut board, input.layout, &anchors, |n| {
        measure_node_height_accurate(n, &template, &image_dims)
    });

    board
        .validate()
        .map_err(|e| format!("画布校验未通过: {e}"))?;

    let edge_geos = compute_edges(&board, &node_rects);
    let thumb = render_board_thumbnail_png(&board, &node_rects, &edge_geos, &assets, &template);
    save_archive(&target_path, &board, &assets, thumb.as_deref())
        .map_err(|e| format!("写入 .telluma 失败: {e}"))?;

    let bounds = Rect::union_all(node_rects.values().copied()).unwrap_or_default();
    let id_map: HashMap<String, String> = key_to_id
        .into_iter()
        .map(|(k, v)| (k, v.to_string()))
        .collect();
    let free_id_map: HashMap<String, String> = free_key_to_id
        .into_iter()
        .map(|(k, v)| (k, v.to_string()))
        .collect();

    let mut res = json!({
        "ok": true,
        "path": target_path.to_string_lossy(),
        "template": board.template.as_str(),
        "layout": input.layout.as_str(),
        "node_count": board.nodes.len(),
        "edge_count": board.edges.len(),
        "free_count": board.frees.len(),
        "step_count": board.steps.len(),
        "key_to_id": id_map,
        "bounds": { "x": bounds.x, "y": bounds.y, "w": bounds.w, "h": bounds.h }
    });
    if !free_id_map.is_empty() {
        res["free_key_to_id"] = json!(free_id_map);
    }
    Ok(res)
}

pub(super) fn tool_inspect_board(args: Value) -> Result<Value, String> {
    let raw_path = args
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| "缺少必需参数: path".to_string())?;
    let include_full_content = args
        .get("include_full_content")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let path = ensure_telluma_extension(&expand_tilde(raw_path));
    let archive = load_archive(&path).map_err(|e| format!("读取画布失败: {e}"))?;
    let board = &archive.board;
    let template = Template::for_id(board.template);
    let image_dims = archive.assets.image_dimensions();

    let nodes: Vec<Value> = board
        .nodes
        .iter()
        .map(|n| {
            let measured_h = measure_node_height_accurate(n, &template, &image_dims);
            let (kind, preview) = match &n.content {
                NodeContent::Text { size, markdown, .. } => (
                    format!("text({size:?})").to_lowercase(),
                    truncate_preview(markdown, 140),
                ),
                NodeContent::Sticky { markdown } => {
                    ("sticky".to_string(), truncate_preview(markdown, 140))
                }
                NodeContent::Image {
                    asset, markdown, ..
                } => (
                    "image".to_string(),
                    format!(
                        "[{}] {}",
                        asset.as_deref().unwrap_or("无图"),
                        truncate_preview(markdown, 100)
                    ),
                ),
                NodeContent::Code {
                    lang,
                    title,
                    file,
                    code,
                    ..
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
                NodeContent::Stat { label, value, note } => (
                    "stat".to_string(),
                    [label.trim(), value.trim(), note.trim()]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · "),
                ),
                NodeContent::Bar { title, items } => (
                    "bar".to_string(),
                    format!("{} ({} 项)", title.trim(), items.len())
                        .trim()
                        .to_string(),
                ),
                NodeContent::Stamp { text } => (
                    "stamp".to_string(),
                    truncate_preview(text, 80),
                ),
                NodeContent::Video {
                    asset,
                    duration_ms,
                    markdown,
                    ..
                } => (
                    "video".to_string(),
                    format!(
                        "[{} {:.1}s] {}",
                        asset.as_deref().unwrap_or("无视频"),
                        *duration_ms as f32 / 1000.0,
                        truncate_preview(markdown, 100)
                    )
                    .trim()
                    .to_string(),
                ),
            };
            let mut obj = json!({
                "id": n.id.to_string(),
                "kind": kind,
                "style": n.style.as_str(),
                "display_name": n.display_name(),
                "x": n.x,
                "y": n.y,
                "w": n.w,
                "h": measured_h,
                "preview": preview
            });
            if n.rotation.abs() > 0.01 || include_full_content {
                obj["rotation"] = json!(n.rotation);
            }
            if let Some(gid) = n.group_id {
                obj["group_id"] = json!(gid.to_string());
            }
            match &n.content {
                NodeContent::Text { surface, align, .. } => {
                    if !surface.is_default() || include_full_content {
                        obj["surface"] = json!(surface);
                    }
                    if !align.is_default() || include_full_content {
                        obj["align"] = json!(align);
                    }
                }
                NodeContent::Image { frame, .. } => {
                    if !frame.is_default() || include_full_content {
                        obj["frame"] = json!(frame);
                    }
                }
                NodeContent::Video {
                    asset,
                    poster,
                    duration_ms,
                    frame,
                    playback,
                    speed,
                    trim_start_ms,
                    trim_end_ms,
                    muted,
                    ..
                } => {
                    obj["frame"] = json!(frame);
                    obj["playback"] = json!(playback);
                    if !speed.is_default() || include_full_content {
                        obj["speed"] = json!(speed);
                    }
                    if is_video_trimmed(*duration_ms, *trim_start_ms, *trim_end_ms)
                        || include_full_content
                    {
                        obj["trim_start_ms"] = json!(trim_start_ms);
                        obj["trim_end_ms"] = json!(trim_end_ms);
                    }
                    obj["muted"] = json!(muted);
                    obj["duration_ms"] = json!(duration_ms);
                    obj["has_asset"] = json!(asset.is_some());
                    obj["has_poster"] = json!(poster.is_some());
                }
                _ => {}
            }
            if include_full_content {
                match &n.content {
                    NodeContent::Text { size, markdown, .. } => {
                        obj["size"] = json!(size);
                        obj["markdown"] = json!(markdown);
                    }
                    NodeContent::Sticky { markdown } => {
                        obj["markdown"] = json!(markdown);
                    }
                    NodeContent::Image {
                        asset, markdown, ..
                    } => {
                        obj["asset"] = json!(asset);
                        obj["markdown"] = json!(markdown);
                    }
                    NodeContent::Code {
                        lang,
                        code,
                        title,
                        file,
                        line_numbers,
                    } => {
                        obj["lang"] = json!(lang);
                        obj["code"] = json!(code);
                        obj["title"] = json!(title);
                        obj["file"] = json!(file);
                        obj["line_numbers"] = json!(line_numbers);
                    }
                    NodeContent::Stat { label, value, note } => {
                        obj["label"] = json!(label);
                        obj["value"] = json!(value);
                        obj["note"] = json!(note);
                    }
                    NodeContent::Bar { title, items } => {
                        obj["title"] = json!(title);
                        obj["items"] = json!(items);
                    }
                    NodeContent::Stamp { text } => {
                        obj["text"] = json!(text);
                    }
                    NodeContent::Video {
                        asset,
                        poster,
                        markdown,
                        ..
                    } => {
                        obj["asset"] = json!(asset);
                        obj["poster"] = json!(poster);
                        obj["markdown"] = json!(markdown);
                    }
                }
            }
            obj
        })
        .collect();

    let edges: Vec<Value> = board
        .edges
        .iter()
        .map(|e| {
            let mut obj = json!({
                "id": e.id.to_string(),
                "from": e.from.to_string(),
                "to": e.to.to_string(),
                "label": e.label
            });
            if include_full_content || e.from_side != Side::Auto {
                obj["from_side"] = json!(e.from_side);
            }
            if include_full_content || e.to_side != Side::Auto {
                obj["to_side"] = json!(e.to_side);
            }
            obj
        })
        .collect();

    let frees: Vec<Value> = board
        .frees
        .iter()
        .map(|f| {
            let (kind, text, style) = match &f.content {
                FreeContent::Frame { title, style } => ("frame", title.as_str(), Some(style.as_str())),
                FreeContent::Label { text } => ("label", text.as_str(), None),
                FreeContent::Shape { .. } => ("ellipse", "", None),
            };
            let mut obj = json!({
                "id": f.id.to_string(),
                "kind": kind,
                "text": text,
                "x": f.x,
                "y": f.y,
                "w": f.w,
                "h": f.h
            });
            if let Some(st) = style {
                obj["style"] = json!(st);
            }
            if let Some(gid) = f.group_id {
                obj["group_id"] = json!(gid.to_string());
            }
            obj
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
        "template": board.template.as_str(),
        "node_count": board.nodes.len(),
        "edge_count": board.edges.len(),
        "step_count": board.steps.len(),
        "show_progress": board.show_progress,
        "nodes": nodes,
        "edges": edges,
        "frees": frees,
        "steps": steps,
        "step_names": board.step_names,
        "step_notes": board.step_notes,
        "chapters": chapters
    }))
}

#[derive(Deserialize)]
pub(super) struct EditBoardInput {
    path: String,
    #[serde(default, alias = "set_template")]
    template: Option<TemplateId>,
    #[serde(default)]
    add_nodes: Vec<NodeInput>,
    #[serde(default)]
    update_nodes: Vec<UpdateNodeInput>,
    #[serde(default)]
    delete_nodes: Vec<String>,
    #[serde(default)]
    add_edges: Vec<EdgeInput>,
    #[serde(default)]
    update_edges: Vec<UpdateEdgeInput>,
    #[serde(default)]
    delete_edges: Vec<String>,
    #[serde(default)]
    add_frees: Vec<FreeInput>,
    #[serde(default)]
    update_frees: Vec<UpdateFreeInput>,
    #[serde(default)]
    delete_frees: Vec<String>,
    #[serde(default)]
    lock_groups: Vec<Vec<String>>,
    #[serde(default)]
    unlock_items: Vec<String>,
    #[serde(default)]
    set_steps: Option<Vec<Vec<String>>>,
    #[serde(default)]
    set_step_names: Option<Vec<String>>,
    #[serde(default)]
    set_step_notes: Option<Vec<String>>,
    #[serde(default)]
    set_chapters: Option<Vec<ChapterInput>>,
    #[serde(default)]
    show_progress: Option<bool>,
    #[serde(default)]
    relayout: Option<LayoutMode>,
    #[serde(default)]
    step_layouts: Vec<Value>,
}

#[derive(Deserialize)]
pub(super) struct UpdateNodeInput {
    id: String,
    #[serde(default)]
    style: Option<String>,
    #[serde(default)]
    size: Option<TextSize>,
    #[serde(default)]
    surface: Option<CardSurface>,
    #[serde(default)]
    align: Option<TextAlign>,
    #[serde(default)]
    frame: Option<String>,
    #[serde(default)]
    playback: Option<VideoPlayback>,
    #[serde(default)]
    speed: Option<Value>,
    #[serde(default)]
    trim_start_ms: Option<u32>,
    #[serde(default)]
    trim_end_ms: Option<u32>,
    #[serde(default)]
    muted: Option<bool>,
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
    image_path: Option<String>,
    #[serde(default)]
    video_path: Option<String>,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    value: Option<String>,
    #[serde(default)]
    note: Option<String>,
    #[serde(default)]
    items: Option<Vec<BarItem>>,
    #[serde(default)]
    text: Option<String>,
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
pub(super) struct UpdateEdgeInput {
    id: String,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    from_side: Option<Side>,
    #[serde(default)]
    to_side: Option<Side>,
}

#[derive(Deserialize)]
pub(super) struct UpdateFreeInput {
    id: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    style: Option<String>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    x: Option<f32>,
    #[serde(default)]
    y: Option<f32>,
    #[serde(default)]
    w: Option<f32>,
    #[serde(default)]
    h: Option<f32>,
}

pub(super) fn tool_edit_board(args: Value) -> Result<Value, String> {
    let input: EditBoardInput =
        serde_json::from_value(args).map_err(|e| format!("参数解析失败: {e}"))?;
    let path = ensure_telluma_extension(&expand_tilde(&input.path));
    let mut archive = load_archive(&path).map_err(|e| format!("读取画布失败: {e}"))?;
    if let Some(tpl) = input.template {
        archive.board.template = tpl;
    }
    let template = Template::for_id(archive.board.template);
    let mut image_dims = archive.assets.image_dimensions();
    let mut group_dirty = false;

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
                if idx < archive.board.step_notes.len() {
                    archive.board.step_notes.remove(idx);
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
        archive.board.step_notes =
            normalize_step_notes(archive.board.step_notes.clone(), archive.board.steps.len());
        group_dirty = true;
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
        group_dirty = true;
    }

    // 2. 更新已有节点、连线、自由元素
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
        if let Some(style) = &upd.style
            && !matches!(node.content, NodeContent::Code { .. })
        {
            node.style = template.card_style(&StyleId::new(style.clone())).id.clone();
        }
        if let Some(x) = upd.x {
            node.x = x;
        }
        if let Some(y) = upd.y {
            node.y = y;
        }
        if let Some(w) = upd.w {
            let min_w = if matches!(node.content, NodeContent::Stamp { .. }) {
                80.0
            } else {
                120.0
            };
            node.w = w.max(min_w);
        }
        if let Some(min_h) = upd.min_h {
            node.min_h = min_h.max(0.0);
        }
        if let Some(rot) = upd.rotation {
            node.rotation = rot;
        }
        if upd.image_path.is_some() && !matches!(node.content, NodeContent::Image { .. }) {
            return Err(format!("节点 {} 不是 image 卡片，不能设置 image_path", upd.id));
        }
        if (upd.video_path.is_some()
            || upd.playback.is_some()
            || upd.speed.is_some()
            || upd.trim_start_ms.is_some()
            || upd.trim_end_ms.is_some()
            || upd.muted.is_some())
            && !matches!(node.content, NodeContent::Video { .. })
        {
            return Err(format!(
                "节点 {} 不是 video 卡片，不能设置 video_path / playback / speed / trim / muted",
                upd.id
            ));
        }
        if upd.frame.is_some()
            && !matches!(
                node.content,
                NodeContent::Image { .. } | NodeContent::Video { .. }
            )
        {
            return Err(format!("节点 {} 不是 image 或 video 卡片，不能设置 frame", upd.id));
        }
        let mut video_width_override: Option<f32> = None;
        match &mut node.content {
            NodeContent::Text {
                size,
                surface,
                align,
                markdown,
            } => {
                if let Some(sz) = upd.size {
                    *size = sz;
                }
                if let Some(sf) = upd.surface {
                    *surface = sf;
                }
                if let Some(al) = upd.align {
                    *align = al;
                }
                if let Some(md) = &upd.markdown {
                    *markdown = md.clone();
                }
            }
            NodeContent::Sticky { markdown } => {
                if let Some(md) = &upd.markdown {
                    *markdown = md.clone();
                }
            }
            NodeContent::Image {
                asset,
                crop,
                frame,
                markdown,
            } => {
                if let Some(raw_fr) = upd.frame.as_deref() {
                    *frame = parse_image_frame(raw_fr)?;
                }
                if let Some(md) = &upd.markdown {
                    *markdown = md.clone();
                }
                if let Some(raw_img) = upd.image_path.as_deref() {
                    if raw_img.trim().is_empty() {
                        *asset = None;
                        *crop = None;
                    } else {
                        let key = embed_image_from_path(raw_img, &mut archive.assets, &mut image_dims)?;
                        *asset = Some(key);
                        *crop = None;
                    }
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
            NodeContent::Stat { label, value, note } => {
                if let Some(l) = &upd.label {
                    *label = l.clone();
                }
                if let Some(v) = &upd.value {
                    *value = v.clone();
                }
                if let Some(n) = &upd.note {
                    *note = n.clone();
                }
            }
            NodeContent::Bar { title, items } => {
                if let Some(t) = &upd.title {
                    *title = t.clone();
                }
                if let Some(it) = &upd.items {
                    *items = it.clone();
                }
            }
            NodeContent::Stamp { text } => {
                if let Some(t) = &upd.text {
                    *text = t.clone();
                }
            }
            NodeContent::Video {
                asset,
                poster,
                duration_ms,
                frame,
                playback,
                speed,
                trim_start_ms,
                trim_end_ms,
                muted,
                markdown,
            } => {
                if let Some(raw_fr) = upd.frame.as_deref() {
                    *frame = parse_video_frame(raw_fr)?;
                }
                if let Some(pb) = upd.playback {
                    *playback = pb;
                }
                if let Some(sp_val) = &upd.speed {
                    *speed = parse_video_speed_value(sp_val)?;
                }
                if let Some(m) = upd.muted {
                    *muted = m;
                }
                if let Some(md) = &upd.markdown {
                    *markdown = md.clone();
                }
                let mut media_replaced = false;
                let mut replaced_source_path: Option<PathBuf> = None;
                if let Some(raw_vid) = upd.video_path.as_deref() {
                    media_replaced = true;
                    if raw_vid.trim().is_empty() {
                        *asset = None;
                        *poster = None;
                        *duration_ms = 0;
                        *trim_start_ms = 0;
                        *trim_end_ms = 0;
                    } else {
                        let was_empty = asset.is_none();
                        let emb =
                            embed_video_from_path(raw_vid, &mut archive.assets, &mut image_dims)?;
                        *asset = Some(emb.asset_key);
                        *poster = Some(emb.poster_key);
                        *duration_ms = emb.duration_ms;
                        *trim_start_ms = 0;
                        *trim_end_ms = 0;
                        replaced_source_path = Some(expand_tilde(raw_vid));
                        if upd.w.is_none() && was_empty {
                            video_width_override =
                                Some(recommended_video_card_width(emb.width, emb.height).max(120.0));
                        }
                    }
                }
                if upd.trim_start_ms.is_some() || upd.trim_end_ms.is_some() {
                    let req_start = upd.trim_start_ms.unwrap_or(if media_replaced {
                        0
                    } else {
                        *trim_start_ms
                    });
                    let req_end = upd.trim_end_ms.unwrap_or(if media_replaced {
                        0
                    } else {
                        *trim_end_ms
                    });
                    let (ns, ne) = normalize_video_trim(*duration_ms, req_start, req_end);
                    let trim_changed = ns != *trim_start_ms || ne != *trim_end_ms;
                    *trim_start_ms = ns;
                    *trim_end_ms = ne;
                    if trim_changed && *duration_ms > 0 {
                        let refreshed = if let Some(video_path) = replaced_source_path.as_deref() {
                            extract_trimmed_poster_from_path(
                                video_path,
                                *duration_ms,
                                *trim_start_ms,
                                *trim_end_ms,
                                &mut archive.assets,
                                &mut image_dims,
                            )
                        } else if let Some(asset_key) = asset.as_deref() {
                            extract_trimmed_poster_from_assets(
                                asset_key,
                                *duration_ms,
                                *trim_start_ms,
                                *trim_end_ms,
                                &mut archive.assets,
                                &mut image_dims,
                            )
                        } else {
                            None
                        };
                        if let Some(new_poster) = refreshed {
                            *poster = Some(new_poster);
                        }
                    }
                }
            }
        }
        if let Some(w_override) = video_width_override {
            node.w = w_override;
        }
    }

    for upd in &input.update_edges {
        let target_id = Uuid::parse_str(&upd.id)
            .map(EdgeId)
            .map_err(|_| format!("非法连线 UUID: {}", upd.id))?;
        let edge = archive
            .board
            .edges
            .iter_mut()
            .find(|e| e.id == target_id)
            .ok_or_else(|| format!("连线不存在: {}", upd.id))?;
        if let Some(label) = &upd.label {
            edge.label = label.clone();
        }
        if let Some(from_side) = upd.from_side {
            edge.from_side = from_side;
        }
        if let Some(to_side) = upd.to_side {
            edge.to_side = to_side;
        }
    }

    for upd in &input.update_frees {
        let target_id = Uuid::parse_str(&upd.id)
            .map(FreeId)
            .map_err(|_| format!("非法自由元素 UUID: {}", upd.id))?;
        let free = archive
            .board
            .frees
            .iter_mut()
            .find(|f| f.id == target_id)
            .ok_or_else(|| format!("自由元素不存在: {}", upd.id))?;
        if let Some(x) = upd.x {
            free.x = x;
        }
        if let Some(y) = upd.y {
            free.y = y;
        }
        if let Some(w) = upd.w {
            free.w = w.max(20.0);
        }
        if let Some(h) = upd.h {
            free.h = h.max(20.0);
        }
        match &mut free.content {
            FreeContent::Frame { title, style } => {
                if let Some(t) = &upd.title {
                    *title = t.clone();
                }
                if let Some(s) = &upd.style {
                    *style = template.frame_style(&StyleId::new(s.clone())).id.clone();
                }
            }
            FreeContent::Label { text } => {
                if let Some(t) = &upd.text {
                    *text = t.clone();
                }
            }
            FreeContent::Shape { .. } => {}
        }
    }

    // 3. 新增节点（默认放在现有画布右侧防重叠，若启用 relayout 会重新整理）
    let mut ref_map: HashMap<String, NodeId> = archive
        .board
        .nodes
        .iter()
        .map(|n| (n.id.to_string(), n.id))
        .collect();
    let mut free_ref_map: HashMap<String, FreeId> = archive
        .board
        .frees
        .iter()
        .map(|f| (f.id.to_string(), f.id))
        .collect();
    let mut added_ids: HashMap<String, String> = HashMap::new();
    let mut added_free_ids: HashMap<String, String> = HashMap::new();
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
        let free = build_free_from_input(f, &template, &ref_map, &mut anchors)?;
        free_ref_map.insert(free.id.to_string(), free.id);
        if let Some(k) = f.key.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            if ref_map.contains_key(k) || free_ref_map.contains_key(k) {
                return Err(format!("存在重复的自由元素 key: {k}"));
            }
            free_ref_map.insert(k.to_string(), free.id);
            added_free_ids.insert(k.to_string(), free.id.to_string());
        }
        archive.board.frees.push(free);
    }

    // 4b. 编组锁定与解组
    if !input.unlock_items.is_empty() {
        for item in &input.unlock_items {
            if let Some(&nid) = ref_map.get(item) {
                if let Some(n) = archive.board.nodes.iter_mut().find(|n| n.id == nid) {
                    n.group_id = None;
                }
            } else if let Some(&fid) = free_ref_map.get(item) {
                if let Some(f) = archive.board.frees.iter_mut().find(|f| f.id == fid) {
                    f.group_id = None;
                }
            } else {
                return Err(format!("unlock_items 中找不到对应的节点或自由元素: {item}"));
            }
        }
        group_dirty = true;
    }
    if !input.lock_groups.is_empty() {
        apply_lock_groups(&mut archive.board, &input.lock_groups, &ref_map, &free_ref_map)?;
        group_dirty = false;
    }
    if group_dirty {
        prune_mcp_singleton_groups(&mut archive.board);
    }

    // 5. 可选重设步骤顺序（支持跨步骤重访聚焦，单步内自动去重）
    if let Some(step_refs) = input.set_steps {
        let mut steps = Vec::with_capacity(step_refs.len());
        let mut seen_any = HashSet::new();
        for group in step_refs {
            let mut seen_in_group = HashSet::new();
            let mut ids = Vec::new();
            for item in group {
                let nid = resolve_node_ref(&item, &ref_map)?;
                if seen_in_group.insert(nid) {
                    seen_any.insert(nid);
                    ids.push(nid);
                }
            }
            if !ids.is_empty() {
                steps.push(ids);
            }
        }
        // 把未提及的现有节点补在末尾，满足 Board::validate 完整性
        for node in &archive.board.nodes {
            if seen_any.insert(node.id) {
                steps.push(vec![node.id]);
            }
        }
        archive.board.steps = steps;
        archive.board.step_names =
            normalize_step_names(archive.board.step_names.clone(), archive.board.steps.len());
        archive.board.step_notes =
            normalize_step_notes(archive.board.step_notes.clone(), archive.board.steps.len());
        let step_len = archive.board.steps.len();
        for ch in &mut archive.board.chapters {
            ch.start_step = ch.start_step.min(step_len);
        }
    }

    if let Some(names) = input.set_step_names {
        archive.board.step_names = normalize_step_names(names, archive.board.steps.len());
    }
    if let Some(notes) = input.set_step_notes {
        archive.board.step_notes = normalize_step_notes(notes, archive.board.steps.len());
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
    if !input.step_layouts.is_empty() {
        anchors.step_specs =
            parse_step_layouts(&input.step_layouts, &archive.board.steps, &ref_map)?;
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
    let thumb = render_board_thumbnail_png(
        &archive.board,
        &node_rects,
        &edge_geos,
        &archive.assets,
        &template,
    );
    save_archive(&path, &archive.board, &archive.assets, thumb.as_deref())
        .map_err(|e| format!("保存画布失败: {e}"))?;

    let mut res = json!({
        "ok": true,
        "path": path.to_string_lossy(),
        "template": archive.board.template.as_str(),
        "added_nodes": added_ids,
        "node_count": archive.board.nodes.len(),
        "edge_count": archive.board.edges.len(),
        "free_count": archive.board.frees.len(),
        "step_count": archive.board.steps.len()
    });
    if !added_free_ids.is_empty() {
        res["added_frees"] = json!(added_free_ids);
    }
    Ok(res)
}

pub(super) fn tool_relayout_board(args: Value) -> Result<Value, String> {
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

    let raw_step_layouts: Vec<Value> = args
        .get("step_layouts")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let path = ensure_telluma_extension(&expand_tilde(raw_path));
    let mut archive = load_archive(&path).map_err(|e| format!("读取画布失败: {e}"))?;
    let template = Template::for_id(archive.board.template);
    let image_dims = archive.assets.image_dimensions();

    let id_ref_map: HashMap<String, NodeId> = archive
        .board
        .nodes
        .iter()
        .map(|n| (n.id.to_string(), n.id))
        .collect();
    let step_specs = parse_step_layouts(&raw_step_layouts, &archive.board.steps, &id_ref_map)?;

    let heights_before: HashMap<NodeId, f32> = archive
        .board
        .nodes
        .iter()
        .map(|n| (n.id, measure_node_height_accurate(n, &template, &image_dims)))
        .collect();
    let anchors = LayoutAnchors {
        frame_wraps: infer_existing_frame_wraps(&archive.board, &heights_before),
        step_specs,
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
    let thumb = render_board_thumbnail_png(
        &archive.board,
        &node_rects,
        &edge_geos,
        &archive.assets,
        &template,
    );
    save_archive(&path, &archive.board, &archive.assets, thumb.as_deref())
        .map_err(|e| format!("保存画布失败: {e}"))?;

    Ok(json!({
        "ok": true,
        "path": path.to_string_lossy(),
        "layout": layout.as_str(),
        "node_count": archive.board.nodes.len()
    }))
}

pub(super) fn tool_export_html(args: Value) -> Result<Value, String> {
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
    let include_notes = args
        .get("include_notes")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let open_in_browser = args
        .get("open_in_browser")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let theme_mode = match args.get("theme_mode").and_then(Value::as_str) {
        None | Some("auto") => None,
        Some("light") => Some(ThemeMode::Light),
        Some("dark") => Some(ThemeMode::Dark),
        Some(other) => {
            return Err(format!(
                "不支持的 theme_mode: {other}（可选: auto / light / dark）"
            ));
        }
    };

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
        image_dims: archive.assets.image_dimensions(),
        accent_css: "#007AFF".to_string(),
        lang,
        theme_mode,
        include_notes,
    };
    write_board_html(&out_path, &archive.board, &archive.assets, &options)
        .map_err(|e| format!("导出 HTML 失败: {e}"))?;

    if open_in_browser {
        platform::open_file_in_browser(&out_path);
    }

    Ok(json!({
        "ok": true,
        "source_path": src_path.to_string_lossy(),
        "output_path": out_path.to_string_lossy(),
        "included_notes": include_notes && archive.board.has_any_notes(),
        "theme_mode": match theme_mode {
            None => "auto",
            Some(ThemeMode::Light) => "light",
            Some(ThemeMode::Dark) => "dark",
        }
    }))
}

pub(super) fn tool_open_in_telluma(args: Value) -> Result<Value, String> {
    let raw_path = args
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| "缺少必需参数: path".to_string())?;
    let path = ensure_telluma_extension(&expand_tilde(raw_path));
    if !path.is_file() {
        return Err(format!("文件不存在: {}", path.to_string_lossy()));
    }

    platform::open_file_in_telluma(&path);

    Ok(json!({
        "ok": true,
        "opened": path.to_string_lossy()
    }))
}

#[derive(Deserialize)]
struct RenderPreviewInput {
    path: String,
    #[serde(default = "default_preview_mode")]
    mode: String,
    #[serde(default)]
    aspect: Option<String>,
    #[serde(default)]
    step_index: Option<usize>,
    #[serde(default)]
    show_all: bool,
    #[serde(default)]
    theme_mode: Option<String>,
    #[serde(default)]
    width: Option<u32>,
    #[serde(default)]
    output_path: Option<String>,
}

fn default_preview_mode() -> String {
    "overview".to_string()
}

fn ensure_png_extension(path: &Path) -> PathBuf {
    if path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("png"))
    {
        path.to_path_buf()
    } else {
        let mut os = path.as_os_str().to_os_string();
        os.push(".png");
        PathBuf::from(os)
    }
}

pub(super) fn tool_render_preview(args: Value) -> Result<ToolReply, String> {
    let input: RenderPreviewInput =
        serde_json::from_value(args).map_err(|e| format!("参数解析失败: {e}"))?;
    let src_path = ensure_telluma_extension(&expand_tilde(&input.path));
    let archive = load_archive(&src_path).map_err(|e| format!("读取画布失败: {e}"))?;

    let theme_mode = match input.theme_mode.as_deref() {
        None | Some("light") => ThemeMode::Light,
        Some("dark") => ThemeMode::Dark,
        Some(other) => {
            return Err(format!("不支持的 theme_mode: {other}（可选: light / dark）"));
        }
    };

    let aspect = match input.aspect.as_deref() {
        None | Some("16:9") => PreviewAspect::Landscape16By9,
        Some("9:16") => PreviewAspect::Portrait9By16,
        Some(other) => {
            return Err(format!("不支持的 aspect: {other}（可选: 16:9 / 9:16）"));
        }
    };

    let (mode_str, preview_mode, resolved_step) = match input.mode.as_str() {
        "overview" => ("overview", PreviewMode::Overview, None),
        "step" => {
            let step_count = archive.board.steps.len();
            if step_count == 0 {
                return Err("当前画布没有可播放步骤，无法按 step 模式预览".to_string());
            }
            let idx = input.step_index.unwrap_or(0);
            if idx >= step_count {
                return Err(format!(
                    "step_index={idx} 越界（当前画布共 {step_count} 步，有效范围 0..{}）",
                    step_count - 1
                ));
            }
            (
                "step",
                PreviewMode::Step {
                    step_index: idx,
                    show_all: input.show_all,
                    aspect,
                },
                Some(idx),
            )
        }
        other => {
            return Err(format!("不支持的 mode: {other}（可选: overview / step）"));
        }
    };

    let template = Template::resolve(archive.board.template, theme_mode);
    let target_w = input.width.unwrap_or(match preview_mode {
        PreviewMode::Step {
            aspect: PreviewAspect::Portrait9By16,
            ..
        } => 720,
        _ => 1280,
    });
    let preview = render_board_preview_png(
        &archive.board,
        &archive.assets,
        &template,
        preview_mode,
        target_w,
    )
    .ok_or_else(|| "离屏渲染画布预览失败".to_string())?;

    let saved_path = if let Some(raw_out) = input
        .output_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let out_path = ensure_png_extension(&expand_tilde(raw_out));
        if let Some(parent) = out_path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|e| format!("创建输出目录失败: {e}"))?;
        }
        let tmp = out_path.with_extension(format!("png.{}.tmp", Uuid::new_v4()));
        fs::write(&tmp, &preview.png).map_err(|e| format!("写入 PNG 预览失败: {e}"))?;
        fs::rename(&tmp, &out_path).map_err(|e| format!("保存 PNG 预览失败: {e}"))?;
        Some(out_path)
    } else {
        None
    };

    let mut meta = json!({
        "ok": true,
        "source_path": src_path.to_string_lossy(),
        "template": archive.board.template.as_str(),
        "theme_mode": match theme_mode {
            ThemeMode::Light => "light",
            ThemeMode::Dark => "dark",
        },
        "mode": mode_str,
        "step_count": archive.board.steps.len(),
        "width": preview.width,
        "height": preview.height,
        "bytes": preview.png.len()
    });
    if let Some(idx) = resolved_step {
        meta["step_index"] = json!(idx);
        meta["aspect"] = json!(aspect.as_str());
    }
    if let Some(out) = saved_path {
        meta["output_path"] = json!(out.to_string_lossy());
    }

    Ok(ToolReply {
        json: meta,
        png_image: Some(preview.png),
    })
}

