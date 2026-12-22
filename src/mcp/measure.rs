//! MCP 节点构造、引用解析与 CoreText 精确测高。

use super::*;

// =============================================================================
// 内部节点构建与 CoreText 精确测高
// =============================================================================

pub(super) fn parse_image_frame(raw: &str) -> Result<ImageFrame, String> {
    match raw.trim() {
        "none" => Ok(ImageFrame::None),
        "window" => Ok(ImageFrame::Window),
        "polaroid" => Ok(ImageFrame::Polaroid),
        other => Err(format!(
            "image 卡片不支持的 frame: {other}（可选: none / window / polaroid）"
        )),
    }
}

pub(super) fn parse_video_frame(raw: &str) -> Result<VideoFrame, String> {
    match raw.trim() {
        "seamless" => Ok(VideoFrame::Seamless),
        "card" => Ok(VideoFrame::Card),
        "window" => Ok(VideoFrame::Window),
        other => Err(format!(
            "video 卡片不支持的 frame: {other}（可选: seamless / card / window）"
        )),
    }
}

pub(super) struct EmbeddedVideo {
    pub(super) asset_key: String,
    pub(super) poster_key: String,
    pub(super) duration_ms: u32,
    pub(super) width: u32,
    pub(super) height: u32,
}

pub(super) fn embed_video_from_path(
    raw_video: &str,
    assets: &mut AssetStore,
    image_dims: &mut HashMap<String, (u32, u32)>,
) -> Result<EmbeddedVideo, String> {
    let video_path = expand_tilde(raw_video);
    if !video_path.is_file() {
        return Err(format!("视频文件不存在: {}", video_path.to_string_lossy()));
    }
    if !is_supported_video_path(&video_path) {
        return Err(format!(
            "不支持的视频格式 ({raw_video})：仅支持 .mp4 / .mov / .m4v"
        ));
    }
    let bytes =
        fs::read(&video_path).map_err(|e| format!("读取本地视频失败 ({raw_video}): {e}"))?;
    let probed = platform::probe_video_file(&video_path)
        .map_err(|e| format!("解析本地视频失败 ({raw_video}): {e}"))?;
    let ext = video_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("mp4");
    let asset_key = assets.insert_bytes(bytes, ext);
    let poster_key = assets.insert_bytes(probed.poster_png.clone(), "png");
    let poster_dims = sniff_image_dimensions(&probed.poster_png)
        .or_else(|| (probed.width > 0 && probed.height > 0).then_some((probed.width, probed.height)));
    if let Some(dims) = poster_dims {
        image_dims.insert(poster_key.clone(), dims);
    }
    Ok(EmbeddedVideo {
        asset_key,
        poster_key,
        duration_ms: probed.duration_ms,
        width: probed.width,
        height: probed.height,
    })
}

pub(super) fn parse_video_speed_value(val: &Value) -> Result<VideoSpeed, String> {
    if let Some(s) = val.as_str() {
        return VideoSpeed::parse_loose(s)
            .ok_or_else(|| format!("非法 video speed: {s}（仅支持 1x / 1.25x / 1.5x / 2x）"));
    }
    if let Some(n) = val.as_f64() {
        return VideoSpeed::from_rate_exact(n)
            .ok_or_else(|| format!("非法 video speed: {n}（仅支持 1 / 1.25 / 1.5 / 2）"));
    }
    Err(format!(
        "非法 video speed: {val}（仅支持 1x / 1.25x / 1.5x / 2x）"
    ))
}

pub(super) fn extract_trimmed_poster_from_path(
    video_path: &Path,
    duration_ms: u32,
    trim_start_ms: u32,
    trim_end_ms: u32,
    assets: &mut AssetStore,
    image_dims: &mut HashMap<String, (u32, u32)>,
) -> Option<String> {
    let target_ms = video_poster_target_ms(duration_ms, trim_start_ms, trim_end_ms);
    let png_bytes = platform::extract_video_frame_png(video_path, target_ms).ok()?;
    let dims = sniff_image_dimensions(&png_bytes);
    let poster_key = assets.insert_bytes(png_bytes, "png");
    if let Some(d) = dims {
        image_dims.insert(poster_key.clone(), d);
    }
    Some(poster_key)
}

