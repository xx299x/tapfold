use super::Studio;
use crate::{backend, profile::Profile};
use cpui::Ui;

pub(super) struct Learn {
    text: String,
    reset: bool,
}

impl Default for Learn {
    fn default() -> Self {
        Self {
            text: "把光标放在这里，试着向左或向右移动。".into(),
            reset: false,
        }
    }
}

impl Studio {
    pub(super) fn getting_started(&mut self, ui: &mut Ui<'_>) {
        ui.column().w_fill().max_w(800).self_center().gap(16).children(|ui| {
            ui.row().w_fill().items_center().children(|ui| {
                ui.title("一分钟，学会第一组快捷键");
                ui.spacer();
                if ui.button("进入键盘编辑").outline().clicked() {
                    self.page = 0;
                }
            });
            ui.text("先学一个动作就够了。这里的练习会使用真实的键盘映射。")
                .muted().w_fill();
            ui.card().w_fill().p(20).gap(12).children(|ui| {
                ui.row().w_fill().items_center().gap(16).children(|ui| {
                    ui.heading("01  启用键盘");
                    ui.spacer();
                    self.toggle(ui);
                });
                ui.text(if self.engine.is_some() {
                    "映射已启动。点击下面的输入框开始练习；要停止，点击「暂停」。"
                } else {
                    match std::env::consts::OS {
                        "macos" => "先在系统设置的「隐私与安全性 → 辅助功能」中允许 Tapfold，重新打开后点击「启用键盘」。",
                        "windows" => "点击右侧「启用键盘」，先在普通权限的文本编辑器里试用。",
                        _ => "点击右侧「启用键盘」。如提示授权，请按系统提示操作。",
                    }
                }).w_fill();
                ui.text("先关闭其他键盘映射服务。紧急停止：左 Ctrl + 空格 + Esc。")
                    .text_sm().muted().w_fill();
            });
            ui.card().w_fill().p(20).gap(12).children(|ui| {
                ui.heading("02  轻按输入，按住移动");
                ui.text("点击练习框 → 按住空格，再按 S / F → 光标左右移动 → 松开空格继续打字。")
                    .w_fill();
                ui.text_input(&mut self.learn.text).w_fill()
                    .placeholder("在这里打几个字，再试试空格 + S / F");
                ui.text("空格 + E / D 是上下移动，适合到多行文本编辑器里试。默认轻按 Caps Lock 切换大小写。")
                    .text_sm().muted().w_fill();
                if self.engine.is_none() {
                    ui.text("当前未启用：练习框只会正常打字。先完成第 1 步。")
                        .text_sm().muted().w_fill();
                }
            });
            ui.card().w_fill().p(20).gap(12).children(|ui| {
                ui.heading("03  给一个常用窗口设快捷键");
                ui.text("先切到想收藏的应用，按住空格再按 F1；在弹出的确认框中，把它绑定到空格 + 1。下次就用这个组合唤起它。")
                    .w_fill();
                ui.text(match std::env::consts::OS {
                    "linux" => "GNOME 用户先在设置里安装窗口组件并注销重登。也可在「窗口管理」直接添加，练习不依赖窗口组件。",
                    "macos" => "功能键可能需要同时按 Fn。也可以在「窗口管理」直接添加。",
                    _ => "也可以在「窗口管理」直接添加。",
                })
                    .text_sm().muted().w_fill();
                if ui.button("打开窗口管理").outline().clicked() {
                    self.page = 5;
                }
            });
            self.default_overview(ui);
            ui.text("没有效果？检查是否已启用，先按住空格再按字母。")
                .muted().w_fill();
        });
    }

    fn default_overview(&self, ui: &mut Ui<'_>) {
        ui.heading("熟悉后，再展开这些键位");
        for (keys, description) in [
            (
                "空格 + E / S / D / F",
                "上下左右；C / V 复制粘贴，N 保存，H 查找",
            ),
            (
                "空格 → Shift + 方向字母",
                "文字选区；A / G 按词选择，P / 分号选至行首尾",
            ),
            ("Caps Lock + S / F", "窗口左右分屏；E 最大化，W 切换窗口"),
            (
                "Caps Lock → Shift",
                "浏览器：T 新标签，R 恢复标签，D 地址栏",
            ),
            (
                "Caps Lock → Alt",
                "开发工具：P 命令面板，F 找文件，S 全局搜索",
            ),
            (
                "反引号 + I / J / K / L",
                "移动指针；U / O 左右点击，P / 分号滚动",
            ),
        ] {
            ui.row().w_fill().gap(16).children(|ui| {
                ui.text(keys).w(260).font_semibold();
                ui.text(description).w_fill().muted();
            });
        }
        ui.text("以上是默认推荐。升级不会改写旧键位，可在「设置 → 默认推荐键位」恢复。组合层请先按住空格或 Caps Lock，再按修饰键。开发工具按键面向 VS Code 默认快捷键，目标应用可自行改键。")
            .text_sm().muted().w_fill();
    }

    pub(super) fn defaults_settings(&mut self, ui: &mut Ui<'_>) {
        ui.card().w_fill().p(18).gap(12).children(|ui| {
            ui.row().w_fill().items_center().gap(12).children(|ui| {
                ui.heading("默认推荐键位");
                ui.spacer();
                if ui.button("重新查看使用指南").ghost().clicked() {
                    self.page = 6;
                }
                if ui.button("预览并恢复默认").outline().clicked() {
                    self.learn.reset = !self.learn.reset;
                }
            });
            ui.text("升级保留你的键位。需要新的推荐快捷键时，可预览后恢复默认键盘方案。")
                .w_fill().muted();
            if !self.learn.reset {
                return;
            }
            self.default_overview(ui);
            let p = Profile::preset(true);
            let total: usize = (0..p.count()).map(|i| p.map(i).len()).sum();
            ui.text(format!("将替换为 {total} 项推荐绑定，重置键盘层、自定义按键和长按时间。原键盘方案及本机命令会保留一份备份；收藏、鼠标、手柄与启动设置保留，收藏的键盘快捷键需重新分配。确认后键盘暂停。"))
                .w_fill();
            let blocked = self.dirty() || self.sync.task.is_some();
            if blocked {
                ui.text("请先保存或撤销草稿，并等待同步完成。").w_fill();
            }
            ui.row().gap(12).children(|ui| {
                if ui.button("确认恢复默认键盘").primary().disabled(blocked).clicked() {
                    let mut next = self.saved.clone();
                    next.reset_keyboard();
                    let result = backend::check(&self.root, &next).and_then(|_| self.commit(next));
                    if result.is_ok() {
                        self.engine.take();
                        self.game.manual(1);
                        self.layer = 0;
                        self.edit = Default::default();
                        self.learn.reset = false;
                    }
                    self.report(result, "已恢复默认键盘并暂停映射。可用下方的备份按钮撤回。");
                }
                if ui.button("取消恢复").ghost().clicked() {
                    self.learn.reset = false;
                }
            });
        });
        if let Some(p) = self.saved.backup.clone()
            && ui
                .button("恢复上次替换前的方案")
                .outline()
                .disabled(self.dirty() || self.sync.task.is_some())
                .clicked()
        {
            let result = self.replace(p, None);
            self.report(result, "已恢复备份，映射已暂停。");
        }
    }
}
