# Phira Pro Plugin API v7 · 首页、选曲和游玩

v7 允许 Rhai 插件接管首页和本地谱库，打开自己的子页面并从任意菜单按钮启动正常游玩。先看[基础控件和坐标](ui.md)。完整主题见 [Prism 清单](examples/prism/manifest.json)与[脚本](examples/prism/main.rhai)。已有 v1–v6 插件可继续使用原版本。

## 最小可运行示例

以下两个文件放在 ZIP 根目录。示例接管首页和选曲页，显示本地第一首谱面的名称和曲绘，提供直接游玩按钮。没有谱面时可进入原生谱库导入。

**manifest.json**

```json
{
  "api": 7,
  "id": "example.quickplay",
  "name": "快捷游玩",
  "version": "1.0.0",
  "permissions": [
    "ui.render", "ui.interact", "ui.override",
    "library.read", "navigation", "ui.animation"
  ]
}
```

**main.rhai**

```rhai
fn on_ui(ctx, settings) {
    if ctx.page != "home" && ctx.page != "library" { return #{refresh_hz:0}; }
    let q = library_query(0, 1, "", "default");
    let items = [
        #{kind:"button", id:"native", open:"native_library", text:"原生谱库",
          rect:[-0.05,0.04,0.3,0.09], anchor:[1,0], radius:0.02, color:"#29324B"}
    ];
    if ctx.page == "home" {
        items.push(#{kind:"button", id:"browse", open:"library", text:"选择谱面",
            rect:[0.05,0.04,0.3,0.09], radius:0.02, color:"#29324B"});
    }
    if q.total > 0 {
        let c = q.items[0];
        items.push(#{kind:"image", image:c.cover, fit:"cover",
            rect:[0,-0.09,0.74,0.33], anchor:[0.5,0.5], radius:0.025});
        items.push(#{kind:"button", id:"play", open:"play", chart:c.key,
            text:"游玩  " + c.name, rect:[0,0.18,0.74,0.13], anchor:[0.5,0.5],
            radius:0.025, color:"#BAF877", fg:"#152718",
            animate:#{key:"entry", duration:0.3, from:[0,0.04,1,0]}});
    } else {
        items.push(#{kind:"text", text:"请先从原生谱库导入谱面",
            rect:[0,0,1.3,0.1], anchor:[0.5,0.5]});
    }
    #{replace_page:true, refresh_hz:0, nodes:items,
      behind:[#{kind:"rect",rect:[0,0,ctx.width,ctx.height],color:"#131722"}]}
}
```

在该目录执行 `python -m zipfile -c quickplay.zip manifest.json main.rhai`。在支持 v7 的客户端中打开「设置 → 通用 → 插件管理」，导入 ZIP 后启用。只启用一个整页主题有助于避免绘制和点击冲突。首页右下角齿轮始终可进入插件管理，停用即恢复原界面。

## 权限

所有界面插件都需要 `ui.render` 和 `on_ui(ctx, settings)`。以下四项权限从 `api: 7` 开始可用。

| 权限 | 用途 |
| --- | --- |
| `ui.override` | 对首页或谱库返回 `hide` 或 `replace_page`。整页替换还需要 `ui.interact` |
| `library.read` | 读取本地谱面公开元数据、最佳成绩和曲绘。可独立制作只读展示 |
| `navigation` | 需要 `ui.interact`。允许打开页面和返回，选曲、详情、搜索及启动游玩同时需要 `library.read` |
| `ui.animation` | 给单个节点或整个分组设置原生逐帧动画 |

移动原生控件继续使用 `ui.layout`。在局内绘制继续使用 `ui.game`。加载后的谱面数据、结算和回放各有独立权限，详见[回调说明](README.md)。

## 替换页面或单个组件

在 `ctx.page == "home"` 或 `"library"` 时返回 `replace_page:true`，宿主将不再绘制本页的原生内容、标题与顶层内容，空白区域也会吞掉触摸。原生背景仍在，可用满屏 `behind` 覆盖。保留首页右下角的管理齿轮和子页左上角的返回键，设计时在对应角落留出约 0.14 × 0.14 的空间。