pub(super) fn extract_trimmed_poster_from_assets(
    asset_key: &str,
    duration_ms: u32,
    trim_start_ms: u32,
    trim_end_ms: u32,
    assets: &mut AssetStore,
    image_dims: &mut HashMap<String, (u32, u32)>,
) -> Option<String> {
    let bytes = assets.get(asset_key)?;
    let clean_ext: String = Path::new(asset_key)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("mp4")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .take(8)
        .collect();
    let ext = if clean_ext.is_empty() {
        "mp4"
    } else {
        clean_ext.as_str()
    };
    // Use the standard `telluma-video-` prefix so `cleanup_stale_video_temp_files()` reaps it
    // automatically if the MCP process is forcibly terminated mid-extraction.
    let temp_path = std::env::temp_dir().join(format!(
        "telluma-video-{}-mcp-{}.{ext}",
        std::process::id(),
        Uuid::new_v4()
    ));
    if fs::write(&temp_path, bytes).is_err() {
        return None;
    }
    let res = extract_trimmed_poster_from_path(
        &temp_path,
        duration_ms,
        trim_start_ms,
        trim_end_ms,
        assets,
        image_dims,
    );
    let _ = fs::remove_file(&temp_path);
    res
}

pub(super) fn embed_image_from_path(
    raw_img: &str,
    assets: &mut AssetStore,
    image_dims: &mut HashMap<String, (u32, u32)>,
) -> Result<String, String> {
    let img_path = expand_tilde(raw_img);
    let bytes =
        fs::read(&img_path).map_err(|e| format!("读取本地图片失败 ({raw_img}): {e}"))?;
    let ext = img_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png");
    let key = assets.insert_bytes(bytes.clone(), ext);
    if let Some(dims) = sniff_image_dimensions(&bytes)
        .or_else(|| image::image_dimensions(&img_path).ok())
    {
        image_dims.insert(key.clone(), dims);
    }
    Ok(key)
}

pub(super) fn prune_mcp_singleton_groups(board: &mut Board) {
    let mut counts: HashMap<Uuid, usize> = HashMap::new();
    for n in &board.nodes {
        if let Some(g) = n.group_id {
            *counts.entry(g).or_insert(0) += 1;
        }
    }
    for f in &board.frees {
        if let Some(g) = f.group_id {
            *counts.entry(g).or_insert(0) += 1;
        }
    }
    for n in &mut board.nodes {
        if let Some(g) = n.group_id
            && counts.get(&g).copied().unwrap_or(0) < 2
        {
            n.group_id = None;
        }
    }
    for f in &mut board.frees {
        if let Some(g) = f.group_id
            && counts.get(&g).copied().unwrap_or(0) < 2
        {
            f.group_id = None;
        }
    }
}

pub(super) fn apply_lock_groups(
    board: &mut Board,
    groups: &[Vec<String>],
    node_ref_map: &HashMap<String, NodeId>,
    free_ref_map: &HashMap<String, FreeId>,
) -> Result<(), String> {
    for group in groups {
        if group.is_empty() {
            continue;
        }
        let mut node_ids: HashSet<NodeId> = HashSet::new();
        let mut free_ids: HashSet<FreeId> = HashSet::new();
        for item in group {
            if let Some(&nid) = node_ref_map.get(item) {
                node_ids.insert(nid);
            } else if let Some(&fid) = free_ref_map.get(item) {
                free_ids.insert(fid);
            } else {
                return Err(format!("lock_groups 中找不到对应的节点或自由元素: {item}"));
            }
        }
        if node_ids.len() + free_ids.len() < 2 {
            return Err("lock_groups 每个分组至少需要 2 个不同的节点或自由元素".to_string());
        }
        let gid = Uuid::new_v4();
        for n in &mut board.nodes {
            if node_ids.contains(&n.id) {
                n.group_id = Some(gid);
            }
        }
        for f in &mut board.frees {
            if free_ids.contains(&f.id) {
                f.group_id = Some(gid);
            }
        }
    }
    prune_mcp_singleton_groups(board);
    Ok(())
}

