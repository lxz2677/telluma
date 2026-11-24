//! 动态 MCP 工具 Schema 定义（直接读取当前 Template 枚举）。

use super::*;

// =============================================================================
// 动态工具 Schema（直接读取当前 Template 枚举，永不过期）
// =============================================================================

pub(super) fn build_tools_schema() -> Value {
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
                                "style": {
                                    "type": "string",
                                    "enum": ["default", "sage", "sky", "rose", "lavender"],
                                    "description": "仅 frame 有效：5 色低饱和语义分区样式（默认 default 暖米）"
                                },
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