如需保留原生页面，只对指定组件返回 `hide`。绘制和触摸会同时关闭。再用 `nodes` 在对应位置补上自绘控件。省略 `hide` 或返回空数组即恢复。

```rhai
if ctx.page == "home" {
    return #{hide:["play","music","title"], nodes:[
        #{kind:"button",id:"songs",open:"library",text:"我的谱库",
          rect:[0.4,0,0.6,0.2],anchor:[0.5,0.5],color:"#254754",radius:0.04}
    ]};
}
```

| 页面 | 可隐藏的组件 |
| --- | --- |
| `home` | `title`、`play`、`event`、`respack`、`msg`、`settings`、`music`、`char_illu`、`user` |
| `library` | `title`、`tabs`、`list`、`course`、`topbar`、`multi`、`close`、`import`、`fav`、`order`、`search`、`pager`、`prev-page`、`next-page` |

`topbar` 包括导入、多选、关闭、收藏或筛选、排序和搜索。`pager` 是页码，翻页按钮可单独控制。`fav` 在在线分页对应筛选入口。视频导出的选谱器、封面选择、课题模式、登录流程、插件管理、设置和 HUD 编辑器由宿主保留。弹窗与导入流程优先。插件出错时清除其绘制、布局与命中区域。

## 本地谱库

只有持有 `library.read` 的菜单或面板回调可以查询。来源是当前用户本地谱库，含已导入和下载到本机的谱面。未下载的在线目录仍由原生谱库负责。列表变化或从游戏返回时，宿主会刷新快照，即使 `refresh_hz:0` 也会重新调用。

| 字段或函数 | 返回值 |
| --- | --- |
| `ctx.library.count`、`ctx.library.revision` | 本地条目数与当前快照版本。版本仅在当前进程内有意义 |
| `ctx.selected` | 当前插件最近选择、查看详情或启动的谱面 key，初始或失效时为空字符串 |
| `ctx.search` | 此插件最近一次原生搜索输入，初始为空字符串，最多 64 个字符 |
| `library_query(start, limit, search, order)` | 返回 `#{total,offset,items}`。`total` 是匹配条目数，`offset` 是实际起始位置，`items` 是谱面数组 |
| `library_query(start, limit, search, order, filter)` | `ctx.library.filters == true` 时可用。在分页前叠加难度及成绩筛选，返回筛选后的总数和条目 |
| `library_get(key)` | 返回单个谱面对象，失效或未选择时为 Rhai 的 `()` |
| `library_scores(key)`、`library_scores(key, order)` | `ctx.library.scores == true` 时可用。按分数（默认 `"score"`）或准确率（`"accuracy"`）降序返回本机该谱面最多五次有效计分记录。每项含 `score`、`accuracy`、`max_combo` 和 `full_combo`。无历史或 key 失效时返回空数组 |

