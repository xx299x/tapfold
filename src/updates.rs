use crate::update::{self, Release};
use anyhow::Result;
use cpui::{Ui, Waker};
use std::{
    path::PathBuf,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

struct Ready {
    release: Release,
    package: PathBuf,
}

enum Outcome {
    Current,
    Ready(Ready),
    Installed,
}

#[derive(Default)]
pub(super) struct Updates {
    pending: Option<mpsc::Receiver<Result<Outcome>>>,
    next: Option<Instant>,
    ready: Option<Ready>,
    message: String,
    installing: bool,
    pub(super) installed: bool,
}

impl Updates {
    pub(super) fn available(&self) -> bool {
        self.ready.is_some() && !self.installed
    }
    pub(super) fn installing(&self) -> bool {
        self.installing
    }
    fn run(&mut self, wake: Waker, job: impl FnOnce() -> Result<Outcome> + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        thread::spawn(move || {
            let _ = tx.send(job());
            wake.wake();
        });
    }
    fn check(&mut self, wake: Waker) {
        self.next = Some(Instant::now() + Duration::from_secs(24 * 3600));
        self.message = "正在检查版本并下载可用更新…".into();
        self.run(wake, || {
            let release = update::check()?;
            if !release.available() {
                return Ok(Outcome::Current);
            }
            let package = release.download()?;
            Ok(Outcome::Ready(Ready { release, package }))
        });
    }
    pub(super) fn poll(&mut self, auto: bool, app: &cpui::AppControl<'_>) {
        if let Some(rx) = &self.pending {
            let result = match rx.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => Err(anyhow::anyhow!("更新任务意外停止")),
            };
            self.pending = None;
            self.installing = false;
            self.message = match result {
                Ok(Outcome::Current) => {
                    self.ready = None;
                    "已是最新版本".into()
                }
                Ok(Outcome::Ready(ready)) => {
                    let line = format!("{} 已下载，签名和安装包校验通过", ready.release.version);
                    self.ready = Some(ready);
                    line
                }
                Ok(Outcome::Installed) => {
                    self.installed = true;
                    "更新已安装，正在重启".into()
                }
                Err(e) => format!("更新未完成，{e}"),
            };
        }
        if auto && !self.installed && self.next.is_none_or(|next| Instant::now() >= next) {
            self.check(app.waker());
        }
        if !auto {
            self.next = None;
        }
    }

    pub(super) fn settings(&mut self, ui: &mut Ui<'_>, auto: &mut bool, can_install: bool) {
        if cfg!(target_os = "macos") {
            ui.text("macOS 预览版请从 GitHub 手动更新。").muted();
            return;
        }
        ui.card().w_fill().p(18).gap(12).children(|ui|{
            ui.row().w_fill().gap(12).items_center().children(|ui|{
                ui.heading("软件更新");
                ui.text(format_args!("Tapfold {}",update::CURRENT)).muted();
                ui.spacer();
                ui.switch(auto,"自动检查并下载");
                if ui.button("检查更新").outline().disabled(self.pending.is_some() || self.installed).clicked() {
                    self.check(ui.waker());
                }
            });
            ui.text("启用后，启动时和运行期间每 24 小时从 GitHub 检查更新。只下载已签名版本，安装前需确认。").w_fill().muted().text_sm();
            if !self.message.is_empty() {
                ui.row().w_fill().items_center().gap(12).children(|ui|{
                    ui.text(&self.message).w_fill();
                    if let Some(ready)=&self.ready && !self.installed &&
                        ui.button(if cfg!(windows){"退出并启动安装程序"}else{"授权安装并重启"})
                        .primary().disabled(!can_install || self.pending.is_some()).clicked() {
                        let release=ready.release.clone();
                        let path=ready.package.clone();
                        self.installing=true;
                        self.message="正在启动安装程序…".into();
                        self.run(ui.waker(),move || {
                            release.install(&path)?;
                            Ok(Outcome::Installed)
                        });
                    }
                });
                if self.available() && !can_install {
                    ui.text("有未保存的修改或正在同步，请处理后再安装。").muted();
                }
            }
        });
    }
}
