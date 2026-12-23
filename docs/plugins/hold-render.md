# Hold 渲染插件 API v5

插件通过 `hold.render` 权限和 `on_hold_render(ctx, settings)` 声明长条主体的绘制方式。回调在插件重载时执行一次，`ctx.api` 为插件声明的版本。

```rhai
fn on_hold_render(ctx, settings) {
    #{ layout: "tile_from_tail" }
}
```

支持以下布局。

| layout | 行为 |
| --- | --- |
| `resource_pack` | 使用原有资源包绘制方式，保留 `hold_repeat` 设置 |
| `tile_from_tail` | 从尾端开始按主体贴图比例重复铺贴，靠近头部的最后一段按需裁切 |
| `percy` | 将可见尾端向头部移动，保留实际判定时间，需要 API v5 |

未启用插件、回调失败或返回值无效时，使用原有绘制方式。多个插件声明有效布局时，按插件索引顺序使用第一个。插件只选择布局，GPU 纹理采样由宿主完成。头尾贴图、长条位置、判定和计分沿用现有实现。

独立插件位于 [mania-hold](examples/mania-hold/)。运行 `python scripts/package_mania_hold.py` 可生成可导入的 ZIP。安装后在插件管理中手动启用。关闭插件即可恢复原有渲染。

## Percy 投皮

[Percy 插件](examples/percy-hold/) 使用以下回调。

```rhai
fn on_hold_render(ctx, settings) {
    #{ layout: "percy", tail_offset: settings.tail_offset }
}
```

`tail_offset` 以完整音符宽度为单位，默认 0.5，范围 0 到 4。数值越大，视觉尾端越早到达头部。实际释放时间、判定和计分保持原谱设置。主体沿用资源包原有的拉伸或平铺设置。

运行 `python scripts/package_percy_hold.py` 打包。导入并启用 Percy 插件时，请关闭旧的 osu!mania 长条铺贴插件。多个插件同时选择布局时，宿主使用索引中第一个有效布局。
