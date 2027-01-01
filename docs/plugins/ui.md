# Phira Pro 界面插件 API v6–v7

本文介绍 v6 起提供的基础控件。接管首页与本地谱库、访问曲绘、打开子页面、直接启动游玩和逐帧补间动画见 [v7 开发手册](ui-v7.md) 及 [Prism 示例](examples/prism/main.rhai)。

想调整现有按钮的位置，可以从 [原生槽位](#原生槽位) 开始。想做一个新工具，可以用 `uiPage` 打开独立面板。想重做首页，请看 [Orbit 的清单](examples/orbit/manifest.json) 和 [完整脚本](examples/orbit/main.rhai)。通用安装规则、其他回调和源码入口见[插件开发说明](README.md)。

## 十分钟做一个面板

新建一个空目录，放入下面两个 UTF-8 文件。这个示例只在用户点开面板时显示计数器。每次按下按钮，脚本会收到一个控件事件，返回更新后的计数和按钮文字。

**manifest.json**

```json
{
  "api": 6,
  "id": "example.counter",
  "name": "计数器",
  "version": "1.0.0",
  "uiPage": "计数器",
  "permissions": ["ui.render", "ui.interact"],
  "settings": { "accent": "#7CEAC5" }
}
```

**main.rhai**

```rhai
fn on_ui(ctx, settings) {
    if ctx.page != "panel" { return #{ refresh_hz: 0 }; }
    let s = ctx.state;
    if !s.contains("count") { s.count = 0; }
    for e in ctx.events {
        if e.id == "add" && e.kind == "click" { s.count += 1; }
    }
    #{
        state: s,
        refresh_hz: 0,
        nodes: [
            #{ kind: "button", id: "add", text: "次数  " + s.count,
               rect: [0, 0, 0.52, 0.15], anchor: [0.5, 0.5],
               color: settings.accent, fg: "#132133", radius: 0.035 }
        ]
    }
}
```

在该目录中执行 `python -m zipfile -c counter.zip manifest.json main.rhai`。打开「设置 → 通用 → 插件管理」，导入 ZIP，启用插件，点「打开面板」。返回管理页，点「保存界面」可以让计数在重启后保留。省略 `uiPage` 就不会出现面板入口。标题需为 1–20 个字符，不能全是空白或含控制字符。

在仓库根目录打包 Orbit 可执行以下命令。

```sh
python -m zipfile -c orbit.zip docs/plugins/examples/orbit/manifest.json docs/plugins/examples/orbit/main.rhai
```

## 权限与页面

| 权限 | 功能 |
| --- | --- |
| `ui.render` | 必选。实现 `on_ui(ctx, settings)`，绘制图形、文字、图片和进度条，可声明独立面板 |
| `ui.interact` | 在菜单和自己的面板前景添加按钮、开关、滑条和拖动区域 |
| `ui.layout` | 临时移动或缩放原生 HUD 槽位、调整行高。整页替换还需 `ui.interact` |
| `ui.game` | 在普通游玩场景的 HUD 可见时接收局内只读信息，绘制自定义 HUD |

上述权限均要求 `api` 至少为 6。声明后三项时也要声明 `ui.render`。只绘制界面无需 `overlay.draw`。原有的 `on_frame`、`hud` 文字、模型难度面板仍沿用原接口。读取谱面和结算仍须单独声明对应权限并实现相应回调。

| `ctx.page` | 支持的界面 |
| --- | --- |
| `home` | 首页，可添加前后景、交互、原生布局、导航和整页替换 |
| `library`、`favorites`、`history`、`respack`、`message`、`blacklist` | 谱面库、收藏、历史、资源包、消息、黑名单。可用前后景、交互和本页槽位 |
| `panel` | 用户在管理页打开的独立面板。仅运行当前插件的 `on_ui`，宿主保留标题和返回键 |
| `song`、`replay`、`ending` | 谱面详情、回放播放、结算。仅绘制 `nodes`，不接收触摸 |
| `game` | 需 `ui.game`。仅绘制 `nodes`，暂停、隐藏 HUD、失败和过场等状态下停止显示 |

设置、插件管理、登录流程、授权和 HUD 编辑器不接受插件自定义层。弹窗优先处理触摸。插件只能处理自己控件上的事件，无原始触摸列表、键盘监听、通用系统输入框、任意文件、网络、账户、判定或写分接口。视频导出与编辑器模组不调用这套界面 API。

## 回调输入

| 字段 | 含义 |
| --- | --- |
| `api`、`page`、`first` | 清单版本、当前页面、是否为进入页面或视口变化后的首次调用。页面从暂时不可用状态恢复时也可能为真 |
| `width`、`height` | 逻辑宽度恒为 2.0，高度为 `2.0 * height_px / width_px` |
| `width_px`、`height_px` | 当前视口像素尺寸 |
| `time`、`fps`、`reduced_motion` | 应用计时秒、采样帧率、用户是否开启减弱动态效果。动画宜尊重此标志 |
| `state` | 本插件上次提交的界面状态，跨页面保留，初始为 `settings.uiState` 或空对象 |
| `events` | 自上次更新以来的控件事件，按顺序处理，默认为空数组 |
| `report` | 本插件最近一次谱面、选谱、结算或旧 HUD 回调形成的报告。没有报告时为 Rhai 的 `()` |
| `assets` | 仅清单中 `assets.ui` 的内容，默认空对象，最大 16 KiB。模型缓存和图片不会复制进每次回调 |
| `game` | 仅 `game` 页。有 `time` 和 `duration`（谱面秒及总秒数）、`score`（当前显示分）、`combo`、`accuracy`（实时准度，0–1） |

第二个参数 `settings` 是管理页保存的 JSON 设置副本。脚本应把需要保留的值放在返回对象的 `state` 中。更新不会写盘，用户点击「保存界面」时才将状态写入该插件的 `settings.uiState`。其他设置保持原值，合并后的设置仍受 16 KiB 限制。编辑 JSON 设置时可移除 `uiState` 来重置。重新加载插件会丢弃未保存的状态。

## 返回对象

每次返回完整界面。`#{}` 会清空此插件在本页的绘制和布局，保留已有状态。下面各项均可选。

| 字段 | 用法 |
| --- | --- |
| `nodes` | 前景节点数组。后面的节点盖在前面的节点上 |
| `behind` | 菜单和独立面板的背景层，位于应用背景与原生页面之间，只允许展示节点 |
| `slots`、`row_h` | 原生控件布局和行高，见下表 |
| `replace_home` | 默认 `false`。仅首页可设为 `true`，隐藏原生首页内容和标题，空白区域也不会点到原来的按钮 |
| `state` | 新状态对象，最大 8 KiB，整体替换旧值 |
| `refresh_hz` | 默认 5，填 0 只在进入页面、视口或偏好变化、控件交互时更新。菜单定时刷新上限 20 Hz，只读场景上限 5 Hz。宿主每帧重画缓存 |

异步选谱报告可能在首次调用之后返回。需要追踪 `ctx.report`、时间或局内数据时使用非零刷新率。多个插件按安装顺序绘制同一层，后安装的控件优先命中，同名槽位取后安装者的有效值。整页主题最好只启用一个。

## 坐标与节点

每个节点必须给出 `kind` 和 `rect: [x, y, w, h]`。原点默认在父容器左上角，向右、向下为正，两个轴的 1 个单位都等于半个屏幕宽度。`anchor: [ax, ay]` 默认 `[0, 0]`，两个值在 0–1 之间。子矩形左上角的计算公式为

```text
left = parent.left + (parent.width  - w) * ax + x
top  = parent.top  + (parent.height - h) * ay + y
```

例如 `rect: [-0.04, 0.04, 0.3, 0.1], anchor: [1, 0]` 靠右上角，右边与上边各留 0.04。`anchor: [0.5, 0.5]` 配合零偏移就是居中。偏移的绝对值至多 8，普通节点宽高为 0.001–4。`line` 把后两项解释为有方向的增量。

| `kind` | 用法 |
| --- | --- |
| `group` | `children` 为子节点数组。支持嵌套，`clip: true` 将绘制和命中范围都裁剪到组内。自身不绘制底色 |
| `rect` | 填充矩形，可加圆角、边框、渐变和文字 |
| `circle` | 以矩形中心为圆心，直径取宽高较小值，支持描边 |
| `line` | `rect: [x, y, dx, dy]`，终点为起点加增量。增量可为负，绝对值至多 4，长度至少 0.001 |
| `text` | 使用 `text` 字符串和 `color` 字色，按指定矩形限宽与裁剪 |
| `image` | `image` 指定内置图标或本插件图片，`fit` 可用 `contain`（默认，等比完整显示）、`cover`（等比居中裁剪）、`stretch`（拉伸）。`color` 为染色 |
| `progress` | 水平进度条，`value` 为 0–1，`color` 为轨道颜色，`fg` 为已完成颜色 |
| `button` | 可点击的矩形。使用 `text`、`fg`，首页可指定 `open` |
| `toggle` | 开关，`checked` 为布尔值。`color` 与 `fg` 对应关闭和开启 |
| `slider` | 水平滑条，使用与 `progress` 相同的值和颜色 |
| `drag` | 可拖动区域，外观与矩形相同。由脚本累加事件中的位移，并在下一次返回中改变位置 |

**外观字段**

- `color`、`fg` 默认为白色，接受 `0xRRGGBB` 整数、`"#RRGGBB"` 或 `"#RRGGBBAA"` 字符串。`alpha` 为 0–1，默认为 1，嵌套时乘上父组透明度。
- `rect`、`button`、`drag` 可用 `end_color` 添加左右渐变，`vertical: true` 改成上下渐变。`radius` 为 0–2，绘制时限制到短边的一半。`border` 指定描边颜色，`stroke` 为描边或线段宽度，默认 0.004，范围 0.001–0.1。
- `size` 默认 0.45，范围 0.1–2。`align` 指定文字在矩形内的位置，默认 `[0.5, 0.5]`，左对齐垂直居中用 `[0, 0.5]`。`bold` 和 `multiline` 默认为 `false`。矩形、按钮和拖动区域上的文字使用 `fg`。
- 交互控件需要页面内唯一的非空 `id`，长度至多 64 字节。`disabled: true` 会压低控件亮度并停止响应。`alpha: 0` 的节点不会参与命中。

## 交互与导航

| 控件 | `ctx.events` 中的事件 |
| --- | --- |
| 按钮 | `#{ id: "add", kind: "click" }`，在同一控件内按下并释放时产生 |
| 开关 | `#{ id: "hud", kind: "change", value: true }`，`value` 是切换后的值 |
| 滑条 | `#{ id: "width", kind: "change", phase: "move", value: 0.6 }`，阶段为 `start`、`move`、`end`。取消时停止更新 |
| 拖动区域 | `#{ id: "handle", kind: "drag", phase: "move", dx: 0.01, dy: -0.02 }`，阶段可为 `start`、`move`、`end`、`cancel`。位移是相对上次事件的增量 |

按下时由最上层控件捕获指针。滑条和拖动控件移出矩形后仍可继续操作，直到松开或取消。同一控件的连续移动会合并，拖动增量累加，移动更新最高 60 Hz，每次最多保留最近 64 个事件。切页或改变视口会清理手势。按钮事件由脚本处理，示例中的 `open` 按钮由宿主直接处理导航。

v6 中仅 `home` 的 `button` 可以通过 `open` 跳转。可选值为 `library`、`favorites`、`history`、`respack`、`event`、`message`、`replays`、`settings` 和 `plugins`。点击沿用原生页面入口，活动与消息页保留协议、登录检查。跳转按钮不另外发送 `click`，不能用脚本的返回值直接触发跳转。 v7 的 `navigation` 权限扩充了可用的按钮目标，详见 [v7 导航表](ui-v7.md#导航)。

```rhai
#{ kind: "button", id: "play", open: "library", text: "开始游玩",
   rect: [0, 0, 0.65, 0.18], anchor: [0.5, 0.5],
   color: "#1E4555", end_color: "#307267", radius: 0.025 }
```

首页有自定义内容时，右下角的齿轮由宿主保留，点击可直接进入插件管理。布局时请留出至少 0.14 × 0.14 的空间。子页请避开左上角的原生返回键。

## 原生槽位

需要 `ui.layout`。每个槽位都使用与节点相同的 `rect` 和 `anchor`，相对整屏定位。宿主保留控件的原生功能和命中逻辑。下例将首页的“开始游玩”放到中心稍偏右上，设置按钮贴在右侧。

```rhai
if ctx.page == "home" {
    return #{ refresh_hz: 0, slots: #{
        play: #{ rect: [0.36, -0.12, 0.76, 0.4], anchor: [0.5, 0.5] },
        settings: #{ rect: [-0.06, 0.15, 0.11, 0.11], anchor: [1, 0.5] }
    }};
}
```

| 页面 | 可移动和调整尺寸 | 仅移动，忽略传入的尺寸 |
| --- | --- | --- |
| `home` | `play`、`event`、`respack`、`char_illu` | `msg`、`settings`、`music` |
| `library` | `list`、`topbar`、`multi`、`close`、`import`、`fav`、`order`、`search` | `course`、`pager`、`prev-page`、`next-page` |
| `favorites` | `grid` | `topbar` |
| `history`、`blacklist` | `list` | 无 |
| `message` | `list`、`content` | 无 |
| `respack` | `list`、`preview` | 无 |

只在原生控件实际显示时生效。槽位宽度最大为 2，高度最大为 4。`list`、`content`、`grid`、`preview` 最小为 0.32 × 0.25，`play` 最小为 0.22 × 0.20，`event`、`respack`、`search` 和 `multi` 最小为 0.16 × 0.09，其余至少 0.04 × 0.04。历史和黑名单支持单独返回 `row_h`，范围 0.05–0.2。

插件布局优先于已保存的 HUD 布局。插件停用、出错或省略槽位后恢复用户布局。编辑 HUD 时停用界面层，插件不会修改 `hud.json`。

## 图片资源

菜单和面板可直接用 `image: "icon:play"` 这样的图标。内置名称包括 `icon`、`play`、`retry`、`medal`、`respack`、`msg`、`settings`、`back`、`lang`、`download`、`user`、`info`、`delete`、`menu`、`edit`、`ldb`、`close`、`search`、`order`、`filter`、`star`、`star_outline`、`heart`、`heart_outline`、`cloud_none`、`cloud_check`、`plus`、`select` 和 `export`。

自带图片可在所有支持的页面使用。在清单加入 `"assetFiles": {"uiImages": "images.json"}`，把以下命令生成的 `images.json` 与清单、脚本一起放到 ZIP 根目录。脚本通过 `image: "badge"` 引用，包内不另放 PNG。

```python
import base64, json
from pathlib import Path

images = {"badge": base64.b64encode(Path("badge.png").read_bytes()).decode("ascii")}
Path("images.json").write_text(json.dumps(images), encoding="utf-8")
```

也可以将相同的对象内嵌到 `assets.uiImages`。图片名限 1–64 字节，`icon:` 前缀保留。每个插件最多 16 张 PNG，单张宽高各不超过 1024，全部图片合计不超过 1,048,576 像素。导入和重载时验证解码，首次绘制上传纹理。插件不能传入文件路径或网址来加载图片。

## 限制与调试

- 单次 `on_ui` 固定 25,000 个 Rhai 操作，字符串上限 128 KiB，数组和 Map 各最多 65,536 项。操作上限独立于管理页的分析预算。返回 JSON 最多 32 KiB，嵌套深度最多 24，所有数值必须有限。
- `behind` 与 `nodes` 通常合计最多 128 个节点，包含分组。支持 `ctx.library.filters` 的客户端为启用 `library.read` 且使用 `replace_page` 接管选曲页的 v7 主题提供 192 个节点。分组最多嵌套 6 层。单个节点的文字最多 512 个字符，整页最多 4,096 个字符。
- 拼错字段、未知槽位、遗漏权限、非法图片、重复交互 ID 或预算超限会导致导入失败或暂停该插件。运行期失败会撤销该插件的界面与命中区域。在管理页点「详情」查看原因。刷新使用已安装脚本，更新脚本需要重新导入 ZIP，删除旧版前请备份设置。
- 如果页面没有显示，先确认 `ctx.page`、坐标与权限。只读场景需要返回纯显示节点。普通空页面可以返回 `#{ refresh_hz: 0 }`，避免无效的周期调用。
- 开发者可运行 `cargo test -p phira --lib --no-default-features plugins::ui::`。Windows 上另用 `cargo test -p phira --lib --no-default-features orbit_native_ui_and_recovery -- --ignored --test-threads=1` 检查渲染、触摸、管理页、状态保存和停用恢复。
