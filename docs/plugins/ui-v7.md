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
| `library_get(key)` | 返回单个谱面对象，失效或未选择时为 Rhai 的 `()` |

- `start` 是从 0 开始的非负偏移，越界时回到最后一页。`limit` 取 1–48，空列表返回 `offset:0` 和空数组。
- `search` 最多 256 字节，在曲名、曲师、谱师和等级中按子串匹配，忽略大小写。`""` 匹配全部。
- `order` 可用 `default`、`name`、`composer`、`charter`、`level`、`difficulty`、`score`、`accuracy`，前缀 `-` 表示降序，例如 `"-difficulty"`。`default` 沿用本地数据顺序。
- 每次回调有 8 个查询额度。`library_query` 用 2 个，`library_get` 用 1 个。只请求当前页面所需的条目。直接把整份查询结果返回到 `state` 容易超过 8 KiB，建议只保留页码与排序偏好。
- 条目包含 `key`、`id`、`name`、`level`、`difficulty`、`composer`、`charter`、`illustrator`、`cover`、`has_record`、`score`、`accuracy`、`full_combo`。无在线 ID 时 `id` 为 `()`。文字字段最多 128 个字符。成绩是当前本地最佳记录，无记录时数值为零。
- `key` 是宿主产生的临时标识，不能用文件路径、在线 ID 或数组下标代替。请在每次进入页面后重新查询，不要将它作为永久 ID。`cover` 可以直接交给 `image` 节点，使用原生异步缩略图缓存。最多同时保留 48 张，最多同时发起 6 个解码任务。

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
| `"play"` | 同时给出 `chart:key`。跳过详情，按当前配置直接进入原生正常游玩流程 |
| `"search"` | 打开宿主的本地谱面搜索框，确认后发送 `#{kind:"search",id:"",value:文本}`。用 `ctx.search` 查询并将页码重置为 0 |
| `"page"` | 同时给出 `route:"shortcuts"` 等 1–32 个字符的名称。打开此插件的私有子页，回调收到 `ctx.page == "panel"` 和相应 `ctx.route` |
| `"back"`、`"home"` | 返回上一页或退回首页。根页面不会被移除 |
| `"settings"`、`"plugins"`、`"history"`、`"favorites"`、`"respack"`、`"replays"` | 打开对应原生页面 |
| `"event"`、`"message"`、`"profile"` | 仅首页可用。沿用原生协议、个人资料和登录流程 |

`ctx.route` 在普通页面和从管理页打开的 `uiPage` 面板上为空字符串。插件子页面只显示所属插件，保留宿主返回键。导航最多允许 16 层。原有 v6 首页按钮仍按原有权限工作。

直接游玩只接受当前本地谱库中仍存在的谱面。宿主按真实谱面信息查找已保存模组和记录，经过原生加载、解锁、判定、计分、回放及上传条件检查。插件不能传入路径、强制跳过解锁、指定成绩或更改上传条件。加载失败时宿主显示错误，结束或退出后回到发起页面。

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