- `start` 是从 0 开始的非负偏移，越界时回到最后一页。`limit` 取 1–48，空列表返回 `offset:0` 和空数组。
- `search` 最多 256 字节，在曲名、曲师、谱师和等级中按子串匹配，忽略大小写。`""` 匹配全部。
- `order` 可用 `default`、`name`、`composer`、`charter`、`level`、`difficulty`、`score`、`accuracy`，前缀 `-` 表示降序，例如 `"-difficulty"`。`default` 沿用本地数据顺序。
- 可选的 `filter` 是对象，允许 `min_difficulty` 与 `max_difficulty` 两个包含端点的有限数字，以及 `record` 字符串（`"all"`、`"played"`、`"unplayed"` 或 `"full_combo"`）。例如 `#{min_difficulty:10.0, record:"unplayed"}` 查询难度至少为 10 且没有本地成绩的谱面。未填写的条件默认不限，未知字段和反向区间将报错。
- 每次回调有 8 个查询额度。`library_query` 和 `library_scores` 各用 2 个，`library_get` 用 1 个。只请求当前页面所需的条目。直接把整份查询结果返回到 `state` 容易超过 8 KiB，建议只保留页码与排序偏好。
- 条目包含 `key`、`id`、`name`、`level`、`difficulty`、`composer`、`charter`、`illustrator`、`cover`、`has_record`、`score`、`accuracy`、`full_combo`。无在线 ID 时 `id` 为 `()`。文字字段最多 128 个字符。成绩是当前本地最佳记录，无记录时数值为零。
- `key` 是宿主产生的临时标识，不能用文件路径、在线 ID 或数组下标代替。请在每次进入页面后重新查询，不要将它作为永久 ID。`cover` 可以直接交给 `image` 节点，使用原生异步缩略图缓存。最多同时保留 48 张缩略图。
- 在 `chart.contains("backdrop")` 时，可以把 `chart.backdrop` 用作全屏曲绘。加载时先显示缩略图，完成后自动切换至最高 1280 × 800 的等比曲绘。宿主仅保留一张大图，大图与缩略图合计最多同时发起 6 个解码任务。列表中的其他条目继续使用 `chart.cover`。
- v7 客户端的能力可能不同。使用扩展前先检查 `ctx.library.contains("filters") && ctx.library.filters` 或对应的 `scores` 标志。启用 `library.read` 并接管 `library` 整页时，支持筛选的宿主允许最多 192 个节点，较早版本按 128 个节点设计。

```rhai
let page = library_query(0, 5, ctx.search, "-difficulty");
for (chart, i) in page.items {
    // 将条目加入已有的节点数组 nodes。
    nodes.push(#{kind:"button", id:"row"+i, open:"select", chart:chart.key,
        rect:[0.18,0.18+i*0.11,0.8,0.096], text:chart.name, color:"#29324B"});
}
```

## 导航

导航绑定在 `kind:"button"` 的 `open` 字段上。宿主要求真实按下和释放发生在同一个有效按钮，且目标、谱面或路由未变。滑出、取消和按住期间换谱都不会启动原目标之外的谱面。脚本在定时回调中返回命令不能自行启动游玩。

| `open` | 作用 |
| --- | --- |
| `"library"` | 进入谱库。如果有启用的替换主题，会显示它的 `library` 页面 |
| `"native_library"` | 单独打开原生谱库，保留在线选曲、导入及下载。返回后可继续使用主题 |
| `"select"` | 同时给出 `chart:key`。更新 `ctx.selected`，发送 `#{kind:"select",id:"",chart:key}`，停留在原页 |
| `"detail"` | 同时给出 `chart:key`。进入原生谱面详情，可试听、调整模组或使用练习功能 |
| `"play"` | 同时给出 `chart:key`。直接进入原生正常游玩流程。支持临时模组的客户端可附加 `mods` 数组 |
| `"search"` | 打开宿主的本地谱面搜索框，确认后发送 `#{kind:"search",id:"",value:文本}`。用 `ctx.search` 查询并将页码重置为 0 |
| `"mod_search"` | 在支持临时模组的客户端打开独立搜索框，确认后更新 `ctx.mod_search` 并发送 `kind:"mod_search"` 事件。最多 64 个字符，插件自行匹配模组。不影响 `ctx.search` |
| `"page"` | 同时给出 `route:"shortcuts"` 等 1–32 个字符的名称。打开此插件的私有子页，回调收到 `ctx.page == "panel"` 和相应 `ctx.route` |
| `"back"`、`"home"` | 返回上一页或退回首页。根页面不会被移除 |
| `"settings"`、`"plugins"`、`"history"`、`"favorites"`、`"respack"`、`"replays"` | 打开对应原生页面 |
| `"event"`、`"message"`、`"profile"` | 仅首页可用。沿用原生协议、个人资料和登录流程 |

`ctx.route` 在普通页面和从管理页打开的 `uiPage` 面板上为空字符串。插件子页面只显示所属插件，保留宿主返回键。导航最多允许 16 层。原有 v6 首页按钮仍按原有权限工作。

