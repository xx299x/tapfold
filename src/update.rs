//! Public, signed updates. This client never receives Gist credentials or user data.
use anyhow::{Context, Result, ensure};
use ring::{digest, signature};
use semver::Version;
use serde::Deserialize;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::Duration,
};

#[cfg(not(target_os = "macos"))]
use std::process::Command;
#[cfg(target_os = "macos")]
const INSTALLER: &str = "Tapfold-macOS-universal.zip";
const RELEASES: &str = "https://github.com/xx299x/tapfold/releases";
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
const PUBLIC_KEY: &str = include_str!("../assets/release.pub");
const LIMIT: u64 = 96 * 1024 * 1024;
#[cfg(target_os = "linux")]
const INSTALLER: &str = "Tapfold-linux-amd64.deb";
#[cfg(windows)]
const INSTALLER: &str = "Tapfold-windows-x64-setup.exe";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: String,
    linux: String,
    windows: String,
}

#[derive(Clone, Debug)]
pub struct Release {
    pub version: Version,
    hash: [u8; 32],
}

fn decode(s: &str) -> Result<[u8; 32]> {
    ensure!(s.len() == 64 && s.is_ascii(), "摘要格式错误");
    let mut bytes = [0; 32];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&s[index * 2..index * 2 + 2], 16)?;
    }
    Ok(bytes)
}

fn verify(data: &[u8], sig: &[u8], public_key: &[u8]) -> Result<Release> {
    signature::UnparsedPublicKey::new(&signature::ED25519, public_key)
        .verify(data, sig)
        .map_err(|_| anyhow::anyhow!("更新清单签名无效，已停止更新"))?;
    let manifest: Manifest = serde_json::from_slice(data)?;
    let version = Version::parse(&manifest.version)?;
    ensure!(
        version.pre.is_empty() && version.build.is_empty(),
        "仅接受正式版本"
    );
    let linux = decode(&manifest.linux)?;
    let windows = decode(&manifest.windows)?;
    Ok(Release {
        version,
        hash: if cfg!(windows) { windows } else { linux },
    })
}

fn get(file: &str, limit: u64) -> Result<Vec<u8>> {
    let agent = crate::cloud::http_agent(6, Duration::from_secs(120));
    let mut response = agent
        .get(format!("{RELEASES}/{file}"))
        .call()
        .context("无法连接 GitHub Releases")?;
    ensure!(
        response.status().as_u16() == 200,
        "下载失败，HTTP {}",
        response.status()
    );
    Ok(response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()?)
}

pub fn check() -> Result<Release> {
    ensure!(
        !cfg!(target_os = "macos"),
        "macOS 预览版请从 GitHub 手动更新"
    );
    let manifest = get("latest/download/tapfold-update.json", 4096)?;
    let sig = get("latest/download/tapfold-update.sig", 64)?;
    verify(&manifest, &sig, &decode(PUBLIC_KEY.trim())?)
}

impl Release {
    pub fn available(&self) -> bool {
        self.version > Version::parse(CURRENT).expect("Cargo version")
    }

    fn validate(&self, bytes: &[u8]) -> Result<()> {
        ensure!(self.available(), "当前版本无需更新");
        ensure!(
            !bytes.is_empty() && digest::digest(&digest::SHA256, bytes).as_ref() == self.hash,
            "安装包校验失败，已停止更新"
        );
        Ok(())
    }

    fn validate_file(&self, path: &Path) -> Result<()> {
        let meta = fs::symlink_metadata(path)?;
        ensure!(meta.is_file() && meta.len() <= LIMIT, "安装包无效");
        self.validate(&fs::read(path)?)
    }

    pub fn download(&self) -> Result<PathBuf> {
        ensure!(self.available(), "当前版本无需更新");
        let dir = dirs::cache_dir()
            .context("找不到缓存目录")?
            .join("tapfold")
            .join("updates");
        fs::create_dir_all(&dir)?;
        let dest = dir.join(format!("{}-{INSTALLER}", self.version));
        if self.validate_file(&dest).is_ok() {
            return Ok(dest);
        }
        let bytes = get(&format!("download/v{}/{INSTALLER}", self.version), LIMIT)?;
        self.validate(&bytes)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        file.write_all(&bytes)?;
        file.as_file().sync_all()?;
        file.persist(&dest)?;
        Ok(dest)
    }

    pub fn install(&self, path: &Path) -> Result<()> {
        ensure!(!cfg!(target_os = "macos"), "macOS 暂不支持自动安装");
        self.validate_file(path)?;
        #[cfg(target_os = "linux")]
        {
            let status = Command::new("/usr/bin/pkexec")
                .args(["/usr/bin/dpkg", "--install"])
                .arg(path)
                .env_remove("TAPFOLD_GIST_TOKEN")
                .env_remove("TAPFOLD_RESTART")
                .stdout(std::process::Stdio::null())
                .status()?;
            ensure!(status.success(), "已取消安装或系统包管理器返回错误");
        }
        #[cfg(windows)]
        {
            Command::new(path)
                .env_remove("TAPFOLD_GIST_TOKEN")
                .env_remove("TAPFOLD_RESTART")
                .arg("/NORESTART")
                .spawn()?;
        }
        Ok(())
    }
}

pub fn cli(op: &str) -> Result<serde_json::Value> {
    let release = check()?;
    let mut result = serde_json::json!({"current":CURRENT,"latest":release.version.to_string(),
        "available":release.available(),"signature_verified":true,"installer":INSTALLER});
    if release.available() && op != "check" {
        let path = release.download()?;
        result["download"] = serde_json::json!(path);
        if op == "install" {
            release.install(&path)?;
            result["installer_started"] = true.into();
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use signature::KeyPair;

    #[test]
    fn signed_manifest_binds_version_platform_and_payload() -> Result<()> {
        let key = signature::Ed25519KeyPair::from_seed_unchecked(&[42; 32]).unwrap();
        let manifest = serde_json::json!({"version":"99.0.0",
            "linux":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            "windows":"2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"});
        let raw = serde_json::to_vec(&manifest)?;
        let sig = key.sign(&raw);
        let public = key.public_key().as_ref();
        assert!(verify(&raw, sig.as_ref(), &decode(PUBLIC_KEY.trim())?).is_err());
        assert!(verify(b"{}", sig.as_ref(), public).is_err());
        let mut release = verify(&raw, sig.as_ref(), public)?;
        let payload: &[u8] = if cfg!(windows) { b"hello" } else { b"abc" };
        release.validate(payload)?;
        assert!(release.validate(b"other").is_err());
        release.version = Version::parse(CURRENT)?;
        assert!(release.validate(payload).is_err());
        release.version = Version::parse("0.0.1")?;
        assert!(!release.available());
        Ok(())
    }
}