pub(super) fn build_node_from_input(
    spec: &NodeInput,
    template: &Template,
    assets: &mut AssetStore,
    image_dims: &mut HashMap<String, (u32, u32)>,
) -> Result<Node, String> {
    let (content, default_style, default_rot) = match spec.kind.as_str() {
        "text" => (
            NodeContent::Text {
                size: spec.size.unwrap_or(TextSize::M),
                surface: spec.surface.unwrap_or_default(),
                align: spec.align.unwrap_or_default(),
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
                Some(embed_image_from_path(raw_img, assets, image_dims)?)
            } else {
                None
            };
            let frame = match spec.frame.as_deref() {
                None => ImageFrame::default(),
                Some(raw) => parse_image_frame(raw)?,
            };
            (
                NodeContent::Image {
                    asset: asset_key,
                    crop: None,
                    frame,
                    markdown: spec.markdown.clone().unwrap_or_default(),
                },
                template.default_image_style.clone(),
                0.0,
            )
        }
        "video" => {
            let frame = match spec.frame.as_deref() {
                None => VideoFrame::default(),
                Some(raw) => parse_video_frame(raw)?,
            };
            let playback = spec.playback.unwrap_or_default();
            let speed = match &spec.speed {
                None => VideoSpeed::default(),
                Some(v) => parse_video_speed_value(v)?,
            };
            let muted = spec.muted.unwrap_or(true);
            let (asset, mut poster, duration_ms, source_path) =
                if let Some(raw_vid) = spec.video_path.as_deref()
                    && !raw_vid.trim().is_empty()
                {
                    let emb = embed_video_from_path(raw_vid, assets, image_dims)?;
                    (
                        Some(emb.asset_key),
                        Some(emb.poster_key),
                        emb.duration_ms,
                        Some(expand_tilde(raw_vid)),
                    )
                } else {
                    (None, None, 0, None)
                };
            let (trim_start_ms, trim_end_ms) = normalize_video_trim(
                duration_ms,
                spec.trim_start_ms.unwrap_or(0),
                spec.trim_end_ms.unwrap_or(0),
            );
            if duration_ms > 0
                && is_video_trimmed(duration_ms, trim_start_ms, trim_end_ms)
                && let Some(video_path) = source_path.as_deref()
                && let Some(new_poster) = extract_trimmed_poster_from_path(
                    video_path,
                    duration_ms,
                    trim_start_ms,
                    trim_end_ms,
                    assets,
                    image_dims,
                )
            {
                poster = Some(new_poster);
            }
            (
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
                    markdown: spec.markdown.clone().unwrap_or_default(),
                },
                template.default_image_style.clone(),
                0.0,
            )
        }
        "stat" => (
            NodeContent::Stat {
                label: spec.label.clone().unwrap_or_default(),
                value: spec.value.clone().unwrap_or_default(),
                note: spec.note.clone().unwrap_or_default(),
            },
            template.default_text_style.clone(),
            0.0,
        ),
        "bar" => (
            NodeContent::Bar {
                title: spec.title.clone().unwrap_or_default(),
                items: spec.items.clone().unwrap_or_default(),
            },
            template.default_text_style.clone(),
            0.0,
        ),
        "stamp" => (
            NodeContent::Stamp {
                text: spec.text.clone().unwrap_or_default(),
            },
            StyleId::accent(),
            -4.0,
        ),
        other => return Err(format!("不支持的卡片类型 kind: {other}")),
    };

    let style = if spec.kind == "code" {
        StyleId::dark()
    } else if let Some(s) = &spec.style {
        template.card_style(&StyleId::new(s.clone())).id.clone()
    } else {
        default_style
    };

    let min_w = if matches!(content, NodeContent::Stamp { .. }) {
        80.0
    } else {
        120.0
    };
    let img_dims = match &content {
        NodeContent::Image {
            asset: Some(key), ..
        } => image_dims.get(key).copied(),
        _ => None,
    };
    let w = spec
        .w
        .unwrap_or_else(|| match &content {
            NodeContent::Video { poster, .. } => {
                let dims = poster.as_deref().and_then(|k| image_dims.get(k).copied());
                match dims {
                    Some((vw, vh)) => recommended_video_card_width(vw, vh),
                    None => recommended_video_card_width(0, 0),
                }
            }
            _ => default_node_width_with_image(&content, img_dims),
        })
        .max(min_w);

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

