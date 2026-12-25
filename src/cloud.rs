use crate::catalog::Catalog;
use crate::profile::{OS, Profile, State};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::time::Duration;

pub fn filename() -> String {
    format!("tapfold-{OS}.json")
}

pub fn apps_filename() -> String {
    format!("tapfold-{OS}-apps.json")
}

#[derive(Clone)]
pub struct Source {
    pub profile: Option<Profile>,
    pub apps: Option<Catalog>,
    pub copying: bool,
}
impl Source {
    pub fn apply(self, state: &mut State, id: String, profile: Profile) {
        state.replace_with_apps(profile, false, self.apps.as_ref());
        if !self.copying || state.gist != id {
            state.synced_apps = self.apps;
        }
        state.gist = id;
        state.synced = self.profile;
    }
}
impl State {
    pub fn uploaded(&mut self, id: String, profile: Profile, apps: Option<Catalog>) {
        if id != self.gist || apps.is_some() {
            self.synced_apps = apps;
        }
        self.gist = id;
        self.synced = Some(profile);
    }
}

pub enum Job {
    Upload(bool),
    Create(bool),
    Download,
    CopyKeys(&'static str),
    Forget,
}
pub enum Reply {
    Uploaded(String, Profile, Option<Catalog>),
    Downloaded(String, Profile, Box<Source>),
    Forgotten,
}

fn validate_id(id: &str) -> Result<()> {
    ensure!(
        (5..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_hexdigit()),
        "请填写 Gist ID（链接最后一段十六进制字符）"
    );
    Ok(())
}

pub fn run(
    job: Job,
    state: State,
    id: String,
    token: String,
    remember: bool,
) -> Result<(Reply, bool)> {
    let entry = || keyring::Entry::new("Tapfold", "github-gist");
    if matches!(job, Job::Forget) {
        match entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => return Ok((Reply::Forgotten, false)),
            Err(_) => bail!("无法删除凭据，请检查系统钥匙串"),
        }
    }
    let saved;
    let token = if token.trim().is_empty() {
        saved = entry()?
            .get_password()
            .map_err(|_| anyhow::anyhow!("请先输入 GitHub 令牌，或解锁系统钥匙串"))?;
        saved.trim()
    } else {
        token.trim()
    };
    ensure!(
        !token.is_empty() && token.bytes().all(|c| c.is_ascii_graphic()),
        "令牌格式错误"
    );
    let api = Api::new("https://api.github.com/gists", token);
    let reply = api.sync(job, &state, id.trim())?;
    if remember && entry().and_then(|e| e.set_password(token)).is_err() {
        // Report a credential storage failure independently of a completed cloud write.
        return Ok((reply, true));
    }
    Ok((reply, false))
}

pub(crate) fn http_agent(redirects: u32, timeout: Duration) -> ureq::Agent {
    #[cfg(target_os = "linux")]
    #[allow(deprecated)] // rustls 0.23 still supports ring as a TLS provider.
    let _ = rustls::crypto::ring::default_provider().install_default();
    let builder = ureq::Agent::config_builder();
    #[cfg(any(windows, target_os = "macos"))]
    let builder = builder.tls_config(
        ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::NativeTls)
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build(),
    );
    builder
        .timeout_global(Some(timeout))
        .max_redirects(redirects)
        .https_only(redirects > 0)
        .http_status_as_error(false)
        .user_agent("Tapfold/0.1")
        .build()
        .into()
}

struct Api<'a> {
    url: &'a str,
    token: &'a str,
    agent: ureq::Agent,
}
impl<'a> Api<'a> {
    fn new(url: &'a str, token: &'a str) -> Self {
        let agent = http_agent(0, Duration::from_secs(20));
        Self { url, token, agent }
    }

    // Enumerate only the signed-in user's Gists. Never follow Link URLs with
    // a credential, and never create a second Gist after a partial lookup.
    fn discover(&self) -> Result<Option<String>> {
        let mut found = std::collections::BTreeSet::new();
        for page in 1..=100 {
            let list = self.request(&format!("?per_page=100&page={page}"), None)?;
            let list = list.as_array().context("无法读取账号的 Gist 列表")?;
            for gist in list {
                if gist["public"] != false {
                    continue;
                }
                let files = gist["files"].as_object().context("Gist 列表缺少文件信息")?;
                if [
                    "tapfold-linux.json",
                    "tapfold-windows.json",
                    "tapfold-macos.json",
                ]
                .iter()
                .any(|n| files.contains_key(*n))
                {
                    let id = gist["id"].as_str().context("Gist 缺少 ID")?;
                    validate_id(id)?;
                    found.insert(id.to_owned());
                }
            }
            if list.len() < 100 {
                ensure!(
                    found.len() <= 1,
                    "账号有多份 Tapfold 配置，请在连接设置中指定要共用的 Gist ID（{}）",
                    found.into_iter().collect::<Vec<_>>().join("、")
                );
                return Ok(found.into_iter().next());
            }
        }
        bail!("Gist 太多，查找未完成。请手动指定 ID")
    }

