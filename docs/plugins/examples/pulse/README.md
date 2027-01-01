# PRO 横屏主题

PRO 1.4 支持 Phira Pro 的 Plugin API v7。界面参考 osu!（lazer）的横向主菜单和分栏选曲方式。首页使用[雪夜插画](art/README.md)，选曲时背景随当前谱面切换。圆盘、字标、斜切色块、飘雪和图标由 [assets.mjs](assets.mjs) 生成。

Windows 上可用[独立离线预览工具](../../../../tools/pro-preview/README.md)测试界面。工具使用内置谱库，支持四种横屏比例，开始按钮可检查谱面和模组参数。

## 在手机上使用

1. 进入「设置 → 通用 → 插件管理」，导入 ZIP 并启用 PRO。更新前请备份自定义设置并删除同 ID 的旧版，再导入新包。建议只启用一个接管首页和选曲的主题。
2. 点击首页中央的 PRO 圆盘展开菜单。紫色「开始游戏」进入选曲页，橙色「快速游玩」直接开始当前谱面。没有本地谱面时，橙色入口用于导入。再次轻点圆盘或点粉色「收起」可收回菜单。
3. 点击绿色「浏览谱面」打开本地谱面列表。可在网格与列表间切换、搜索、排序，点卡片选中，随后点「进入选曲」或「开始游玩」。点「下载 / 导入」或选曲页顶栏的「谱面库」进入完整谱库。支持本地、上架、特殊、未上架和热门分类。点排序栏的同一字段可切换升降序，点「排序方式」打开更多排序选项。
4. 在选曲页右侧上下拖动或用滚轮连续滚动。滑动时保留选中曲，轻点卡片切换曲目，点「定位当前」找回选中曲。甩动后再按下可停止惯性。可按最低难度和成绩状态筛选。点右下角 PRO 直接开始，点底栏「模组」调整本曲的玩法。
5. 左侧显示本地排行与谱面详情。排行只统计该谱面计入本地成绩的记录，可按分数或准确率排列。手机最多显示前三，较宽裕的布局显示前五。只有个人最佳时显示该成绩。
6. 右下角的宿主齿轮始终可以打开插件管理。停用 PRO 即可恢复原界面。

选曲页按可用高度与界面缩放同时显示 3 至 6 首歌，只预加载下一行。连续滚动需要客户端提供 `ctx.features.scroll_list`，旧版客户端保留翻页方式。独立的「浏览谱面」网格保持分页，横屏手机为两列，大屏为三列。

支持 `scroll_curve` 的客户端上，列表沿浅弧线滑动，触摸区域随卡片移动。支持 `image_region` 的客户端会显示线框图标和难度色条，支持 `clock` 的客户端会在顶栏显示本地时间。旧客户端会自动省略对应效果。

## 模组选择

在「个人预设」「练习辅助」「难度挑战」「演示与外观」四列中点选。亮色表示已启用，互斥模组自动替换。点「音符行为」可以依次切换原始、Tap、Drag 和 Flick。点「只看已选」可以筛选右侧三列。模组搜索支持当前显示的名称和缩写，例如「镜像」或「MX」，与曲名搜索分开保存。

- 「保存组合」记录一组模组，换一张谱面后点「我的预设」套用。「清除所选」清空本次选择，「谱面默认」恢复谱面原有模组。
- 主题只暂存最近一张调整过的谱面的选择。从模组页、选曲页、首页或浏览网格直接开始该谱面时生效。原生详情仍使用原生保存的配置。全局判定设置、成绩与上传条件由游戏决定。
- 需要试听或练习时请点「个人预设 → 原生详情」。不支持临时模组的客户端保留「详情 / 模组」入口，使用原生页调整。

## 调整外观

点左上角齿轮或菜单中的「设置」打开抽屉。在「界面」里可以调节缩放，也可以开关曲绘与动效。点击抽屉外侧返回。「常规 → 游戏设置」打开原生设置抽屉，含通用、音频、谱面、性能、调试、体验和关于七个分类及搜索。

## English

Choose **设置 → 常规 → 游戏设置 → 通用 → 语言 → English**. PRO follows the game language. Chinese locales use Chinese labels. Other locales use English for PRO controls. Song names, artists, mapper names and search input stay in their original language.

Tap **Play** to select a local chart, **Browse → Get charts** to import or download, or **Settings → General → Game settings** to open the full settings panel. Native page styling and beat synchronization require the updated client.

## 主题参数

调整立即生效。要在下次启动时恢复，可前往插件管理保存界面状态。已保存的界面选项优先于以下默认值。

```json
{"motion":true,"artwork":true,"scale":0.86,"language":"auto"}
```

- `language` 默认 `auto`，跟随游戏语言。可用 `en` 或 `zh` 单独指定插件文案。原生设置、在线谱库与系统弹窗始终使用游戏语言。缺少 `ctx.locale` 的旧客户端默认显示中文，仍可通过此选项显示英文。
- `scale` 范围为 0.80 到 1.00。调小后触摸按钮仍保留可点击区域。
- 圆盘和外圈跟随当前实际播放的音乐。按谱面变速点、偏移和播放位置对齐，暂停或静音时停止脉冲。无有效谱面节拍时尝试从音频估计固定速度，无法识别时沿用缓慢呼吸。背景和三角纹理仍缓慢移动。关闭 `motion` 或启用宿主的减弱动态效果后，装饰动画和惯性停止，仍可直接拖动列表。
- 关闭 `artwork` 后，选曲页也使用内置雪夜背景，列表保留曲绘缩略图。

## 从源码打包

在本目录运行以下命令，确保 ZIP 根目录只有这三个文件。

```sh
python -m zipfile -c Phira-Theme-PRO-v1.4.0.zip manifest.json main.rhai images.json
```

仓库已包含 `images.json`。修改纹理脚本或插画后，使用 Node.js 22.2 或更新版本运行 `node assets.mjs`，并确保能从命令行调用 FFmpeg。界面和交互在 [main.rhai](main.rhai) 中实现，宿主负责动画和命中检测。

在仓库根目录运行 `cargo test -p phira --lib --no-default-features pulse_` 检查手势、分页、搜索、布局和兼容性。Windows 上单独运行下列测试，可在隔离谱库中检查实际渲染及两处游玩入口。截图保存到 `target/plugin-ui-qa/`。

```sh
cargo test -p phira --lib --no-default-features pulse_home_library_direct_game -- --ignored --test-threads=1
```