直接游玩只接受当前本地谱库中仍存在的谱面。宿主按真实谱面信息查找已保存模组和记录，经过原生加载、解锁、判定、计分、回放及上传条件检查。插件不能传入路径、强制跳过解锁、指定成绩或更改上传条件。加载失败时宿主显示错误，结束或退出后回到发起页面。

### 临时游玩模组

检查 `ctx.library.contains("mods") && ctx.library.mods` 后，主题可以在 `open:"play"` 的按钮上提供临时模组。需要与选曲直启相同的 `library.read`、`navigation`、`ui.interact` 权限。省略 `mods` 时沿用谱面配置，传空数组时清除本局谱面模组。宿主仍会合并全局判定配置。插件无法通过此接口写回原生配置。按下至松开期间如果按钮目标、谱面或模组发生变化，本次点击取消。

`chart.mods` 是谱面保存的模组名称数组。`play_mods(list, action)` 返回 `#{active,unrated}`，可在主题中预览一次切换，空字符串表示只检查当前组合。`active` 为处理互斥后的名称数组，`unrated` 为真表示模组本身会让本局失去计分资格。为假时仍需遵循游戏的其他计分条件。

```rhai
let launch = #{kind:"button", id:"play", rect:[1.4,0.7,0.4,0.12],
    text:"开始", open:"play", chart:chart.key};
if ctx.library.contains("mods") && ctx.library.mods {
    let selected = chart.mods;
    if ctx.state.contains("chart") && ctx.state.chart == chart.key { selected = ctx.state.mods; }
    for event in ctx.events {
        if event.id == "mirror" { selected = play_mods(selected,"flip_x").active; }
    }
    launch.mods = selected;
    // 返回时把 chart.key 和 selected 分别保存在 state.chart、state.mods。
}
```

| 类型 | 名称 |
| --- | --- |
| 辅助与练习 | `no_fail`、`fullscreen_judge`、`no_combo_score`、`perfect_sound`、`milthm` |
| 挑战 | `strict_judge`、`instant_death_fc`、`instant_death_ap`、`fade_in`、`fade_out` |
| 演示与外观 | `autoplay`、`flip_x`、`nightcore`、`rainbow`、`no_shader` |
| 音符转换 | `note_tap`、`note_drag`、`note_flick` 三选一。传入动作 `"note_behavior"` 可循环切换 |

重复、冲突、未知模组及直接提交位掩码会被拒绝。轻量版沿用其原生模组页面。可运行的示例见 [PRO 的模组面板](examples/pulse/main.rhai)。

## 语言、原生页面和音乐节拍

`ctx.locale` 是客户端选用的语言标记，如 `zh-CN`、`zh-TW` 或 `en-US`。语言变化会刷新菜单，即使 `refresh_hz` 为 0。可检查 `ctx.contains("locale")` 兼容较早的 v7 客户端。翻译界面文案时保留事件 ID、状态字段、曲名和用户输入。

启用 `ui.override` 且正在替换页面的主题，可在清单里指定 `"assets": { "ui": { "nativeBackground": "dusk" } }`，其中 `dusk` 是包内 `uiImages` 的图片名。支持 `ctx.features.native_theme` 的宿主会为 `settings` 和 `native_library` 使用这张背景、侧边设置面板和横向卡片谱库。未指定图片或图片不存在时沿用默认布局。原生控件仍由客户端绘制，插件不会收到账号、设置或在线谱库数据。

有 `ui.animation` 权限的菜单可以给动画增加 `beat`。用法如下。

```rhai
let pulse=#{key:"pulse",duration:0.69,repeat:"ping_pong",easing:"in_out_sine",
    from:[0,0,0.982,1],to:[0,0,1.018,1]};
if ctx.contains("features") && ctx.features.contains("music_beat") && ctx.features.music_beat {
    pulse.beat=true;
}
```

