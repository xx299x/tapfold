# Tapfold

**轻按如常，长按展开。** 按住空格，让 E / S / D / F 变成方向键；松开，继续打字。用顺手的组合键编辑文字、切换窗口，也能配置鼠标与手柄。

[官网](https://tapfold-key.pages.dev/) · [界面预览](https://tapfold-key.pages.dev/preview/) · [下载最新版本](https://github.com/xx299x/tapfold/releases/latest) · [使用手册](docs/guide.md) · [推荐键位](docs/shortcuts.md) · [AI 配置指南](docs/ai-configuration.md)

![Tapfold 可视化键盘编辑器](docs/keyboard.png)

## 安装与第一分钟

| 系统 | 下载 |
| --- | --- |
| macOS 13+，Apple 芯片 / Intel | [下载通用预览版](https://github.com/xx299x/tapfold/releases/latest/download/Tapfold-macOS-universal.zip) · [安装和授权说明](docs/macos.md) |
| Windows x64 | [下载安装程序](https://github.com/xx299x/tapfold/releases/latest/download/Tapfold-windows-x64-setup.exe) |
| Debian / Ubuntu 系 Linux x64，glibc ≥ 2.39 | [下载 DEB](https://github.com/xx299x/tapfold/releases/latest/download/Tapfold-linux-amd64.deb)，运行 `sudo apt install ./Tapfold-linux-amd64.deb` |

1. 打开 Tapfold，选择「默认推荐」，保留 200 ms 长按时间并保存。
2. 点击「启用键盘」。在练习框中按住空格再按 **S / F**，光标左右移动；松开后正常输入。
3. 切到一个常用应用，按 **空格 + F1** 收藏，绑定到 **空格 + 1**，以后用它唤起窗口。

随时点击「暂停」恢复输入。**紧急停止：左 Ctrl + 空格 + Esc。** 有托盘时关闭窗口会继续运行，请用「退出 Tapfold」结束。

Linux 按提示授予设备访问权限；GNOME 窗口管理需安装随附组件并注销重登。请先退出其他键盘映射服务。安装包、摘要及签名清单均在 Releases；Windows 安装包暂未作 Authenticode 签名。

## 默认推荐，随时改成自己的

| 按住 | 常用操作 |
| --- | --- |
| 空格 | E / S / D / F 移动；C / V 复制粘贴；N 保存；H 查找 |
| 空格，再按 Shift | E / S / D / F 选择文字；A / G 按词选择 |
| Caps Lock | S / F 左右分屏；E 最大化；W 切换窗口 |
| Caps Lock，再按 Shift | 浏览器：T 新标签；R 恢复标签；D 地址栏 |
| Caps Lock，再按 Alt | VS Code：P 命令面板；F 找文件；S 全局搜索 |
| 反引号 | I / J / K / L 移动指针；U / O 左右点击 |

轻按空格正常输入，轻按 Caps Lock 切换大小写。组合层先按触发键，再按修饰键。目标软件需要支持相应快捷键。

升级保留原配置。老用户可在「设置 → 默认推荐键位」预览后恢复；会替换键盘键位，保留收藏和鼠标、手柄设置，并保留一份可撤回备份。[查看完整键位和恢复说明 →](docs/shortcuts.md)

## 让 AI 帮你配置

把下面这段复制给能运行本机命令的 AI 助手，补上自己的需求：

```text
请帮我配置 Tapfold。先运行 tapfold --help、tapfold status、
tapfold layer list、tapfold actions，了解本机版本和现有键位。
我的需求是：【填写常用应用与操作】。
先给出修改前后的键位表，说明冲突并等我确认；优先用 tapfold bind
逐项修改，不覆盖其他键位。不要猜测程序路径、窗口编号或 AI 软件快捷键。
修改前用 config get 导出备份，完成后用 config check 验证，
说明如何启用、暂停和撤回。不要自行同步配置、开启自启动或执行脚本。
```

Tapfold 不内置 AI，也不会自动把配置发送给模型。[更多提示词、示例和撤回方式 →](docs/ai-configuration.md)

## 继续了解

- [使用手册](docs/guide.md)：窗口收藏、组合层、鼠标与手柄、同步、启动和排障。
- [完整推荐键位](docs/shortcuts.md)：按场景查询快捷键。
- [构建与发布](docs/development.md)：Rust / CPUI、内置 Kanata、静态页面与发布流程。
- [反馈问题](https://github.com/xx299x/tapfold/issues) · [第三方许可](THIRD-PARTY-NOTICES.txt)

日常映射在本机运行。GitHub Gist 同步由你手动操作，自动更新可选开启。脚本、窗口标题与令牌保留在本机。

## 许可证

Tapfold 原创代码、文档和网站采用 [MIT + NO CLAUDE（MITNC-1.0）](LICENSE)。该许可证对 Anthropic 及其定义的相关方保留权利，属于源码可见许可。独立用户使用工具的条件见第 2(c) 条。第三方组件沿用[各自的许可证](THIRD-PARTY-NOTICES.txt)，包括独立运行的 [Kanata](vendor/kanata/LICENSE)。