    fn request(&self, id: &str, body: Option<Value>) -> Result<Value> {
        let url = if id.is_empty() {
            self.url.to_owned()
        } else if id.starts_with('?') {
            format!("{}{id}", self.url)
        } else {
            format!("{}/{id}", self.url)
        };
        let auth = format!("Bearer {}", self.token);
        let result = match body {
            None => self.agent.get(&url).header("Authorization", &auth).call(),
            Some(value) if id.is_empty() => self
                .agent
                .post(&url)
                .header("Authorization", &auth)
                .send_json(value),
            Some(value) => self
                .agent
                .patch(&url)
                .header("Authorization", &auth)
                .send_json(value),
        };
        let mut response = result
            .map_err(|_| anyhow::anyhow!("无法连接 GitHub，请检查网络或代理后确认远端状态"))?;
        match response.status().as_u16() {
            200 | 201 => {}
            401 | 403 => bail!("GitHub 拒绝访问，请检查令牌、Gists 权限或请求限额"),
            404 => bail!("找不到 Gist，请检查 ID 和访问权限"),
            409 | 412 => bail!("云端刚刚发生变化，请先下载核对"),
            n => bail!("GitHub 请求失败（HTTP {n}）"),
        }
        let doc: Value = response
            .body_mut()
            .with_config()
            .limit(2_000_000)
            .read_json()
            .context("无法读取 Gist 响应")?;
        if id.starts_with('?') {
            return Ok(doc);
        }
        ensure!(doc["public"] == false, "只支持非公开 Gist，请确认分享设置");
        ensure!(doc["files"].is_object(), "Gist 文件列表缺失");
        Ok(doc)
    }