将 `pulse` 赋给节点的 `animate`。播放时宿主根据实际音乐位置在正拍到达 `to`，随后向 `from` 衰减。暂停或静音时保持 `from`，无法确定节拍时按原有动画参数运动。减弱动态效果仍优先。无需在 Rhai 内轮询播放器。

## 图集与本地时钟

新版 v7 菜单允许用一个 PNG 保存多枚图标。先检查客户端能力，再对 `fit:"stretch"` 的图片设置 `region:[x,y,w,h]`。坐标从原图左上角起算，单位为原图宽高的比例，区域须在图内，宽高均至少为 1/4096。图标周围留一圈透明像素可避免缩放时采到相邻图案。图片还可以用 `text`、`fg`、`align` 和 `size` 叠加标签。

```rhai
if ctx.contains("features") && ctx.features.contains("image_region") && ctx.features.image_region {
    nodes.push(#{kind:"image",image:"icons",fit:"stretch",rect:[0.12,0.01,0.06,0.06],
                 region:[0.25,0,0.25,0.5],color:"#A1FFDA"});
}
if ctx.contains("features") && ctx.features.contains("clock") && ctx.features.clock {
    nodes.push(#{kind:"clock",rect:[1.55,0,0.18,0.08],size:0.35,color:"#FFD1E6"});
}
```

上例使用名为 `icons` 的四列两行图集，绘制第一行第二枚图标。时钟按 24 小时制显示设备本地时间，支持文字节点的颜色、大小、对齐和粗体设置。时钟由宿主按秒更新，`refresh_hz:0` 时仍能显示，也不会把设备时间传给插件。

## 触摸滑动与圆形按钮

持有 `ui.interact` 的 v7 插件可以在菜单前景的 `button` 上选择启用下列功能。旧版客户端可能拒绝未知节点字段，先检查 `ctx.features`。完整示例见 [PRO 横屏主题](examples/pulse/)。

| 能力 | 按钮字段 | 作用 |
| --- | --- | --- |
| `button_scroll` | `scroll:"songs"` | 多个按钮可共用 1–64 字节的滚动标识，各按钮仍须使用独立的 `id` |
| `hit_circle` | `hit_circle:true` | 在按钮内切圆中接受触摸与鼠标，圆心为矩形中心，直径取短边。外观可用圆角或图片绘制 |
| `hover` | `hover:"#FFFFFF21"` | 桌面鼠标停留时为命中的最上层控件叠色。触屏不依赖悬停，按压反馈保持可用 |

```rhai
let row = #{kind:"button", id:"row0", rect:[0.85,0.2,1.0,0.13],
            text:chart.name, open:"select", chart:chart.key};
if ctx.contains("features") && ctx.features.button_scroll {
    row.scroll = "songs";
}
nodes.push(row);
```

手指从带 `scroll` 的按钮开始移动，距离达到 0.045 个界面单位时取消本次点击。即使滑回原处松手也不会触发 `open`。松手时纵向位移达到阈值且大于横向位移，宿主向 `ctx.events` 发送一条 `#{kind:"scroll",id:"songs",steps:1}`。上滑或滚轮向下为 `1`，下滑或滚轮向上为 `-1`。系统取消手势不发事件。插件决定每步滚动多少条，建议保留翻页按钮。

iOS 会额外提供 `ctx.safe_margins`，依次为左、上、右、下安全边距，单位与 `rect` 相同。用 `ctx.contains("safe_margins")` 判断是否可用，其他平台可为边缘控件预留空间。

## 连续滚动列表

可用 `ctx.contains("features") && ctx.features.contains("scroll_list") && ctx.features.scroll_list` 判断支持情况。示例见 [PRO 的选曲页](examples/pulse/main.rhai)。此功能需要 API v7、`ui.interact` 和菜单前景层。每个视图可声明一个固定行高的滚动区域。

