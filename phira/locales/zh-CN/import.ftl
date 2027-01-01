
info-fail = 加载谱面信息失败
search-mods = 搜索模组
nav-load-failed = 无法启动这份谱面
nav-limit = 页面层级已达上限，请先返回
nav-search-closed = 搜索面板已关闭
nav-chart-changed = 谱面已变更，请重新选择
nav-embedded = 内置谱面标识无效
nav-invalid-path = 谱面路径无效
nav-not-found = 本地谱面已不存在
nav-invalid-id = 谱面 ID 无效
nav-unavailable = 当前页面不支持该操作
search-charts = 搜索本地谱面
invalid-chart = 无效的谱面

importing = 导入中
import-success = 导入成功
import-failed = 导入失败
import-respack-success = 导入资源包成功
import-respack-failed = 导入资源包失败

batch-import = 批量导入
batch-importing = 批量导入中 ({ $current }/{ $total })
batch-import-confirm = 检测到批量导入数据，是否导入全部 { $count } 张谱面？
batch-import-success = 成功导入 { $count } 个谱面。
batch-import-downloaded-skipped = 已经下载过而跳过的谱面：{ $charts }
batch-import-failed = 批量导入失败
batch-import-failed-chart = 批量导入失败: { $chart }

warning = 警告
warning-new-speed-event = 该谱面使用了 RPE 1.7.0 引入的速度事件缓动。为兼容性考虑，Phira 默认不启用对该事件的支持。如果需要启用，请在谱面信息中勾选“新速度缓动”。
warning-attach-ui = 该谱面使用了 UI 绑定。Phira 最近的版本引入了 UI 绑定的修复，但可能会导致依赖旧行为的谱面出现问题。如有必要，请在谱面信息中取消勾选“UI 绑定修复”。

deeplink-title = 通过链接导入谱面
deeplink-confirm = 是否从链接下载谱面并导入到本地？
deeplink-unofficial = 非官方来源：该文件并非由 Phira 官方服务器（{ $host }）提供，请确认来源可信后再下载
deeplink-download = 下载
deeplink-bad-url = 谱面文件链接不合法
deeplink-downloading = 下载中…
deeplink-dl-failed = 下载失败
deeplink-too-large = 文件大小超出链接导入的上限（100 MiB）
deeplink-opening = 正在打开谱面…
deeplink-open-failed = 打开谱面失败

warning-rpen-features = 该谱面使用了RPEN引入的新特性。目前处于早期测试阶段，可能会导致显示错误，如有需要请在谱面信息中取消勾选“RPEN特性”
lane-import-title = 导入定轨谱面
lane-import-positions = 逐轨横坐标
lane-import-spacing = 等距间隔
lane-import-height = 判定线高度
lane-import-speed = 流速
lane-import-custom-layout = 自定义间距
lane-import-confirm = 转换并导入
lane-import-positions-help = 从左到右输入 { $count } 个横坐标，用逗号分隔。每个坐标须在 -675 到 675 之间。
lane-import-spacing-help = 输入能让所有轨道放在屏幕内的正间距。应用后所有轨道会居中等距排列。
lane-import-height-help = 输入 -450（底部）到 450（顶部）之间的高度。
lane-import-speed-help = 输入大于 0 且不超过 1000 的流速，默认 12。