    fn sync(&self, job: Job, state: &State, id: &str) -> Result<Reply> {
        let discovered;
        let id = if id.is_empty() && !matches!(job, Job::Create(_)) {
            discovered = self.discover()?;
            discovered.as_deref().unwrap_or_default()
        } else {
            id
        };
        let name = filename();
        let apps_name = apps_filename();
        let apps =
            matches!(job, Job::Upload(true) | Job::Create(true)).then(|| Catalog::export(state));
        if let Some(a) = &apps {
            a.validate()?;
        }
        let mut checked_files = None;
        let is_new = id.is_empty();
        if !is_new {
            validate_id(id)?;
            let doc = self.request(id, None)?;
            ensure!(doc["id"] == id, "返回的 Gist ID 不匹配");

            let file = &doc["files"][&name];
            let read_apps = || -> Result<Option<Catalog>> {
                let f = &doc["files"][&apps_name];
                if f.is_null() {
                    return Ok(None);
                }
                ensure!(f["truncated"] != true, "收藏清单过大，已拒绝读取");
                let apps: Catalog =
                    serde_json::from_str(f["content"].as_str().context("收藏清单缺失")?)
                        .context("收藏清单格式错误")?;
                apps.validate()?;
                Ok(Some(apps))
            };
            if matches!(job, Job::Download | Job::CopyKeys(_)) {
                let read = |file: &Value| -> Result<Profile> {
                    ensure!(file["truncated"] != true, "云端配置过大，已拒绝读取");
                    Ok(serde_json::from_str(
                        file["content"].as_str().context("云端文件缺失")?,
                    )?)
                };
                if let Job::CopyKeys(from) = job {
                    let other = format!("tapfold-{from}.json");
                    let sibling = &doc["files"][&other];
                    ensure!(
                        !sibling.is_null(),
                        "没有找到 {other}，请先在来源系统上传方案"
                    );
                    let copy = read(sibling)?.copy_keyboard(state, from)?;
                    // Reading a sibling file never acknowledges unseen changes in
                    // the destination file. A subsequent upload still checks it.
                    let baseline = if file.is_null() {
                        None
                    } else if id == state.gist && state.synced.is_some() {
                        state.synced.clone()
                    } else {
                        let current = read(file)?;
                        current.validate()?;
                        (current == state.profile).then_some(current)
                    };
                    return Ok(Reply::Downloaded(
                        id.into(),
                        copy,
                        Box::new(Source {
                            profile: baseline,
                            apps: None,
                            copying: true,
                        }),
                    ));
                }
                ensure!(
                    !file.is_null(),
                    "没有本系统方案。可选择从另一个系统复制键位"
                );
                let profile = read(file)?;
                profile.validate()?;
                return Ok(Reply::Downloaded(
                    id.into(),
                    profile.clone(),
                    Box::new(Source {
                        profile: Some(profile),
                        apps: read_apps()?,
                        copying: false,
                    }),
                ));
            }
            checked_files = Some(doc["files"].clone());
            let mut same_apps = true;
            if apps.is_some() {
                let remote_apps = read_apps()?;
                same_apps = apps == remote_apps;
                ensure!(
                    same_apps
                        || (remote_apps.is_none() && id != state.gist)
                        || (state.gist == id && state.synced_apps == remote_apps),
                    "云端收藏已变化，请先下载核对应用和路径"
                );
            }
            if !file.is_null() {
                ensure!(file["truncated"] != true, "云端配置过大，已拒绝读取");
                let remote: Profile =
                    serde_json::from_str(file["content"].as_str().context("云端文件缺失")?)
                        .context("云端配置格式错误")?;
                remote.validate()?;
                if remote == state.profile && same_apps {
                    return Ok(Reply::Uploaded(id.into(), remote, apps));
                }
                ensure!(
                    remote == state.profile
                        || (id == state.gist && state.synced.as_ref() == Some(&remote)),
                    "云端有不同的配置，已停止上传。请先下载核对，检查差异后再决定是否替换本机方案"
                );
            } else {
                ensure!(
                    state.gist != id || state.synced.is_none(),
                    "远端文件已被删除，请检查 Gist 或另建一份"
                );
            }
        }
        ensure!(
            matches!(job, Job::Upload(_) | Job::Create(_)),
            "账号中没有 {name}，请先在使用此系统的电脑上上传方案"
        );
        state.profile.validate()?;
        let text = serde_json::to_string_pretty(&state.profile)?;
        let mut body = json!({"files":{(name.clone()):{"content":text}}});
        if let Some(apps) = &apps {
            body["files"][&apps_name] = json!({"content":serde_json::to_string_pretty(apps)?});
        }
        if is_new {
            body["public"] = json!(false);
            body["description"] = json!("Tapfold profiles");
        }
        // GitHub rejects conditional PATCH on Gists. Check the affected files
        // again immediately before writing and only patch those files.
        if let Some(checked) = checked_files {
            let current = self.request(id, None)?;
            ensure!(
                current["id"] == id
                    && current["files"][&name] == checked[&name]
                    && (apps.is_none() || current["files"][&apps_name] == checked[&apps_name]),
                "云端刚刚发生变化，请先下载核对"
            );
        }
        let doc = self.request(id, Some(body))?;
        let saved = doc["id"].as_str().context("GitHub 未返回 Gist ID")?;
        validate_id(saved)?;
        ensure!(is_new || saved == id, "同步结果的 Gist ID 不匹配");
        ensure!(
            doc["files"][&name]["content"] == text,
            "GitHub 返回的配置内容有差异，请重新下载确认"
        );
        if let Some(a) = &apps {
            ensure!(
                doc["files"][&apps_name]["content"] == serde_json::to_string_pretty(a)?,
                "上传后收藏清单有差异，请重新下载核对"
            );
        }
        Ok(Reply::Uploaded(
            saved.to_owned(),
            state.profile.clone(),
            apps,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        thread,
    };
    const ID: &str = "abcdef123456";

    fn doc(profile: &Profile) -> Value {
        json!({"public":false,"id":ID,"files":{(filename()):{"content":serde_json::to_string_pretty(profile).unwrap()}}})
    }

    // A loopback transport exercises real HTTP serialization without contacting GitHub.
    fn server(replies: Vec<Value>) -> (String, thread::JoinHandle<Vec<(String, Value)>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/gists", listener.local_addr().unwrap());
        let task = thread::spawn(move || {
            let mut seen = vec![];
            for reply in replies {
                let (mut client, _) = listener.accept().unwrap();
                client
                    .set_read_timeout(Some(Duration::from_secs(4)))
                    .unwrap();
                let mut input = BufReader::new(&client);
                let mut headers = String::new();
                while !headers.ends_with("\r\n\r\n") {
                    assert!(input.read_line(&mut headers).unwrap() > 0);
                }
                let headers = headers.to_ascii_lowercase();
                assert!(headers.contains("authorization: bearer mock"));
                let length = headers
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length: "))
                    .unwrap_or("0")
                    .parse()
                    .unwrap();
                let mut bytes = vec![0; length];
                input.read_exact(&mut bytes).unwrap();
                seen.push((
                    headers,
                    serde_json::from_slice(&bytes).unwrap_or(Value::Null),
                ));
                let body = reply.to_string();
                write!(client,"HTTP/1.1 200 OK\r\nETag: \"rev1\"\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap();
            }
            seen
        });
        (url, task)
    }

    #[test]
    fn create_and_download_only_the_portable_profile() -> Result<()> {
        let state = State {
            device: "SECRET-DEVICE".into(),
            ..State::default()
        };
        let (url, t) = server(vec![json!([]), doc(&state.profile), doc(&state.profile)]);
        let api = Api::new(&url, "mock");
        assert!(
            matches!(api.sync(Job::Upload(false),&state,"")?,Reply::Uploaded(id,_,_) if id==ID)
        );
        assert!(
            matches!(api.sync(Job::Download,&state,ID)?,Reply::Downloaded(_,p,_) if p==state.profile)
        );
        let seen = t.join().unwrap();
        assert!(seen[0].0.starts_with("get /gists?per_page=100&page=1 "));
        let seen = &seen[1..];
        assert!(seen[0].0.starts_with("post /gists "));
        assert_eq!(seen[0].1["public"], false);
        assert!(!seen[0].1.to_string().contains("SECRET-DEVICE"));
        assert!(!seen[0].1.to_string().contains("mock"));
        assert!(seen[1].0.starts_with("get /gists/"));
        Ok(())
    }

    #[test]
    fn another_computer_discovers_the_account_and_preserves_other_platforms() -> Result<()> {
        let state = State::default();
        let other = if OS == "linux" {
            "tapfold-windows.json"
        } else {
            "tapfold-linux.json"
        };
        let foreign = json!({"public":false,"id":ID,"files":{(other):{"content":"other system"}}});
        let (url, t) = server(vec![
            json!([foreign]),
            foreign.clone(),
            foreign,
            doc(&state.profile),
            json!([doc(&state.profile)]),
            doc(&state.profile),
        ]);
        let api = Api::new(&url, "mock");
        api.sync(Job::Upload(false), &state, "")?;
        assert!(matches!(api.sync(Job::Download,&state,"")?,Reply::Downloaded(id,_,_) if id==ID));
        let requests = t.join().unwrap();
        assert!(requests[3].0.starts_with("patch /gists/"));
        assert!(requests[3].1["files"][other].is_null());
        assert!(!requests.iter().any(|r| r.0.starts_with("post ")));
        Ok(())
    }

    #[test]
    fn normal_download_never_merges_the_other_application_catalog() -> Result<()> {
        let other = if OS == "linux" {
            "tapfold-windows.json"
        } else {
            "tapfold-linux.json"
        };
        let favorite_id = "b".repeat(32);
        let sibling = json!({"windows":{(favorite_id.as_str()):"Notes","aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa":""},"space":{"a":"del"},"command":"private"});
        let mut data = doc(&State::default().profile);
        data["files"][other] = json!({"content":sibling.to_string()});
        let (url, worker) = server(vec![data]);
        let Reply::Downloaded(_, profile, baseline) =
            Api::new(&url, "mock").sync(Job::Download, &State::default(), ID)?
        else {
            panic!()
        };
        assert!(profile.windows.is_empty());
        assert_eq!(profile.space, State::default().profile.space);
        assert!(baseline.profile.unwrap().windows.is_empty());
        assert!(!serde_json::to_string(&profile)?.contains("private"));
        worker.join().unwrap();
        Ok(())
    }
    #[test]
    fn paginated_ambiguous_accounts_do_not_write() {
        let mut second = doc(&State::default().profile);
        second["id"] = json!("deadbeef");
        let page = vec![doc(&State::default().profile); 100];
        let (url, t) = server(vec![json!(page), json!([second])]);
        assert!(
            Api::new(&url, "mock")
                .sync(Job::Upload(false), &State::default(), "")
                .is_err()
        );
        assert!(t.join().unwrap()[1].0.contains("page=2 "));
    }

    #[test]
    fn patch_changes_one_file_and_checks_revision() -> Result<()> {
        let old = Profile::preset(false);
        let state = State {
            gist: ID.to_owned(),
            synced: Some(old.clone()),
            ..State::default()
        };
        let (url, t) = server(vec![doc(&old), doc(&old), doc(&state.profile)]);
        Api::new(&url, "mock").sync(Job::Upload(false), &state, ID)?;
        let seen = t.join().unwrap();
        assert!(seen[1].0.starts_with("get /gists/"));
        assert!(seen[2].0.starts_with("patch /gists/"));
        assert!(!seen[2].0.contains("if-match:"));
        assert_eq!(seen[2].1["files"].as_object().unwrap().len(), 1);
        assert!(seen[2].1["files"][filename()].is_object());
        Ok(())
    }

    #[test]
    fn reject_conflicts_public_gists_and_unsafe_actions() {
        let old = Profile::preset(false);
        let mut public = doc(&old);
        public["public"] = json!(true);
        let mut unsafe_p = old.clone();
        unsafe_p.set(1, "s", "(cmd bad)");
        let (url, t) = server(vec![doc(&old), public, doc(&unsafe_p)]);
        let api = Api::new(&url, "mock");
        let state = State::default();
        assert!(api.sync(Job::Upload(false), &state, ID).is_err());
        assert!(api.sync(Job::Download, &state, ID).is_err());
        assert!(api.sync(Job::Download, &state, ID).is_err());
        assert!(
            t.join()
                .unwrap()
                .iter()
                .all(|(headers, _)| headers.starts_with("get "))
        );
    }

    #[test]
    fn favorites_without_keys_round_trip_and_only_share_application_data() -> Result<()> {
        let mut state = State::default();
        let key = "b".repeat(32);
        let desktop = if cfg!(windows) {
            std::env::current_exe()?
                .display()
                .to_string()
                .trim_start_matches(r"\\?\")
                .to_owned()
        } else {
            String::new()
        };
        let desktop = if cfg!(target_os = "macos") {
            "/System/Applications/Notes.app".into()
        } else {
            desktop
        };
        let class = if cfg!(target_os = "linux") {
            "Example"
        } else {
            ""
        }
        .to_owned();
        state.profile.windows.insert(key.clone(), String::new());
        state.favorites.insert(
            key.clone(),
            crate::windows::Favorite {
                name: "Notes".into(),
                target: crate::applications::Target {
                    desktop,
                    class,
                    title: "PRIVATE-TITLE".into(),
                    command: "PRIVATE-COMMAND".into(),
                    ..Default::default()
                },
            },
        );
        let old = doc(&state.profile);
        let apps = Catalog::export(&state);
        let mut data = old.clone();
        data["files"][apps_filename()] = json!({"content":serde_json::to_string_pretty(&apps)?});
        let (url, t) = server(vec![old.clone(), old, data.clone(), data.clone(), data]);
        let api = Api::new(&url, "mock");
        api.sync(Job::Upload(true), &state, ID)?;
        let mut fresh = State::default();
        let Reply::Downloaded(id, p, source) = api.sync(Job::Download, &fresh, ID)? else {
            panic!()
        };
        source.apply(&mut fresh, id, p);
        assert!(fresh.matches_sync());
        assert_eq!(fresh.favorite_name(&key), "Notes");
        assert_eq!(
            fresh.favorites[&key].target.desktop,
            state.favorites[&key].target.desktop
        );
        assert!(fresh.favorites[&key].target.command.is_empty());
        assert!(fresh.favorites[&key].target.title.is_empty());
        state.rename_favorite(&key, "Unseen edit", false)?;
        assert!(api.sync(Job::Upload(true), &state, ID).is_err());
        let seen = t.join().unwrap();
        assert!(!seen[2].1.to_string().contains("PRIVATE"));
        assert_eq!(seen[2].1["files"].as_object().unwrap().len(), 2);
        assert!(seen[4].0.starts_with("get "));
        Ok(())
    }

    #[test]
    fn invalid_catalog_and_last_minute_edits_do_not_write() -> Result<()> {
        let state = State::default();
        let mut data = doc(&state.profile);
        let mut apps = json!(Catalog::export(&state));
        apps["platform"] = json!(crate::profile::OTHER_OS);
        data["files"][apps_filename()] = json!({"content":apps.to_string()});
        let mut injected = data.clone();
        apps["platform"] = json!(OS);
        apps["entries"]["a".repeat(32)] = json!({"name":"Notes","desktop":"Notes.desktop","class":"","mode":"focus","command":"ignored"});
        injected["files"][apps_filename()] = json!({"content":apps.to_string()});
        let (url, t) = server(vec![
            data,
            injected,
            doc(&state.profile),
            doc(&Profile::preset(false)),
        ]);
        let api = Api::new(&url, "mock");
        assert!(api.sync(Job::Download, &state, ID).is_err());
        assert!(api.sync(Job::Download, &state, ID).is_err());
        assert!(api.sync(Job::Upload(true), &state, ID).is_err());
        assert!(t.join().unwrap().iter().all(|r| r.0.starts_with("get ")));
        Ok(())
    }

    #[test]
    fn copying_checks_the_selected_platform_before_replacing_anything() -> Result<()> {
        let local = State::default();
        for (from, _) in crate::profile::sources() {
            let mut data = doc(&local.profile);
            let file = format!("tapfold-{from}.json");
            let mut foreign = json!(Profile::preset(false));
            foreign["platform"] = json!(from);
            data["files"][&file] = json!({"content":foreign.to_string()});
            let mut mismatch = data.clone();
            mismatch["files"][&file] = json!({"content":json!(local.profile).to_string()});
            let (url, task) = server(vec![mismatch, data]);
            let api = Api::new(&url, "mock");
            assert!(api.sync(Job::CopyKeys(from), &local, ID).is_err());
            let Reply::Downloaded(_, p, baseline) = api.sync(Job::CopyKeys(from), &local, ID)?
            else {
                panic!()
            };
            assert!(baseline.copying);
            assert_eq!(p, Profile::preset(false));
            assert!(task.join().unwrap().iter().all(|r| r.0.starts_with("get ")));
        }
        Ok(())
    }

    #[test]
    fn cross_system_copy_rekeys_app_slots_and_keeps_local_devices() -> Result<()> {
        let mut local = State::default();
        let key = "a".repeat(32);
        let action = format!("window:{key}");
        local.profile.windows.insert(key.clone(), "Local".into());
        local.bind(0, "2", &action, None);
        local.bind(0, "3", "", Some("private command"));
        let mut foreign = Profile::preset(false);
        foreign.windows.insert(key.clone(), "Other".into());
        foreign.windows.insert("b".repeat(32), "Unbound".into());
        foreign.controls.speed += 1;
        foreign.set(0, "1", &action);
        foreign.set(0, "4", &action);
        foreign.set(0, "2", "ret");
        foreign.set(0, "3", "del");
        foreign.set(0, "5", "shortcut:Ctrl+P");
        let mut foreign = json!(foreign);
        foreign["platform"] = json!(crate::profile::OTHER_OS);
        let mut data = doc(&Profile::preset(false));
        data["files"][format!("tapfold-{}.json", crate::profile::OTHER_OS)] =
            json!({"content":serde_json::to_string(&foreign)?});
        let (url, t) = server(vec![data]);
        let Reply::Downloaded(id, p, source) =
            Api::new(&url, "mock").sync(Job::CopyKeys(crate::profile::OTHER_OS), &local, ID)?
        else {
            panic!()
        };
        assert!(source.profile.is_none());
        assert!(source.apps.is_none());
        assert!(p.controls == local.profile.controls);
        assert_eq!(p.get(0, "1"), p.get(0, "4"));
        assert_ne!(p.get(0, "1"), action);
        assert_eq!(p.get(0, "2"), action);
        assert_eq!(p.get(0, "3"), "local");
        assert_eq!(p.get(0, "5"), "shortcut:Ctrl+P");
        assert_eq!(p.windows.len(), 2);
        assert_eq!(p.windows[&key], "Local");
        assert!(!serde_json::to_string(&p)?.contains("Other"));
        source.apply(&mut local, id, p);
        assert_eq!(local.commands.len(), 1);
        assert!(
            local.link_pending(
                0,
                "1",
                &crate::applications::Target {
                    desktop: if cfg!(windows) {
                        r"C:\Test.exe"
                    } else if cfg!(target_os = "macos") {
                        "/Applications/Test.app"
                    } else {
                        "Test.desktop"
                    }
                    .into(),
                    ..Default::default()
                }
            )
        );
        assert_eq!(local.action_name(local.profile.get(0, "4")), "Test");
        local.validate()?;
        t.join().unwrap();
        Ok(())
    }
}
