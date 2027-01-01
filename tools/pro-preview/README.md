# PRO 1.4 离线界面预览

双击 `PRO-UI-Preview-1.4.exe` 即可在 Windows x64 上试用 PRO 主题，无需安装或登录。工具内置 12 首虚构谱面、不同的曲绘和示例成绩，仅使用内存中的状态。退出后清空设置与预设。

点工具栏的「EN」切换到英文，再点「中文」切回。用 `--english` 可以直接启动英文预览。原生设置、在线谱库与音乐节拍请在完整客户端中测试。

## 试用

1. 点中央 PRO 圆盘打开菜单。从「设置 → 界面」调整缩放、曲绘和动效。
2. 点「浏览谱面」切换网格与列表，尝试搜索、排序、难度和成绩筛选。支持 Ctrl + V 粘贴、Enter 确认、Delete 清空。
3. 在「开始游戏」的选曲页点歌，或在右侧用滚轮、上下拖动连续滚动。甩动后再按一下停止，点「定位当前」可找回选中曲。关闭「界面动效」会同时停用惯性和圆盘、背景的持续动效。
4. 点「模组」，用 MX 查找镜像，尝试保存组合、清除和套用预设。「开始游玩」展示传给宿主的样例谱面和模组名。
5. 顶栏可切换横屏比例，建议先用 20:9 看手机布局。点「空谱库」可在当前页面检查没有谱面时的显示。右键或 Esc 返回。「重置」恢复初始状态并保留当前比例。

工具只包含示例主题、绘制器、演示数据和交互逻辑。原生页面显示入口说明。工具不读取客户端存档、不连接服务器、不启动游戏。窗口比例仅用于布局预览，实际手机字体、系统安全区和触控反馈以真机为准。

## 从仓库根目录构建与验证

主题脚本和图片来自 `docs/plugins/examples/pulse/`，修改后重新构建。Windows x64 可用以下命令静态链接运行库并在隐藏窗口中检查交互。

```powershell
cargo rustc -p pro-preview --bin pro-preview --release --locked -- -C target-feature=+crt-static
$test = Start-Process -WindowStyle Hidden -FilePath .\target\release\pro-preview.exe -ArgumentList '--check' -Wait -PassThru
if ($test.ExitCode -ne 0) { throw "PRO preview check failed" }
```

显式使用 `--check` 时，工具会向当前目录下的 `target/pro-preview-qa/` 写入测试截图、样例曲绘和检查结果。使用 `--check --frames` 可输出 300 帧演示动画。普通预览无需传参数。
