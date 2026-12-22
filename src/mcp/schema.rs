//! 动态 MCP 工具 Schema 定义（直接读取当前 Template 枚举）。

use super::*;

// =============================================================================
// 动态工具 Schema（直接读取当前 Template 枚举，永不过期）
// =============================================================================

pub(super) fn build_tools_schema() -> Value {
    let beige = Template::for_id(TemplateId::Beige);
    let template_enum: Vec<&str> = TemplateId::ALL.iter().map(|t| t.as_str()).collect();
    let style_enum: Vec<&str> = beige.card_styles.iter().map(|s| s.id.as_str()).collect();
    let frame_style_enum: Vec<&str> = beige.frame_styles.iter().map(|s| s.id.as_str()).collect();
    let layout_enum: Vec<&str> = LayoutMode::ALL.iter().map(|m| m.as_str()).collect();
    let auto_layout_enum: Vec<&str> = LayoutMode::AUTO_ALL.iter().map(|m| m.as_str()).collect();
    let arrange_enum: Vec<&str> = StepArrange::ALL.iter().map(|a| a.as_str()).collect();
    let dir_enum: Vec<&str> = StepDirection::ALL.iter().map(|d| d.as_str()).collect();
    let lang_enum = ["python", "typescript", "javascript", "rust", "shell", "json"];
    let step_layouts_schema = json!({
        "type": "array",
        "description": "可选：与 steps 1:1 对齐的单步构图与二维走位指令（省略或传 null/{} 走自动排布）。每项可传对象 { from?, dir?, arrange? } 或简写字符串（如 \"hero_top\"、\"below_right\"）：arrange（所有自动布局均生效）支持 auto/row/column/hero_left/hero_right/hero_top/grid；from/dir（story_map 生效）控制该步挂在哪个前置步骤（0-based 步索引或卡片 key）的哪个方向（right/left/below/above/below_right/above_right/below_left/above_left），引擎自动测高防重叠。",
        "items": {
            "oneOf": [
                { "type": "null" },
                { "type": "string" },
                {
                    "type": "object",
                    "properties": {
                        "from": {
                            "description": "仅 story_map 有效：相对锚定的前置步骤 0-based 索引，或前置卡片 key/UUID（省略时自动衔接上一步或连线父步骤）"
                        },
                        "dir": {
                            "type": "string",
                            "enum": dir_enum,
                            "description": "仅 story_map 有效：相对锚点步骤的 8 方位落位"
                        },
                        "arrange": {
                            "type": "string",
                            "enum": arrange_enum,
                            "description": "步内多卡构图：auto（自动）、row（水平并排）、column（上下堆叠）、hero_left（左1主卡+右副卡竖叠）、hero_right（左副卡竖叠+右1主卡）、hero_top（上1横跨主卡+下方并排）、grid（2列紧凑网格）"
                        }
                    }
                }
            ]
        }
    });
    let bar_items_schema = json!({
        "type": "array",
        "description": "仅 bar 卡片有效：2–6 行横向比例对比条",
        "items": {
            "type": "object",
            "required": ["label", "value"],
            "properties": {
                "label": { "type": "string" },
                "value": { "type": "number", "description": "用于归一化柱长的非负数值" },
                "display": { "type": "string", "description": "可选右侧显示文本（如 120 FPS、92%）；省略时显示数值" }
            }
        }
    });
    let node_props = json!({
        "key": { "type": "string" },
        "kind": { "type": "string", "enum": ["text", "sticky", "code", "image", "video", "stat", "bar", "stamp"] },
        "style": { "type": "string", "enum": style_enum, "description": "卡片样式槽位，可通过 list_templates 查看全部" },
        "size": { "type": "string", "enum": ["s", "m", "l"], "description": "仅 text 卡片有效" },
        "surface": { "type": "string", "enum": ["solid", "outline", "plain", "callout"], "description": "仅 text 卡片有效：solid（标准实底卡，默认）、outline（透明细线框）、plain（无框裸排大字，无播放框环）、callout（不透明哑光轻着色结论卡，无播放框环）" },
        "align": { "type": "string", "enum": ["left", "center"], "description": "仅 text 卡片有效：标题与段落水平对齐方式（默认 left，可选 center 居中大标题/金句）" },
        "markdown": { "type": "string", "description": "text/sticky/image/video 卡片的 Markdown 正文（video 仅在 frame 为 card/window 时渲染下方图注）" },
        "lang": { "type": "string", "enum": lang_enum, "description": "仅 code 卡片有效" },
        "code": { "type": "string", "description": "仅 code 卡片有效" },
        "title": { "type": "string", "description": "code 或 bar 卡片标题" },
        "file": { "type": "string", "description": "code 卡片文件名" },
        "line_numbers": { "type": "boolean", "description": "code 卡片是否显示行号" },
        "image_path": { "type": "string", "description": "仅 image 卡片有效：本地图片绝对路径，将自动内嵌进 .telluma" },
        "video_path": { "type": "string", "description": "仅 video 卡片有效：本地视频绝对路径（.mp4 / .mov / .m4v），自动探测尺寸、时长与 95% 末帧封面 PNG 并内嵌进 .telluma" },
        "frame": { "type": "string", "enum": ["none", "window", "polaroid", "seamless", "card"], "description": "image 外框（none 默认 / window / polaroid）或 video 外框（seamless 无框融底默认 / card 圆角卡片 / window macOS 顶栏窗口）" },
        "playback": { "type": "string", "enum": ["hold", "loop"], "description": "仅 video 卡片有效：播放模式（hold 播完定格末帧默认 / loop 停留期间无缝循环）" },
        "speed": {
            "oneOf": [
                { "type": "string", "enum": ["1x", "1.25x", "1.5x", "2x"] },
                { "type": "number", "enum": [1, 1.25, 1.5, 2] }
            ],
            "description": "仅 video 卡片有效：播放倍速预设（默认 1x，支持字符串 1x/1.25x/1.5x/2x 或数值 1/1.25/1.5/2）"
        },
        "trim_start_ms": { "type": "integer", "minimum": 0, "description": "仅 video 卡片有效：无损掐头起播时间（毫秒，默认 0）" },
        "trim_end_ms": { "type": "integer", "minimum": 0, "description": "仅 video 卡片有效：无损去尾结束时间（毫秒，0 表示播到原视频结尾）" },
        "muted": { "type": "boolean", "description": "仅 video 卡片有效：是否静音播放（默认 true）" },
        "label": { "type": "string", "description": "仅 stat 卡片有效：顶部指标眉标（如 渲染帧率）" },
        "value": { "type": "string", "description": "仅 stat 卡片有效：超大核心数字（如 120 FPS、99.8%、3.2x）" },
        "note": { "type": "string", "description": "仅 stat 卡片有效：底部可选简短补充说明" },
        "items": bar_items_schema,
        "text": { "type": "string", "description": "仅 stamp 卡片有效：印章贴纸短词（如 核心结论、VERIFIED）" },
        "x": { "type": "number", "description": "可选：手动 X 坐标" },
        "y": { "type": "number", "description": "可选：手动 Y 坐标" },
        "w": { "type": "number", "description": "可选：自定义宽度（省略时按内容或视频尺寸自动推荐）" },
        "min_h": { "type": "number" },
        "rotation": { "type": "number", "description": "可选旋转角度（便签默认 -1.8°，印章默认 -4°）" }
    });

    let update_node_props = json!({
        "id": { "type": "string" },
        "style": { "type": "string", "enum": style_enum },
        "size": { "type": "string", "enum": ["s", "m", "l"] },
        "surface": { "type": "string", "enum": ["solid", "outline", "plain", "callout"] },
        "align": { "type": "string", "enum": ["left", "center"] },
        "markdown": { "type": "string" },
        "code": { "type": "string" },
        "title": { "type": "string" },
        "file": { "type": "string" },
        "lang": { "type": "string", "enum": lang_enum },
        "line_numbers": { "type": "boolean" },
        "image_path": { "type": "string", "description": "仅 image 卡片有效：替换内嵌本地图片路径（传空字符串清空图片）" },
        "video_path": { "type": "string", "description": "仅 video 卡片有效：替换内嵌本地视频路径（.mp4/.mov/.m4v，传空字符串清空视频与封面）" },
        "frame": { "type": "string", "enum": ["none", "window", "polaroid", "seamless", "card"] },
        "playback": { "type": "string", "enum": ["hold", "loop"], "description": "仅 video 卡片有效" },
        "speed": {
            "oneOf": [
                { "type": "string", "enum": ["1x", "1.25x", "1.5x", "2x"] },
                { "type": "number", "enum": [1, 1.25, 1.5, 2] }
            ],
            "description": "仅 video 卡片有效：播放倍速预设（1x/1.25x/1.5x/2x 或数值 1/1.25/1.5/2）"
        },
        "trim_start_ms": { "type": "integer", "minimum": 0, "description": "仅 video 卡片有效：无损掐头起播时间（毫秒，0 还原开头）" },
        "trim_end_ms": { "type": "integer", "minimum": 0, "description": "仅 video 卡片有效：无损去尾结束时间（毫秒，0 还原结尾）" },
        "muted": { "type": "boolean", "description": "仅 video 卡片有效" },
        "label": { "type": "string", "description": "仅 stat 卡片有效" },
        "value": { "type": "string", "description": "仅 stat 卡片有效" },
        "note": { "type": "string", "description": "仅 stat 卡片有效" },
        "items": bar_items_schema,
        "text": { "type": "string", "description": "仅 stamp 卡片有效" },
        "x": { "type": "number" },
        "y": { "type": "number" },
        "w": { "type": "number" },
        "min_h": { "type": "number" },
        "rotation": { "type": "number" }
    });

    Value::Array(vec![
        json!({
            "name": "list_templates",
            "description": "查询当前 Telluma 支持的所有模板及其浅/深色精确设计 Token（themes.light / themes.dark 含 canvas_bg、dot_color、highlight、edge、card_styles、code_theme，便于制作无缝融底的 Remotion/Manim 视频动效卡）、卡片类型（含 video、video_frames、video_playbacks、video_speeds）、代码语言、自由元素、自动布局模式与 Markdown 语法。创建画布或动效前建议先调用一次。",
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
                    "template": {
                        "type": "string",
                        "enum": template_enum,
                        "default": "beige",
                        "description": "画布视觉模板（100% 同构可随时热切换）：beige（暖米纸张，默认）、slate（工程岩灰，适合技术/代码/架构）、editorial（画报墨白，适合观点宣言/设计评审）"
                    },
                    "layout": {
                        "type": "string",
                        "enum": layout_enum,
                        "default": "flow_horizontal",
                        "description": "自动布局模式：story_map（推荐默认：二维无限画布漫游，支持 step_layouts 相对锚点与8方位分支并0重叠）、chapter_map（全自动二维章节/蛇形地图，全景贴合16:9）、flow_horizontal（左到右短流程）、flow_vertical（上到下分层流）、radial（第1步居中360°放射）、manual（保留手动坐标）"
                    },
                    "nodes": {
                        "type": "array",
                        "description": "卡片列表，每张卡声明唯一短 key（用于连线、分组与步序引用）",
                        "items": {
                            "type": "object",
                            "required": ["key", "kind"],
                            "properties": node_props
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
                                "key": { "type": "string", "description": "可选短 key（可用于 lock_groups 将自由元素与卡片编组锁定）" },
                                "title": { "type": "string", "description": "frame 分组框标题" },
                                "text": { "type": "string", "description": "label 自由文字内容" },
                                "wrap_nodes": { "type": "array", "items": { "type": "string" }, "description": "frame 自动包裹的卡片 key 列表" },
                                "above_node": { "type": "string", "description": "label 自动锚定到指定卡片上方" },
                                "below_node": { "type": "string", "description": "label 自动锚定到指定卡片下方" },
                                "around_node": { "type": "string", "description": "ellipse 自动圈住指定卡片" },
                                "style": {
                                    "type": "string",
                                    "enum": frame_style_enum,
                                    "description": "仅 frame 有效：低饱和语义分区样式（默认 default 暖米，可通过 list_templates 查看全部）"
                                },
                                "x": { "type": "number" },
                                "y": { "type": "number" },
                                "w": { "type": "number" },
                                "h": { "type": "number" }
                            }
                        }
                    },
                    "lock_groups": {
                        "type": "array",
                        "description": "可选：编组锁定列表，每个子数组包含 ≥2 个需要整体移动的卡片或自由元素 key。",
                        "items": { "type": "array", "items": { "type": "string" } }
                    },
                    "steps": {
                        "type": "array",
                        "description": "播放顺序：二维卡片 key 数组，同一步内的多张卡将同屏揭示；同一张卡可在后续步骤再次出现（重访聚焦，平滑飞回该卡而不重新隐藏）。镜头节奏建议：单步口播控制在 10–20 秒；对需要逐一详讲的并列卡片优先先单卡逐个展开，再在后续步用多卡重访合框对比，避免把多张长内容卡塞进同一步导致镜头久停。省略时按节点顺序一人一步。",
                        "items": { "type": "array", "items": { "type": "string" } }
                    },
                    "step_layouts": step_layouts_schema.clone(),
                    "step_names": {
                        "type": "array",
                        "description": "可选：与 steps 对齐的自定义步骤可读名称（仅显示在编辑态播放顺序面板，空字符串回退到卡片自动提炼名）。",
                        "items": { "type": "string" }
                    },
                    "step_notes": {
                        "type": "array",
                        "description": "可选：与 steps 对齐的演讲讲稿 / 口播提词（支持多行自然口语，仅在演讲者视图与编辑态底部讲稿栏显示，不出现在主演示画布）。",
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
            "description": "读取已有 .telluma 画布文件，返回结构摘要（模板、节点 ID/类型/样式/位置/文案、连线、自由元素、编组锁定与当前播放步序）；传 include_full_content: true 可获取完整未截断的正文与代码内容。",
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": {
                    "path": { "type": "string", "description": ".telluma 文件路径" },
                    "include_full_content": {
                        "type": "boolean",
                        "default": false,
                        "description": "是否返回完整未截断的 markdown / code / title / file / line_numbers 及连线锚点方向（默认 false 仅返回精简预览；准备精准局部修改时建议传 true）"
                    }
                }
            }
        }),
        json!({
            "name": "edit_board",
            "description": "对已有 .telluma 画布做批量增量修改（切换视觉模板、增删改卡片、连线、自由元素、编组锁定与播放步序），可选在改完后重新自动布局。",
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": {
                    "path": { "type": "string", "description": ".telluma 文件路径" },
                    "template": {
                        "type": "string",
                        "enum": template_enum,
                        "description": "可选：切换画布视觉模板（beige 暖米纸张 / slate 工程岩灰 / editorial 画报墨白，同构零布局漂移）"
                    },
                    "add_nodes": { "type": "array", "items": { "type": "object" }, "description": "新增卡片（结构同 create_board.nodes）" },
                    "update_nodes": {
                        "type": "array",
                        "description": "按 node UUID 更新已有卡片字段",
                        "items": {
                            "type": "object",
                            "required": ["id"],
                            "properties": update_node_props
                        }
                    },
                    "delete_nodes": { "type": "array", "items": { "type": "string" }, "description": "待删除的节点 UUID 列表（自动清理关联连线、步骤与孤立编组）" },
                    "add_edges": { "type": "array", "items": { "type": "object" }, "description": "新增连线（from/to 支持已有节点 UUID 或本次 add_nodes 的 key）" },
                    "update_edges": {
                        "type": "array",
                        "description": "按连线 UUID 更新已有连线的标签或锚点方向",
                        "items": {
                            "type": "object",
                            "required": ["id"],
                            "properties": {
                                "id": { "type": "string" },
                                "label": { "type": "string" },
                                "from_side": { "type": "string", "enum": ["auto", "top", "right", "bottom", "left"] },
                                "to_side": { "type": "string", "enum": ["auto", "top", "right", "bottom", "left"] }
                            }
                        }
                    },
                    "delete_edges": { "type": "array", "items": { "type": "string" }, "description": "待删除连线 UUID 列表" },
                    "add_frees": { "type": "array", "items": { "type": "object" }, "description": "新增自由元素（结构同 create_board.frees）" },
                    "update_frees": {
                        "type": "array",
                        "description": "按自由元素 UUID 更新分组框标题/颜色、自由标签文案或位置尺寸",
                        "items": {
                            "type": "object",
                            "required": ["id"],
                            "properties": {
                                "id": { "type": "string" },
                                "title": { "type": "string", "description": "仅 frame 有效：更新分组框标题" },
                                "style": { "type": "string", "enum": frame_style_enum, "description": "仅 frame 有效：更新语义分区样式" },
                                "text": { "type": "string", "description": "仅 label 有效：更新自由标签内容" },
                                "x": { "type": "number" },
                                "y": { "type": "number" },
                                "w": { "type": "number" },
                                "h": { "type": "number" }
                            }
                        }
                    },
                    "delete_frees": { "type": "array", "items": { "type": "string" }, "description": "待删除自由元素 UUID 列表" },
                    "lock_groups": {
                        "type": "array",
                        "description": "可选：编组锁定列表，每个子数组包含 ≥2 个节点/自由元素 UUID（或本次 add_nodes / add_frees 的 key）",
                        "items": { "type": "array", "items": { "type": "string" } }
                    },
                    "unlock_items": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "可选：解除指定节点或自由元素 UUID 的编组锁定（自动清理剩余不足 2 项的孤立组）"
                    },
                    "set_steps": {
                        "type": "array",
                        "description": "可选：重新指定完整播放顺序（元素为节点 UUID 或本次 add_nodes 的 key；允许同一节点在不同步骤重访聚焦，建议对需逐一详讲的并列卡片先单卡展开再多卡重访合框；未提及的现有节点自动补在末尾）",
                        "items": { "type": "array", "items": { "type": "string" } }
                    },
                    "set_step_names": {
                        "type": "array",
                        "description": "可选：替换与步骤对齐的自定义步骤可读名称列表（传 [] 清空）",
                        "items": { "type": "string" }
                    },
                    "set_step_notes": {
                        "type": "array",
                        "description": "可选：替换与步骤对齐的演讲讲稿 / 口播提词列表（传 [] 清空全部讲稿）",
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
                    "relayout": { "type": "string", "enum": layout_enum, "description": "可选：修改完成后重新运行自动布局" },
                    "step_layouts": step_layouts_schema.clone()
                }
            }
        }),
        json!({
            "name": "relayout_board",
            "description": "对已有 .telluma 画布按指定布局模式（story_map / chapter_map / flow_horizontal / flow_vertical / radial）一键重新整理所有卡片与分组框，可选传 step_layouts 定制单步构图与二维走位。",
            "inputSchema": {
                "type": "object",
                "required": ["path", "layout"],
                "properties": {
                    "path": { "type": "string", "description": ".telluma 文件路径" },
                    "layout": { "type": "string", "enum": auto_layout_enum },
                    "step_layouts": step_layouts_schema
                }
            }
        }),
        json!({
            "name": "render_preview",
            "description": "离屏真实渲染 .telluma 画布为高清 PNG（返回内嵌图片供视觉自检，并可选保存到本地 output_path 作封面或文章配图）。支持全图总览（overview，16:10）与指定步骤的真实 16:9 横屏 / 9:16 竖屏播放视角（step），支持浅/深主题与自定义分辨率。",
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": {
                    "path": { "type": "string", "description": "源 .telluma 文件路径" },
                    "mode": {
                        "type": "string",
                        "enum": ["overview", "step"],
                        "default": "overview",
                        "description": "预览模式：overview（完整全图 16:10，不受 aspect 影响，检查整体结构与连线）或 step（按指定 step_index 的真实播放镜头渲染，支持 16:9 横屏与 9:16 竖屏）"
                    },
                    "aspect": {
                        "type": "string",
                        "enum": ["16:9", "9:16"],
                        "default": "16:9",
                        "description": "仅 mode=step 有效：播放视角画幅比例（默认 16:9 横屏；传 9:16 按真实竖屏播放镜头渲染；overview 模式保持 16:10 不受影响）"
                    },
                    "step_index": {
                        "type": "integer",
                        "minimum": 0,
                        "description": "仅 mode=step 有效：0-based 播放步骤索引（省略默认 0）"
                    },
                    "show_all": {
                        "type": "boolean",
                        "default": false,
                        "description": "仅 mode=step 有效：默认 false 按真实播放态隐藏未揭示卡片；设为 true 可在该步镜头下显示全部卡片"
                    },
                    "theme_mode": {
                        "type": "string",
                        "enum": ["light", "dark"],
                        "default": "light",
                        "description": "预览浅色或深色主题（默认 light）"
                    },
                    "width": {
                        "type": "integer",
                        "minimum": 360,
                        "maximum": 2560,
                        "description": "输出 PNG 宽度像素（mode=step 且 aspect=9:16 时默认 720，范围 360~1440，导出高清竖屏可传 1080；其余默认 1280，范围 640~2560，导出高清横屏可传 1920 或 2560）"
                    },
                    "output_path": {
                        "type": "string",
                        "description": "可选：同时将渲染出的 PNG 保存到该本地路径（支持 ~，自动补 .png 后缀并创建父目录）"
                    }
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
                    "include_notes": { "type": "boolean", "default": false, "description": "可选：是否将画布中的演讲讲稿一并导出进 HTML 供离线浏览器按 P 打开双屏演讲者视图使用（默认 false 保护隐私；自用讲课请设为 true）" },
                    "theme_mode": { "type": "string", "enum": ["auto", "light", "dark"], "default": "auto", "description": "可选初始主题：auto（默认，跟随浏览者系统深/浅色且可在页面 HUD 切换）、light（初始浅色）、dark（初始深色）" },
                    "open_in_browser": { "type": "boolean", "default": false, "description": "导出后是否在默认浏览器中打开" }
                }
            }
        }),
        json!({
            "name": "open_in_telluma",
            "description": "调用桌面 Telluma 应用打开指定 .telluma 画布；若该画布已在桌面端打开，则自动热刷新为最新磁盘内容（可 ⌘Z 撤销），方便用户即时查看、微调或进入播放录屏。",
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

