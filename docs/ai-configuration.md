# 用 AI 配置 Tapfold

[返回首页](../README.md) · [使用手册](guide.md) · [推荐键位](shortcuts.md)

Tapfold 提供 JSON 输出的命令行，适合由你使用的本机 AI 助手读取和配置。Tapfold 自身不内置模型，不需要 AI 密钥，也不会自动上传配置。先安装 Tapfold，并确保助手能运行 `tapfold --help`；Windows 如果找不到命令，请提供安装目录中的 `tapfold.exe` 完整路径。macOS 可使用 `/Applications/Tapfold.app/Contents/MacOS/tapfold`。

## 直接复制这段

```text
请帮我配置本机 Tapfold。

1. 先运行 tapfold --help、tapfold status、tapfold layer list 和
   tapfold actions，依据本机版本支持的命令工作。
2. 我的需求：【常用软件、想简化的操作、偏好的触发键】。
   不清楚目标软件的快捷键时先问我，不猜 AI 软件的唤起键或应用路径。
3. 先只读检查，列出「触发键 → 原动作 → 新动作」表，说明冲突和
   对现有键位的影响，等我确认后再修改。
4. 优先用 tapfold bind 逐项修改，不重置整套配置、不删除其他键层。
   先用 tapfold layer resolve 检查新触发键，缺少键层才创建。
5. 修改前用 tapfold config get 导出一份带日期的方案备份。
   不覆盖已有备份。含 local 或窗口收藏的键位要单独指出；
   未经明确同意，不替换它们，不读取或发送令牌和命令正文。
6. 应用和窗口先用 window list / window favorites 查询实际编号。
   Windows EXE 路径、Linux desktop ID 和 macOS .app 路径先核实，不编造。
7. 修改后运行 tapfold config check，读取结果，失败时停止并报告。
   告诉我改了什么、怎样在界面重新启用、怎样暂停和撤回本次改动。
8. 不自动开启同步、自启动或更新，不执行本机脚本。
```

需求可以写得很具体，例如：

> 我主要用浏览器和 VS Code。希望空格 + N 保存，Caps + Alt + P 打开命令面板；不要改掉我已有的应用快捷键。先检查这些键位是否占用。

> 我已经在 AI 输入法中把「按住说话」设为 Ctrl + Win，请把手柄 RT 设为持续按住这个组合，其他手柄映射保持原样。先预览再修改。

AI 工具的全局唤起键因软件和个人设置而异，先在目标工具里确认，再交给助手映射。Tapfold 只发送按键，不录音，也不提供语音识别。

## 给助手的命令速查

以下只读命令适合先执行：

```sh
tapfold --help
tapfold status
tapfold actions
tapfold layer list
tapfold layer show spc
tapfold layer options spc
tapfold layer resolve Space Alt
tapfold config get
tapfold config check
```

需要窗口标识时再运行 `tapfold window list`，它的输出包含当前窗口标题；只在本机使用即可，不必粘贴到远程对话中。鼠标与手柄分别使用 `tapfold mouse layer options` 和 `tapfold pad layer options` 查询可用键名。

用户确认后的修改示例：

```sh
tapfold bind spc n Ctrl+S
tapfold bind caps+alt p Ctrl+Shift+P
tapfold config check
```

这些命令会直接写入本机。第二行要求 `caps+alt` 已存在；先用 `layer list` 检查，旧方案没有时才运行 `tapfold layer add caps+alt 开发工具`。不要重复创建已有层。运行中的编辑器发现 CLI 更新后会暂停键盘映射；检查后在界面重新启用。

## 备份与撤回

- `tapfold config get` 导出的是可同步方案，**不含本机脚本正文、临时窗口关联及设备授权**。助手应保留原始导出文件，仅从副本修改，并记录逐项改动。需要替换本机脚本时，请先由用户另行备份本机配置目录。
- 撤回少量 `bind` 改动时，按修改前的键位表逐项恢复。**`config restore` 不是任意一条命令的撤销**，它恢复的是最近一次整套方案替换前的备份。
- 替换整个方案：先 `tapfold config check 文件名`，确认后 `tapfold config apply 文件名`。这会保留一份替换前备份，可用 `tapfold config restore` 撤回；下一次替换会更新这份备份。
- 默认键盘方案可用 `tapfold config default` 预览，确认后 `tapfold config reset --apply`。这会移除自定义键盘层和键位，保留窗口收藏与鼠标、手柄设置，原键盘快捷键需要重新分配。

如果对配置没把握，让助手只给方案和命令，不执行。保存后可先在普通文本编辑器中测试。紧急停止：**左 Ctrl + 空格 + Esc**。