pub(super) fn build_free_from_input(
    spec: &FreeInput,
    template: &Template,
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
            let style = spec
                .style
                .as_deref()
                .map(|s| template.frame_style(&StyleId::new(s)).id.clone())
                .unwrap_or_else(StyleId::default_slot);
            (
                FreeContent::Frame {
                    title: spec.title.clone().unwrap_or_default(),
                    style,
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

pub(super) fn normalize_step_names(mut names: Vec<String>, step_count: usize) -> Vec<String> {
    names.truncate(step_count);
    for name in &mut names {
        *name = name.trim().to_string();
    }
    while names.last().is_some_and(|s| s.is_empty()) {
        names.pop();
    }
    names
}

pub(super) fn normalize_step_notes(mut notes: Vec<String>, step_count: usize) -> Vec<String> {
    notes.truncate(step_count);
    for note in &mut notes {
        if note.trim().is_empty() {
            note.clear();
        } else {
            *note = note.trim_end().to_string();
        }
    }
    while notes.last().is_some_and(|s| s.trim().is_empty()) {
        notes.pop();
    }
    notes
}

pub(super) fn build_chapters_from_input(input: Vec<ChapterInput>, step_count: usize) -> Vec<Chapter> {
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

pub(super) fn build_steps_from_keys(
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

pub(super) fn resolve_node_ref(key_or_uuid: &str, ref_map: &HashMap<String, NodeId>) -> Result<NodeId, String> {
    if let Some(&id) = ref_map.get(key_or_uuid) {
        return Ok(id);
    }
    Err(format!("找不到对应的节点 key 或 UUID: {key_or_uuid}"))
}

/// 解析与 `steps` 对齐的 `step_layouts` 参数。
///
/// 每项支持：
/// - `null` 或 `{}`：全部走默认自动排布；
/// - 简写字符串：如 `"hero_top"`（步内构图）或 `"below_right"`（相对方位）；
/// - 完整对象：`{ "from": <step_index | node_key | node_uuid>, "dir": <8方位>, "arrange": <构图> }`。
pub(super) fn parse_step_layouts(
    raw: &[Value],
    steps: &[Vec<NodeId>],
    ref_map: &HashMap<String, NodeId>,
) -> Result<Vec<StepLayoutSpec>, String> {
    if raw.is_empty() {
        return Ok(Vec::new());
    }
    let mut specs = Vec::with_capacity(steps.len());
    for (idx, val) in raw.iter().take(steps.len()).enumerate() {
        let spec = match val {
            Value::Null => StepLayoutSpec::default(),
            Value::String(s) => {
                if let Ok(arrange) = serde_json::from_value::<StepArrange>(Value::String(s.clone()))
                {
                    StepLayoutSpec {
                        arrange,
                        ..Default::default()
                    }
                } else if let Ok(dir) =
                    serde_json::from_value::<StepDirection>(Value::String(s.clone()))
                {
                    StepLayoutSpec {
                        dir: Some(dir),
                        ..Default::default()
                    }
                } else {
                    return Err(format!(
                        "step_layouts[{idx}] 字符串 \"{s}\" 既不是有效 arrange（auto/row/column/hero_left/hero_right/hero_top/grid），也不是有效 dir（right/left/below/above/below_right/above_right/below_left/above_left）"
                    ));
                }
            }
            Value::Object(obj) => {
                let arrange = match obj.get("arrange") {
                    None | Some(Value::Null) => StepArrange::Auto,
                    Some(v) => serde_json::from_value::<StepArrange>(v.clone())
                        .map_err(|e| format!("step_layouts[{idx}].arrange 解析失败: {e}"))?,
                };
                let dir = match obj.get("dir") {
                    None | Some(Value::Null) => None,
                    Some(v) => Some(
                        serde_json::from_value::<StepDirection>(v.clone())
                            .map_err(|e| format!("step_layouts[{idx}].dir 解析失败: {e}"))?,
                    ),
                };
                let from_step = match obj.get("from") {
                    None | Some(Value::Null) => None,
                    Some(Value::Number(n)) => {
                        let Some(s_idx) = n.as_u64().map(|v| v as usize) else {
                            return Err(format!("step_layouts[{idx}].from 必须为非负整数步骤索引"));
                        };
                        if s_idx >= steps.len() {
                            return Err(format!(
                                "step_layouts[{idx}].from={s_idx} 越界（共 {} 步）",
                                steps.len()
                            ));
                        }
                        if s_idx >= idx {
                            return Err(format!(
                                "step_layouts[{idx}].from={s_idx} 必须指向当前步骤之前的步骤（< {idx}）"
                            ));
                        }
                        Some(s_idx)
                    }
                    Some(Value::String(key_or_id)) => {
                        let nid = resolve_node_ref(key_or_id, ref_map).map_err(|e| {
                            format!("step_layouts[{idx}].from 引用无效: {e}")
                        })?;
                        let found = steps[..idx]
                            .iter()
                            .position(|group| group.contains(&nid))
                            .ok_or_else(|| {
                                format!(
                                    "step_layouts[{idx}].from=\"{key_or_id}\" 必须指向当前步骤之前已出现的卡片"
                                )
                            })?;
                        Some(found)
                    }
                    Some(other) => {
                        return Err(format!(
                            "step_layouts[{idx}].from 需为前置步骤索引或卡片 key，收到: {other}"
                        ));
                    }
                };
                StepLayoutSpec {
                    arrange,
                    from_step,
                    dir,
                }
            }
            other => {
                return Err(format!(
                    "step_layouts[{idx}] 必须为对象、简写字符串或 null，收到: {other}"
                ));
            }
        };
        specs.push(spec);
    }
    Ok(specs)
}

pub(super) fn expand_tilde(raw: &str) -> PathBuf {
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

pub(super) fn truncate_preview(s: &str, max_chars: usize) -> String {
    let compact: String = s.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" / ");
    if compact.chars().count() <= max_chars {
        compact
    } else {
        let mut out: String = compact.chars().take(max_chars).collect();
        out.push('…');
        out
    }
}

/// 优先调用当前平台原生文字引擎精确测高（与客户端 `card_cache.rs` 同度规），无原生引擎时自动兜底估算。
pub(super) fn measure_node_height_accurate(
    node: &Node,
    template: &Template,
    image_dims: &HashMap<String, (u32, u32)>,
) -> f32 {
    if !platform::has_native_text_metrics() {
        let dims = match &node.content {
            NodeContent::Image { asset, .. } => {
                asset.as_deref().and_then(|k| image_dims.get(k).copied())
            }
            NodeContent::Video { poster, .. } => {
                poster.as_deref().and_then(|k| image_dims.get(k).copied())
            }
            _ => None,
        };
        return estimate_node_height(node, dims);
    }
    {
        use crate::platform::{TextRasterSpec, measure_text_block};
        let content_h = match &node.content {
            NodeContent::Text {
                size,
                surface,
                markdown,
                ..
            } => {
                let m = &template.text_metrics;
                let preset = m.preset(*size);
                let (pad_l, pad_r, pad_y) = surface.paddings(preset.padding);
                let inner_w = (node.w - pad_l - pad_r).max(20.0);
                pad_y * 2.0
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
            NodeContent::Image {
                asset,
                frame,
                markdown,
                ..
            } => {
                let m = &template.image_metrics;
                let tm = &template.text_metrics;
                let (pad_x, top_y, _, _, _) =
                    frame.geometry(m.padding, 12.0, m.image_radius, false);
                let inner_w = (node.w - pad_x * 2.0).max(20.0);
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
                let has_caption = md_h > 0.0;
                let (_, _, bottom_pad, _, _) =
                    frame.geometry(m.padding, 12.0, m.image_radius, has_caption);
                let meta_h = if has_caption {
                    m.block_gap + md_h + 4.0
                } else {
                    0.0
                };
                top_y + img_h + meta_h + bottom_pad
            }
            NodeContent::Code { .. } => {
                return estimate_node_height(node, None);
            }
            NodeContent::Stat { label, value, note } => {
                let pad_x = 26.0_f32;
                let pad_y = 22.0_f32;
                let inner_w = (node.w.max(120.0) - pad_x * 2.0).max(60.0);
                let mut y = pad_y;
                if !label.trim().is_empty() {
                    let (_, h) = measure_text_block(&TextRasterSpec {
                        text: label.trim(),
                        mono: false,
                        font_size: 13.0,
                        font_weight: 600.0,
                        line_height: 13.0 * 1.35,
                        color: [0.0; 4],
                        max_width: Some(inner_w),
                        spans: &[],
                        scale: 2.0,
                    });
                    y += h + 8.0;
                }
                let val_t = if value.trim().is_empty() { "—" } else { value.trim() };
                let val_sz = crate::model::stat_value_font_size(val_t, node.w.max(120.0));
                let (_, vh) = measure_text_block(&TextRasterSpec {
                    text: val_t,
                    mono: false,
                    font_size: val_sz,
                    font_weight: 700.0,
                    line_height: val_sz * 1.08,
                    color: [0.0; 4],
                    max_width: Some(inner_w),
                    spans: &[],
                    scale: 2.0,
                });
                y += vh;
                if !note.trim().is_empty() {
                    y += 10.0;
                    let (_, nh) = measure_text_block(&TextRasterSpec {
                        text: note.trim(),
                        mono: false,
                        font_size: 13.5,
                        font_weight: 400.0,
                        line_height: 13.5 * 1.45,
                        color: [0.0; 4],
                        max_width: Some(inner_w),
                        spans: &[],
                        scale: 2.0,
                    });
                    y += nh;
                }
                y + pad_y
            }
            NodeContent::Bar { title, items } => {
                let pad_x = 24.0_f32;
                let pad_y = 22.0_f32;
                let inner_w = (node.w.max(120.0) - pad_x * 2.0).max(80.0);
                let mut y = pad_y;
                if !title.trim().is_empty() {
                    let (_, th) = measure_text_block(&TextRasterSpec {
                        text: title.trim(),
                        mono: false,
                        font_size: 16.0,
                        font_weight: 600.0,
                        line_height: 16.0 * 1.35,
                        color: [0.0; 4],
                        max_width: Some(inner_w),
                        spans: &[],
                        scale: 2.0,
                    });
                    y += th + 14.0;
                }
                if items.is_empty() {
                    y += 34.0;
                } else {
                    for (idx, item) in items.iter().enumerate() {
                        if idx > 0 {
                            y += 12.0;
                        }
                        let disp = item.display_text();
                        let (dw, dh) = measure_text_block(&TextRasterSpec {
                            text: &disp,
                            mono: false,
                            font_size: 13.0,
                            font_weight: 600.0,
                            line_height: 13.0 * 1.35,
                            color: [0.0; 4],
                            max_width: None,
                            spans: &[],
                            scale: 2.0,
                        });
                        let lbl_max = (inner_w - dw - 10.0).max(40.0);
                        let lh = if item.label.trim().is_empty() {
                            13.5 * 1.35
                        } else {
                            measure_text_block(&TextRasterSpec {
                                text: item.label.trim(),
                                mono: false,
                                font_size: 13.5,
                                font_weight: 500.0,
                                line_height: 13.5 * 1.35,
                                color: [0.0; 4],
                                max_width: Some(lbl_max),
                                spans: &[],
                                scale: 2.0,
                            })
                            .1
                        };
                        y += lh.max(dh) + 6.0 + 10.0;
                    }
                }
                y + pad_y
            }
            NodeContent::Stamp { text } => {
                let pad_x = 18.0_f32;
                let pad_y = 9.5_f32;
                let inner_w = (node.w.max(80.0) - pad_x * 2.0).max(40.0);
                let label = if text.trim().is_empty() { "STAMP" } else { text.trim() };
                let (_, th) = measure_text_block(&TextRasterSpec {
                    text: label,
                    mono: false,
                    font_size: 14.5,
                    font_weight: 700.0,
                    line_height: 14.5 * 1.25,
                    color: [0.0; 4],
                    max_width: Some(inner_w),
                    spans: &[],
                    scale: 2.0,
                });
                pad_y * 2.0 + th
            }
            NodeContent::Video {
                poster,
                frame,
                markdown,
                ..
            } => {
                let style = template.card_style(&node.style);
                let m = &template.image_metrics;
                let tm = &template.text_metrics;
                let (pad_x, top_y, _, _, _) =
                    frame.geometry(m.padding, style.radius, m.image_radius, false);
                let inner_w = (node.w - pad_x * 2.0).max(20.0);
                let dims = poster.as_deref().and_then(|k| image_dims.get(k).copied());
                let media_h = match dims {
                    Some((iw, ih)) if iw > 0 && ih > 0 => {
                        (inner_w * (ih as f32 / iw as f32)).clamp(120.0, 960.0)
                    }
                    _ => (inner_w * 9.0 / 16.0).clamp(160.0, 420.0),
                };
                if matches!(frame, VideoFrame::Seamless) {
                    media_h
                } else {
                    let md_h = if markdown.trim().is_empty() {
                        0.0
                    } else {
                        measure_markdown_coretext(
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
                        )
                    };
                    let has_caption = md_h > 0.0;
                    let (_, _, bottom_pad, _, _) =
                        frame.geometry(m.padding, style.radius, m.image_radius, has_caption);
                    let meta_h = if has_caption {
                        m.block_gap + md_h + 4.0
                    } else {
                        0.0
                    };
                    top_y + media_h + meta_h + bottom_pad
                }
            }
        };
        content_h
            .ceil()
            .max(node.min_h)
            .max(min_node_height_floor(&node.content))
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn measure_markdown_coretext(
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
                let plain = crate::engine::parse_inline_markup(&t).text;
                y += measure(&plain, title_size, title_weight, title_size * title_lh, inner_w);
            }
            MarkdownBlock::Heading2(t) => {
                let sz = (title_size * 0.78).max(body_size + 1.5);
                let plain = crate::engine::parse_inline_markup(&t).text;
                y += measure(&plain, sz, title_weight, sz * title_lh, inner_w);
            }
            MarkdownBlock::Heading3(t) => {
                let sz = (title_size * 0.64).max(body_size + 1.0);
                let plain = crate::engine::parse_inline_markup(&t).text;
                y += measure(&plain, sz, title_weight, sz * title_lh, inner_w);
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

