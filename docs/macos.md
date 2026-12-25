# Tapfold for macOS · 预览版

支持 macOS 13 及以上，Apple 芯片和 Intel 共用一个通用包。预览版使用本机辅助功能和 Core Graphics，无需安装 Kanata 驱动。

1. 从 [GitHub Actions](https://github.com/xx299x/tapfold/actions/workflows/package.yml) 成功的构建中下载 `installer-macOS`，解开外层压缩包与 `Tapfold-macOS-universal.zip`，把 Tapfold.app 拖入「应用程序」。
2. 预览包使用临时签名，尚无 Apple Developer ID 签名和公证。若系统阻止启动，请先核实来源。可以使用下方命令自行构建。
3. 打开「系统设置 → 隐私与安全性 → 辅助功能」，允许 Tapfold 控制键盘和鼠标，重新打开应用。只有启用对应映射时才创建监听。重新安装后可能需要重新授权。
4. 保存默认方案，点击「启用键盘」，在文本编辑器按住空格再按 S / F，松开后继续输入。空格 + F1 可收藏当前应用，功能键可能需配合 Fn。点击「暂停」停止，紧急停止键盘可同时按 Control + 空格 + Esc。

内置复制、粘贴和保存使用 Command，按词移动使用 Option。自定义快捷键保留字面含义，Super / Win 对应 Command，Alt 对应 Option。Ctrl + 空格可能与系统输入法冲突。窗口平铺快捷键需要 macOS 15 或以上，并依赖系统快捷键设置。

「同步」使用独立的 `tapfold-macos.json` 与 `tapfold-macos-apps.json`。从 Linux、Windows 复制键位后检查自定义组合键，在本机重新关联应用。预览版支持 /Applications、/System/Applications 和系统 CoreServices 下的应用。配置位于 `~/Library/Application Support/tapfold/macos.json`。

窗口识别取决于目标应用对辅助功能的支持。鼠标使用系统中键和两个侧键，手柄使用 Game Controller 扩展布局。预览版暂需手动更新。尚需在物理设备上验证 Caps Lock、媒体键、键盘布局、窗口轮换和外设兼容性。

## 从源码构建

安装 Xcode Command Line Tools 和稳定版 Rust，在项目根目录运行

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
packaging/macos.sh
```

安装包生成在 `dist/Tapfold-macOS-universal.zip`。应用内的 CLI 位于 `/Applications/Tapfold.app/Contents/MacOS/tapfold`。
