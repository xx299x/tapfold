# 构建与发布

[返回项目首页](../README.md)


安装稳定版 Rust。Ubuntu 构建需要 `build-essential pkg-config libdbus-1-dev libgdk-pixbuf-2.0-dev`，设备授权需要 `acl pkexec`。Windows 使用 MSVC 工具链。macOS 使用 Xcode Command Line Tools，详见 [macOS 构建说明](macos.md)。

```sh
cargo run --release --locked
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
node --test tests/windows.mjs
```

Linux 运行 [packaging/linux-deb.sh](../packaging/linux-deb.sh) 构建 DEB，最低 glibc 版本取决于构建环境及内置 Kanata。Windows 完成 Release 构建后用 Inno Setup 6 编译 [packaging/windows.iss](../packaging/windows.iss)。[GitHub Actions 工作流](../.github/workflows/package.yml) 在主分支、拉取请求和手动运行时检查敏感信息、格式、Kanata 摘要、Clippy、测试及两端安装结果。普通构建只有读取权限。

发布默认只递增最小版本号（patch，例如 `0.2.3` → `0.2.4`），除非明确要求升级次版本或主版本。同步修改 `Cargo.toml`、`Cargo.lock` 与 `packaging/windows.iss` 版本，然后推送与版本一致的 `vX.Y.Z` 标签。三个平台构建和检查都完成后，独立发布作业通过 GitHub 的 `release` 环境签署清单，核对公钥并发布安装包和校验文件。macOS 预览包列在 SHA256SUMS 中，暂不加入 Windows / Linux 自动更新清单。环境密钥 `TAPFOLD_RELEASE_KEY` 只用于此作业。不要直接覆盖密钥，轮换前需要先向旧客户端分发可信的新公钥。

Rust 依赖的许可和声明见 [THIRD-PARTY-NOTICES.txt](../THIRD-PARTY-NOTICES.txt)。

Windows 和 Linux 上，Kanata 作为独立进程运行，使用未经修改的发行二进制文件。见[版本与校验值](../vendor/kanata/manifest.json)、[LGPLv3](../vendor/kanata/LICENSE)、[GPLv3](../vendor/kanata/GPL-3) 和[对应源码](https://github.com/jtroo/kanata/tree/v1.11.0)。

## 静态介绍页

不依赖前端框架或第三方 CDN，资源随页面部署。

```sh
node site/build.mjs
python3 -m http.server 4173 --directory target/site
```

打开 `http://localhost:4173`。页面源码在 `site/`，构建结果在 `target/site/`。主仓库工作流检查静态页。网站与安装包独立更新。

[官网](https://tapfold-key.pages.dev/) 使用 Cloudflare Pages 的 `tapfold-key` 项目。Linux 使用系统钥匙串时需安装 `libsecret-tools`。登录有权限的 GitHub CLI 和 Wrangler 后，运行 `site/deploy.sh`，脚本会构建静态页，推送到 [tapfold-pages](https://github.com/xx299x/tapfold-pages) 的 main 分支，再通过 Wrangler 上传同一份文件。GitHub Pages 保留为[镜像](https://xx299x.github.io/tapfold-pages/)。

如需让网站仓库每次推送自动发布到 Cloudflare，先在该仓库的 Actions Secrets 配置有 Pages 编辑权限的 `CLOUDFLARE_API_TOKEN`，再配置 Actions 变量 `CLOUDFLARE_ACCOUNT_ID`。设置后由网站仓库的工作流上传，脚本会跳过本机上传。不要把本机 OAuth 登录信息提交到仓库。