1. 将 `scroll_list` 放在 `clip:true` 的 group 上。列表参数可写成 `#{id:"songs",first:start,last:max(0,total-rows),step:height/rows}`。`first` 是可见首行的零基索引，`last` 是首行允许的最大索引，`step` 是含间隔的行高，单位与 `rect` 相同。行高支持 0.01 到 4，标识长度为 1 到 64 字节。
2. 从 `first` 起查询可见行并多准备一行，第一行从组内 y=0 开始。给行按钮加上 `scroll:"songs"`。列表有空隙时可在裁剪组背后放同标识的透明按钮作为空白区手势入口。
3. 宿主每帧更新裁剪和命中区域，跨行时发送 `#{kind:"scroll_to",id:"songs",index:新首行索引}`。在下一次 `on_ui` 用 `e.index` 更新首行后重新查询。保持 `refresh_hz:0` 也能跟手滚动。列表之外的普通按钮继续使用原有的 `scroll` 事件。
4. 搜索、筛选或主动定位后，在这次回调设置 `reset:true` 可清除行内偏移与惯性。`reduced:true` 或宿主的减弱动态效果可停用惯性。按下滑动中的列表只会停下，拖动距离达到 0.014 个界面单位时取消点击。

可在裁剪组外用普通 `rect` 绘制滚动指示条。将其 y 设为 `顶部 + first * 每行指示条位移`，并设置 `scroll_factor` 为每行指示条位移除以 `step`，宿主会补上行内的连续位移。系数范围为 −4 到 4。

当 `ctx.features.contains("scroll_curve") && ctx.features.scroll_curve` 时，可给 `scroll_list` 增加 `curve` 字段。默认值为 0，范围为 −1 到 1，单位与 `rect` 相同。每行用一个直接子组包住图片、文字和按钮。行中心处于列表正中时横向偏移为零，接近上下边缘时按二次曲线平滑移到指定偏移。正数向右，负数向左，触摸区域和图形同步移动。PRO 使用 `curve:0.068`。

## 原生补间动画

```rhai
#{kind:"group", rect:[0,0,0.8,0.4], anchor:[0.5,0.5], clip:true,
  animate:#{key:"card",duration:0.35,delay:0.05,easing:"out_cubic",
            from:[0,0.06,0.95,0],to:[0,0,1,1],repeat:"once"},
  children:[#{kind:"rect",rect:[0,0,0.8,0.4],color:"#26354C",radius:0.04}]}
```

`animate` 可放在单个节点或分组上。宿主每帧计算变换、嵌套裁剪及命中区域，`refresh_hz:0` 时也会继续播放。开启减弱动态效果后直接使用 `to`。

| 参数 | 规则 |
| --- | --- |
| `key` | 必填，1–96 字节。相同键共享起始时间，普通脚本刷新不重播。换键或移除后重新加入可重播 |
| `duration`、`delay` | 时长必填，0.016–120 秒。延时可选，0–30 秒 |
| `from`、`to` | 均为 `[水平位移,垂直位移,中心缩放,透明度倍数]`，默认 `[0,0,1,1]`。位移绝对值不超过 4，缩放 0.01–4，透明度 0–1。嵌套合成缩放上限 8 |
| `easing` | `linear`、`in_quad`、`out_quad`、`in_out_quad`、`in_cubic`、`out_cubic`（默认）、`in_out_cubic`、`in_out_sine` |
| `repeat` | `once`（默认）、`loop`、`ping_pong` |

页面重新进入、切换路由、视口大小或动态偏好变化时会重启动画。多个分组可以共享一个键来同步入场，选中曲绘可以用谱面的 `key` 作为动画键。

## 打包和测试

仓库根目录下可执行以下命令。

```sh
python -m zipfile -c prism.zip docs/plugins/examples/prism/manifest.json docs/plugins/examples/prism/main.rhai
cargo test -p phira --lib --no-default-features plugins::ui::
```

Windows 上可以运行 `cargo test -p phira --lib --no-default-features prism_home_library_direct_game -- --ignored --test-threads=1`。测试在隔离目录创建本地谱面，进入真实首页、插件子页和谱库，检查曲绘上传、原生谱库返回，并分别从选曲和首页进入游戏。独立的旧版观察插件核对实际载入的谱面和音符数。
