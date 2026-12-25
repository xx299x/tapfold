# Tapfold

[![构建与发布](https://github.com/xx299x/tapfold/actions/workflows/package.yml/badge.svg?branch=main)](https://github.com/xx299x/tapfold/actions/workflows/package.yml)  [下载最新版本](https://github.com/xx299x/tapfold/releases/latest)

**轻按如常，长按展开。** 按住空格，用 E、S、D、F 移动光标。按住 Caps Lock，通过快捷键管理窗口。

Tapfold 使用 Rust 和 [CPUI](https://github.com/DEEIX-AI/cpui)，内置 [Kanata 1.11.0](https://github.com/jtroo/kanata/releases/tag/v1.11.0)。无需另装 Python、Qt 或 Kanata。支持以下两种桌面平台。

| 系统 | 安装 |
| --- | --- |
| Windows x64 | 下载 [Tapfold-windows-x64-setup.exe](https://github.com/xx299x/tapfold/releases/latest/download/Tapfold-windows-x64-setup.exe)，以当前用户安装。 |
| Ubuntu 24.04 或更新版本、兼容 Debian 的 Linux x64 桌面（glibc ≥ 2.39） | 下载 [Tapfold-linux-amd64.deb](https://github.com/xx299x/tapfold/releases/latest/download/Tapfold-linux-amd64.deb)，在下载目录执行 `sudo apt install ./Tapfold-linux-amd64.deb`。 |

发布页提供 SHA256SUMS 和签名更新清单。Windows 安装程序没有 Authenticode 签名，系统可能显示未知发布者。请从本仓库的 Releases 下载。

![首次设置](docs/welcome.png)

## 第一次使用

1. 打开 Tapfold，选择「日常办公」或「精简导航」。两种方案都将轻按 Caps Lock 映射为 Esc。
2. 确认长按时间，保存进入主界面。默认自动识别键盘，不用选择设备型号。点击键帽编辑动作，保存时会先用内置 Kanata 验证配置。
3. 退出其他 Kanata 服务后点击「启用键盘」。打开文本编辑器试试轻按空格和长按空格 + E。选择「暂停」或退出 Tapfold 可结束本次映射。运行中保存会重新启动映射。

**紧急退出 Kanata** 请同时按左 Ctrl + 空格 + Esc。Tapfold 不会主动停止其他程序启动的 Kanata，默认关闭自动启用。

![编辑键位](docs/keyboard.png)

![左侧键层栏与组合键](docs/sidebar.png)

Linux 启用时自动查找当前座席的实体键盘，排除虚拟输入和媒体控制接口。「设置」可手动限定一把键盘，换键盘后请重新启用。需要授权时使用系统对话框为当前账号设置键盘和 `/dev/uinput` 的访问权限。该账号下的程序也能读取按键和模拟输入，请只在可信账号下授权。设备重连或重启后可能需要重新授权。Windows 使用系统键盘。

## 自定义键层和命令

键盘、鼠标和手柄共用左侧键层栏。点击层名后在右侧编辑按键。键盘组合层缩进显示在触发键下方，右侧标注组合键。「搜索全部映射」可跨键层查找按键、应用名和动作，点击「定位」可进入对应键层。

- **基础层**可以直接改写单键。例如选 F8，切换至「本机命令」，选一个脚本或输入 `sh ~/bin/launch.sh`。触发键在这里设置轻按动作。
- **新增键层**后直接按下并松开一个键，或者按住触发键再按修饰键。识别结果会预填层名，核对后点「创建键层」。触发键已占用时可查看已有层或重新录入。「编辑层 → 按键录入」可更换触发键。空格和 Caps Lock 为固定层。
- **录入期间**会暂停本程序正在运行的键盘映射，录入结束后恢复。按 Esc、切走窗口或等待 15 秒可停止录入。Linux 可使用已授权键盘的实体按键。缺少权限时使用窗口按键，可先按修饰键再按普通键。系统拦截的组合可通过「手动选择」填写。
- **指针层**随日常办公方案提供。也可通过「新增键层 → 手动选择 → 使用反引号指针模板」添加。轻按输出反引号，按住后用 I / J / K / L 移动鼠标，U / O 左右点击，P / 分号滚动，H / N 切换标签页。
- **单键和快捷键**选中键帽后点「录入按键」，按下 `Enter` 或 `Ctrl+Shift+P`，检查草稿后保存。「按键与动作」可直接选 Enter、Delete、Home 或搜索常用动作。Esc 用于取消录入，需要输出 Esc 时从列表选择。系统拦截的快捷键也可切到「快捷键」手动输入。
- **本机命令**由当前用户执行，Linux 使用 `/bin/sh -c`，Windows 使用 `cmd.exe`。仅填写可信命令。命令以明文保存在本机及本地回滚备份中，请勿包含密码。云同步和导出的方案只保存 `local` 标记，另一台电脑需自行配置对应命令。已配置相同键位的电脑保留其本机命令。

![为反引号和数字键绑定本机脚本](docs/command.png)

## 窗口管理

1. Windows 可直接使用普通桌面程序。GNOME 用户请先在「设置 → GNOME 窗口管理」安装或更新 Tapfold 组件，注销并重新登录后，在窗口管理页刷新。选择窗口需要第 3 版或更高版本。
2. 新方案默认用 **Space + F1** 打开收藏确认框。升级保留原键位，在「窗口管理 → 设置快捷键」自行选择入口。也可以直接「添加窗口」，按应用或标题搜索。
3. 确认收藏前，可点「点击录入快捷键」，按住 Space 再按 1，全部松开。也可以用 Ctrl + Shift + P 或手动选层。确认时才创建缺少的键层，已有动作须勾选替换。只收藏也可以，稍后点收藏旁的「设置快捷键」。
4. 按 **Space + 1** 唤起所选窗口。原窗口已关闭时优先切回该应用的其他窗口，找不到运行窗口时再尝试启动。不同文档可分别收藏。跨会话保留应用关联，不保证恢复原文档。受系统保护的窗口和缺少独立启动入口的程序可能不可用。

### 多窗口唤起

在「窗口管理」点收藏名下的唤起方式，或在键帽的「窗口管理」动作里切换。键盘、鼠标和手柄引用同一收藏时共用设置。新建应用收藏默认使用「轮换窗口」，已有收藏保留原设置。需要为同一个应用设置不同的行为时，可以为另一个窗口单独创建收藏。

| 唤起方式 | 按下快捷键时 |
| --- | --- |
| 轮换窗口 | 先回到最近使用的匹配窗口。应用已在前台时，切换到最久未使用的匹配窗口。连续按可遍历多个窗口，只有一个时保持前台。 |
| 仅唤起 | 唤起匹配窗口，已在前台时保持不动。 |
| 再按最小化 | 窗口已在前台时最小化它，否则唤起。 |
| 指定窗口 | 选取运行中的窗口时可用。原窗口关闭后优先使用同一应用的其他窗口。换电脑后需重新指定。 |

应用模式可设置「标题包含」，例如只轮换标题里带有项目名的窗口。标题条件区分大小写，只在本机保存。已发现应用窗口却没有匹配标题时，Tapfold 会阻止新建。应用确实未打开时会尝试启动。Windows 会等待最小化恢复，再检查前台切换结果。系统拒绝切换时会尝试通过任务栏提醒。跨权限级别、其他虚拟桌面或受保护的窗口仍可能无法切换。

![窗口收藏与快捷键](docs/favorites.png)

「键盘」里对应键层的键帽会显示本机应用图标，悬停查看完整名称。缺少图标时显示收藏名。在键盘、鼠标和手柄映射里都可选择收藏。管理时可单独解除键位，删除收藏需要同时解除关联。修改进入草稿时，请点击顶部的保存按钮。

![键层上的应用图标](docs/window-keys.png)

命令行使用 `tapfold window list` 查看可选窗口（含当前标题），用 `tapfold window add ID` 收藏并取得收藏编号 REF。用 `tapfold window favorites` 列出收藏和绑定，再用 `tapfold window bind spc 1 REF` 设置键位，`tapfold window recall REF` 唤起。按键有冲突时需显式加 `--replace`。使用 `tapfold mouse bind base Side window:REF tap` 可绑定鼠标侧键。示例中的 ID 和 REF 需换成实际编号。窗口操作需要桌面会话。

使用 `tapfold window mode REF cycle`、`focus` 或 `toggle` 选择应用模式，这会解除原来的指定窗口。用 `tapfold window title REF "项目名"` 限定本机窗口，传入空字符串可清除。用 `tapfold window link REF ID` 重新指定窗口。`tapfold window favorites` 返回的 `mode` 为 `pinned` 表示指定窗口。

### 应用切换与 GNOME

选中键帽，在下方动作类型里选择「窗口管理」。一个搜索框列出收藏和运行中的窗口，Linux 还可直接搜索已安装的应用，Windows 可点「选程序」选择本机 EXE。Windows 和 Linux 都可以在「高级设置」填写标题片段。Linux 还可指定窗口类名。自定义启动命令仅在需要启动时使用，留空时按桌面应用 ID 启动。完整上传会同步应用名称和启动标识。自定义启动命令、窗口标题和脚本只在本机保存。

在支持独立用户服务的 Linux 桌面上，Tapfold 通过 systemd 用户会话启动应用和本机脚本。新启动的程序有独立的进程组，关闭 Tapfold 或暂停键盘不影响它们。未提供相应 systemd 功能时使用独立会话启动，系统监视器的分组取决于桌面环境。脚本异步启动，建议在脚本内自行记录运行结果。

在「设置 → GNOME 窗口管理」安装 Tapfold 自带的用户扩展，首次安装后注销并重新登录 GNOME。扩展在桌面会话里匹配窗口、切换工作区及操作窗口，不接收启动命令。Tapfold 负责启动未运行的应用。不需要第三方窗口切换扩展。GNOME 组件未连接时只尝试切换已有的 X11 或 XWayland 窗口。查询失败、窗口标题不匹配或桌面锁定时均不启动应用。首次启动后，同一桌面应用 ID 或窗口类名的快捷键共享 30 秒的启动保护，识别到窗口后解除。按最近使用顺序轮换需要第 5 版组件。旧版组件仍按创建顺序轮换，更新后需重新登录 GNOME。

```sh
tapfold desktop install
tapfold desktop status
tapfold desktop apps
tapfold bind spc 1 --app org.gnome.Calculator.desktop
```

### 组合层

在「键盘」左侧选中键层，点击下方的「组合层」可查看该键的组合、绑定数和冲突。点击「添加」打开预填表单，点击「查看按键」进入已有层。也可点键盘图中的修饰键查看或设置组合。修改进入草稿，保存并应用后生效。

- 空格、Caps Lock 及自定义长按层可与 Shift、Alt、Ctrl、Super 组合。使用时先按住触发键，再按住修饰键，松开修饰键返回。右侧修饰键已有独立动作时，保留该动作，用左侧切层。
- 空格与 Caps Lock 共用一个双向组合层。Alt、Super、Super + Shift 也可作为全局层，映射只在键盘服务运行时生效。
- 自定义触发键要先有单键层，才能新建对应组合。更换或删除父层的触发键前，先转移或移除子层。

![管理组合层](docs/layers.png)

## 命令行与智能体

运行 `tapfold --help` 查看用法。数据命令返回 JSON，失败时向标准错误写入 JSON 并返回非零退出码。Linux 上编辑配置无需图形会话。先用 `layer list` 检查现有键层，`actions` 列出键名与常用动作。每次修改都会校验方案，并检查其他进程是否已更新文件。

```sh
tapfold status
tapfold layer list
tapfold layer options spc
tapfold layer resolve Space Alt
tapfold layer show spc
tapfold layer add menu 开发
tapfold bind menu p Ctrl+Shift+P
tapfold bind menu h Home
printf '%s' 'sh ~/bin/launch.sh' | tapfold bind base f8 --command -
tapfold config get > profile.json
tapfold config check profile.json
tapfold config apply profile.json
```

键盘命令可加 `keyboard` 前缀。`layer resolve` 只解析按键、检查是否可用，不会修改配置。以下示例展示组合层的完整操作，其中增删改和绑定都会直接写入本机方案。

```sh
tapfold layer add menu+alt 辅助
tapfold bind menu+alt e up
tapfold layer show menu+alt
tapfold layer rename menu+alt 光标
tapfold layer edit menu+alt menu+ctrl 光标
tapfold unbind menu+ctrl e
tapfold layer remove menu+ctrl
```

配置文件可用 `-` 从标准输入读取。修改整个方案时从刚导出的文件开始，保留未修改字段。`config restore` 可恢复上次替换前的方案。CLI 改动生效时，运行中的编辑器会载入更新并暂停映射，检查后可重新启用。已有草稿会保留，撤销修改后可载入磁盘版本。

同步从系统钥匙串或 `TAPFOLD_GIST_TOKEN` 获取令牌。用 `tapfold sync status` 在本机查看关联信息。使用 `tapfold sync apps` 在本机检查应用清单，`tapfold sync push --apps` 上传方案和收藏。`tapfold sync push` 只更新方案文件。用 `tapfold sync pull` 预览，核对后用 `tapfold sync pull --apply` 替换。Windows 上用 `tapfold sync copy-from linux` 预览 Linux 键位，加 `--apply` 确认复制到本机。Linux 上将来源换成 `windows`。没有本机关联时自动查找账号的 Tapfold Gist，允许手动传入 ID。`tapfold sync push --new` 明确要求另建一份。令牌、设备选择和命令正文不会上传。

## 软件更新

在「设置 → 软件更新」手动检查，或打开「自动检查并下载」并保存。默认关闭，只影响这台电脑。开启后，应用在启动时和运行期间每 24 小时检查 GitHub Releases。此请求不携带 Gist 令牌、用户配置或设备标识。发现新版后下载到本机缓存，通过验证后在托盘和界面提示。

保存草稿后再确认安装。Linux 会请求系统授权，成功后重启 Tapfold。Windows 会退出 Tapfold 并打开安装向导。CLI 安装前请先保存工作并退出旧版，安装后重新打开。

```sh
tapfold update status
tapfold update check
tapfold update auto on
tapfold update download
tapfold update install
```

`status` 只读本机，`check` 联网但不下载安装包，`download` 只缓存已验证的新版，`install` 明确请求安装。用 `tapfold update auto off` 关闭自动检查。更新器只接受比当前版本新的正式版。它用内置 Ed25519 公钥验证清单签名，再检查当前平台安装包的 SHA-256，安装前再次检查。

## 启动与托盘

在「设置 → 登录与启动」开启「登录时启动到托盘」，可分别选择自动启用键盘、鼠标或手柄。自动启用在普通打开和登录启动时生效，仅保存在本机。托盘重启会保留暂停状态。缺少权限时按提示操作，首次启用前请检查映射。Linux 使用用户的 XDG Autostart 文件，Windows 使用当前用户的 Run 注册表项。

```sh
tapfold devices
tapfold startup status
tapfold startup on
tapfold startup auto keyboard
```

`startup off` 关闭登录自启。`startup auto` 后可同时指定 `keyboard mouse pad`，不带参数会关闭所有自动启用选项。

![运行中的纸燕](assets/tapfold.png) ![暂停状态](assets/paused.png)

支持系统托盘时，关闭窗口后服务继续运行。选择「打开 Tapfold」或重新从应用菜单启动可回到窗口。没有托盘时关闭最后一个窗口会退出程序。

- 分别启用或暂停键盘、鼠标和手柄。「全部暂停」会记住正在运行的服务，恢复时只开启这些服务。
- 「重启运行中的服务」重新读取已保存到应用的设置并重建输入服务。「重启 Tapfold」重启应用并尝试恢复之前运行的服务。
- 「退出 Tapfold」停止所有服务并移除托盘图标。首次设置完成前、修改未保存时，启动相关菜单会置灰。

## 全屏游戏自动暂停

「设置 → 全屏游戏」默认开启。前台游戏在名单里并且全屏时，Tapfold 暂停已启用的键盘、鼠标和手柄映射。退出全屏或切到其他应用时只恢复本次自动暂停的设备。进入和退出分别等待约 450 ms 和 850 ms 再切换，键盘引擎重启还需要短暂初始化。托盘可选择「立即恢复映射」或「离开游戏后保持暂停」。普通最大化窗口和名单外的全屏视频不会触发。

可以更改暂停的设备，在游戏列表中搜索、移除或添加游戏，最后点击保存。列表与开关只保存在这台电脑，不上传 Gist。

- Windows 按游戏的可执行文件名匹配。点击「选程序」选择游戏本体的 EXE，再点击「添加」。窗口需覆盖整块显示器，含无边框全屏。受系统保护且无法查询进程名的窗口可能无法识别。
- Linux 可填写窗口类名或应用 ID。GNOME Wayland 需在「设置 → GNOME 窗口管理」更新至第 4 版组件并注销重登。X11 使用窗口管理器提供的前台窗口与全屏标记。其他 Wayland 桌面暂不支持检测。

```sh
tapfold game status
tapfold game add "Example Game.exe"
tapfold game devices keyboard mouse pad
tapfold game remove "Example Game.exe"
tapfold game off
tapfold game on
```

## 鼠标和手柄

键盘、鼠标、手柄分别启停。鼠标默认识别全部兼容接口，手柄默认选择第一台，也可指定一个设备。页面会自动刷新设备列表，启用时按当前列表连接。Linux 按需授权，授权后当前账号的其他程序也能读写对应设备和虚拟输入设备。没有连接硬件时也能编辑方案。

选中手柄或鼠标图上的按键，点「录入按键」，在键盘上按下并松开 Enter、Delete、Home 或 Ctrl+Home。也可以点「选择单键」，直接选回车、删除、方向键等。Esc 取消录入，绑定 Esc 时请用列表。可选点按一次或持续按住，基础层和组合层都可用。保存后点击对应设备的启用按钮。鼠标中键和两个侧键可映射，左右键和滚轮保持原操作。

![鼠标按键](docs/mouse.png)

在「新增键层」填写层名和触发键。例如以侧键 1 为触发键，在这一层给中键绑定 Ctrl+T。按住侧键 1 再按中键可新建标签页。手柄同样支持按住层，切换到「摇杆」还能为每层单独设置左右摇杆用途。未设置的按键沿用基础层。触发键可单独绑定点按动作，参与组合时不会触发点按。旧版组合键自动显示为按住层。「编辑层」可改名、更换触发键或删除整层。

**按住触发输入法** 可在「手柄」添加 RT → Ctrl + Win，也可在「鼠标」添加侧键 1 → Ctrl + Win。使用「持续按住」，按下时依次发送 Ctrl 和 Win，松开时按相反顺序释放。需要微信输入法等目标软件已配置相同的全局快捷键。Tapfold 不录音、不做识别。键盘层也可以选择 Ctrl+Win 动作。

![手柄按键与组合映射](docs/controller.png)

「载入常用方案」适用于尚未设置手柄按键的配置。下面的绑定都可以修改。

| 操作 | 作用 |
| --- | --- |
| RT | 持续按住 Ctrl + Win |
| A / B | 鼠标左键 / 右键，可按住拖动 |
| X / Y | 复制 / 粘贴 |
| RB + X / RB + Y | 撤销 / 重做 |
| 方向键 | 上、下、左、右 |
| 左摇杆 / 右摇杆 | 移动指针 / 滚动页面 |
| 按住 LB | 临时降至设定的精细速度，默认 20% |

在「新增键层」指定同一设备的按住键。按下前缀再按触发键，任一键松开即释放组合。若前缀也有单键动作，设为点按后，单独松开才会触发。输出支持 Ctrl、Win、Alt、Shift 的任意组合，可加一个字母、数字、F1 到 F12、方向键、Space、Tab、Enter、Esc、Backspace、Insert、Delete、Home、End、PageUp 或 PageDown。MouseLeft、MouseRight 和 Fine 分别代表鼠标左右键与精细模式。

鼠标、手柄均支持 `layer list / options / show / add / rename / edit / remove`。先用 `options` 查询按键和占用。绑定的最后一项 `tap` 表示点按，`hold` 表示持续按住。手柄还可用 `pad starter` 为未设置按键的手柄载入常用方案。

```sh
tapfold mouse layer options
tapfold mouse layer add Side 浏览器
tapfold mouse bind Side Middle Ctrl+T tap
tapfold mouse layer show Side
tapfold mouse unbind Side Middle
tapfold pad layer options
tapfold pad bind base A Enter tap
tapfold pad bind base B Delete tap
tapfold pad layer add LB 阅读
tapfold pad bind LB A PageDown tap
tapfold pad bind LB B Home tap
tapfold pad sticks LB scroll off
tapfold pad sticks LB inherit
tapfold pad tuning
tapfold pad tuning precision 20
```

![摇杆调节](docs/sticks.png)

两个摇杆可分别关闭、移动指针或滚动。调节中心死区可减少漂移，增大响应曲线可降低小幅推杆时的速度。扳机按下阈值为 55%，松开阈值为 35%。暂停对应设备或设备断开时，程序会尝试释放已发送的按键。

- Linux 使用 evdev 和 uinput，支持标准游戏手柄布局及普通相对移动鼠标。选中的鼠标会被独占，移动、左右键、滚轮和未配置的标准鼠标键会转发给系统。设备断开后请重新连接、刷新并启用。
- Windows 支持 XInput 手柄，鼠标映射对系统所有鼠标生效。两个平台均支持改写鼠标中键和两个侧键。手柄原始输入仍可能传给游戏，玩游戏前建议暂停对应设备。

## 同步到其他电脑

「同步」通过 GitHub Gist 手动上传或下载。默认不联网。令牌只用于发起请求，可勾选保存到系统钥匙串，Linux 需要可用的 Secret Service。非公开 Gist 仍可通过链接访问。

### 在两台同系统电脑间同步

1. 在第一台电脑填入具有 Gists 读写权限的 GitHub 访问令牌，点击「上传方案和收藏」。程序会查找账号已有的 Tapfold Gist，找不到时才新建。存在多份时可在「高级设置」指定 ID。
2. 在第二台电脑使用同一账号的令牌，点「下载并预览」。核对应用、路径和键位，确认后会暂停映射，保留一份替换前的本机备份。已有的有效本机关联优先保留，找不到程序的收藏会显示「待关联」。可在「窗口管理 → 关联」选择正在运行的窗口。
3. 检查后启用映射。以后在任一台电脑修改并上传，另一台先下载再编辑。上传会检查上一次同步的版本并在写入前复查。Gist 不提供原子冲突检测，请避免同时上传。

同一个 Gist 分开保存两个系统的文件。

| 内容 | Linux | Windows |
| --- | --- | --- |
| 键层、键位、长按时间、鼠标和手柄映射、摇杆参数、收藏编号 | `tapfold-linux.json` | `tapfold-windows.json` |
| 收藏名称、应用启动信息、切换方式，包括尚未分配快捷键的收藏 | `tapfold-linux-apps.json`，桌面应用 ID 和窗口类名 | `tapfold-windows-apps.json`，EXE 路径，用户目录可用 `%USERPROFILE%` 代替 |

**请仅使用自己信任的 Gist。** 知道链接的人可读取应用名和路径。勾选「仅上传方案和收藏编号」可跳过应用清单，之前上传的路径仍在 Gist 中。此时仅显式选择随方案上传的名称写入方案文件。窗口标题、临时窗口标识、图标、命令正文、设备选择、启动设置、令牌和备份保留在本机。

### 从另一系统复制键位

例如在 Windows 点「从 Linux 复制键位」，预览并确认后，键盘层、按键和长按时间替换为本机副本。保留 Windows 的鼠标、手柄和收藏，同一层同一键已绑定的本机应用和命令优先保留。Linux 应用名称、启动信息和未绑定的收藏不会带过来。

原来指向同一应用的键位会共用一个待关联项。点对应键帽选择本机程序或运行中的窗口，即可关联整组键位。脚本需在本机填写。微调后点击「上传方案和收藏」，其他 Windows 电脑就能直接下载 Windows 这份。跨系统复制只改本机，不会写回来源系统。

![云同步](docs/sync.png)

## 本地数据

- Linux 使用 `$XDG_CONFIG_HOME/tapfold/linux.json`，默认在 `~/.config/tapfold/`。
- Windows 使用 `%APPDATA%\tapfold\windows.json`。
- 同目录的 `bin/1.11.0/` 由程序释放内置 Kanata，运行错误写入 `kanata.log`。配置文件不包含 GitHub 令牌。卸载前可在云同步页清除系统钥匙串中的令牌。

## 构建

安装稳定版 Rust。Ubuntu 构建需要 `build-essential pkg-config libdbus-1-dev libgdk-pixbuf-2.0-dev`，设备授权需要 `acl pkexec`。Windows 使用 MSVC 工具链。

```sh
cargo run --release --locked
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
node --test tests/windows.mjs
```

Linux 运行 [packaging/linux-deb.sh](packaging/linux-deb.sh) 构建 DEB，最低 glibc 版本取决于构建环境及内置 Kanata。Windows 完成 Release 构建后用 Inno Setup 6 编译 [packaging/windows.iss](packaging/windows.iss)。[GitHub Actions 工作流](.github/workflows/package.yml) 在主分支、拉取请求和手动运行时检查敏感信息、格式、Kanata 摘要、Clippy、测试及两端安装结果。普通构建只有读取权限。

发布默认只递增最小版本号（patch，例如 `0.2.3` → `0.2.4`），除非明确要求升级次版本或主版本。同步修改 `Cargo.toml`、`Cargo.lock` 与 `packaging/windows.iss` 版本，然后推送与版本一致的 `vX.Y.Z` 标签。两端构建和检查都完成后，独立发布作业通过 GitHub 的 `release` 环境签署清单，核对公钥并发布安装包和校验文件。环境密钥 `TAPFOLD_RELEASE_KEY` 只用于此作业。不要直接覆盖密钥，轮换前需要先向旧客户端分发可信的新公钥。

Rust 依赖的许可和声明见 [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt)。

Kanata 作为独立进程运行，使用未经修改的发行二进制文件。见[版本与校验值](vendor/kanata/manifest.json)、[LGPLv3](vendor/kanata/LICENSE)、[GPLv3](vendor/kanata/GPL-3) 和[对应源码](https://github.com/jtroo/kanata/tree/v1.11.0)。
