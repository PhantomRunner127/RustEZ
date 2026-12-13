use std::io::Read;
use std::path::{Path, PathBuf};

pub const REPO: &str = "PhantomRunner127/RustEZ";
pub const UPDATER_EXE: &str = "RustEZ-Updater.exe";

pub fn current() -> semver::Version {
    semver::Version::parse(env!("CARGO_PKG_VERSION")).expect("the crate version is valid")
}

pub fn repo_url() -> String {
    format!("https://github.com/{REPO}")
}

#[derive(Clone, Debug)]
pub struct Release {
    pub tag: String,
    pub version: semver::Version,
    pub name: String,
    pub notes: String,
    pub page: String,
    pub zip: Option<Asset>,
}

#[derive(Clone, Debug)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
    pub sha256: Option<String>,
}

fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(std::time::Duration::from_secs(600)))
        .user_agent(format!("RustEZ/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

pub fn parse_version(tag: &str) -> Option<semver::Version> {
    let t = tag.trim().trim_start_matches(['v', 'V']);
    semver::Version::parse(t).ok()
}

pub fn parse_releases(json: &str) -> Result<Vec<Release>, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| format!("GitHub sent something unexpected: {e}"))?;
    let list = v.as_array().ok_or("GitHub sent something unexpected (not a list of releases)")?;
    let mut out = Vec::new();
    for r in list {
        if r["draft"].as_bool().unwrap_or(false) {
            continue;
        }
        let tag = r["tag_name"].as_str().unwrap_or_default().to_string();
        let Some(version) = parse_version(&tag) else { continue };
        let zip = r["assets"].as_array().and_then(|assets| {
            assets.iter().find(|a| a["name"].as_str().is_some_and(|n| n.to_lowercase().ends_with(".zip"))).map(|a| Asset {
                name: a["name"].as_str().unwrap_or_default().to_string(),
                url: a["browser_download_url"].as_str().unwrap_or_default().to_string(),
                size: a["size"].as_u64().unwrap_or(0),
                sha256: a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).map(|d| d.to_lowercase()),
            })
        });
        out.push(Release {
            name: r["name"].as_str().filter(|n| !n.trim().is_empty()).unwrap_or(&tag).to_string(),
            notes: r["body"].as_str().unwrap_or_default().trim().to_string(),
            page: r["html_url"].as_str().unwrap_or_default().to_string(),
            tag,
            version,
            zip,
        });
    }
    out.sort_by(|a, b| b.version.cmp(&a.version));
    Ok(out)
}

pub fn newest_release() -> Result<Option<Release>, String> {
    let url = format!("https://api.github.com/repos/{REPO}/releases?per_page=30");
    let mut resp = agent()
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("Couldn't reach GitHub: {e}"))?;
    let body = resp.body_mut().read_to_string().map_err(|e| format!("Couldn't read GitHub's answer: {e}"))?;
    Ok(parse_releases(&body)?.into_iter().next())
}

pub fn newer_release() -> Result<Option<Release>, String> {
    Ok(newest_release()?.filter(|r| r.version > current()))
}

pub fn download(asset: &Asset, to: &Path, mut progress: impl FnMut(u64, u64)) -> Result<(), String> {
    use sha2::Digest;
    let mut resp = agent().get(&asset.url).call().map_err(|e| format!("Couldn't download {}: {e}", asset.name))?;
    let total = resp.body().content_length().unwrap_or(asset.size);
    let mut reader = resp.body_mut().with_config().limit(4 * 1024 * 1024 * 1024).reader();
    let mut file = std::fs::File::create(to).map_err(|e| format!("Couldn't save the download: {e}"))?;
    let mut hasher = sha2::Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut done = 0u64;
    loop {
        let n = reader.read(&mut buf).map_err(|e| format!("The download stopped: {e}"))?;
        if n == 0 {
            break;
        }
        std::io::Write::write_all(&mut file, &buf[..n]).map_err(|e| format!("Couldn't save the download: {e}"))?;
        hasher.update(&buf[..n]);
        done += n as u64;
        progress(done, total);
    }
    if let Some(expected) = &asset.sha256 {
        let got: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if &got != expected {
            return Err("The download is damaged (its checksum doesn't match GitHub's). Try again.".into());
        }
    }
    Ok(())
}

pub fn extract(zip_path: &Path, to: &Path) -> Result<PathBuf, String> {
    let file = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("The download isn't a valid zip: {e}"))?;
    if to.exists() {
        let _ = std::fs::remove_dir_all(to);
    }
    archive.extract(to).map_err(|e| format!("Couldn't unzip the update: {e}"))?;
    find_install_root(to).ok_or_else(|| "The update doesn't contain RustEZ.exe".to_string())
}

pub fn find_install_root(dir: &Path) -> Option<PathBuf> {
    let has_exe = |d: &Path| std::fs::read_dir(d).ok().is_some_and(|rd| rd.flatten().any(|e| is_editor_exe(&e.path())));
    if has_exe(dir) {
        return Some(dir.to_path_buf());
    }
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        if e.path().is_dir() {
            if let Some(found) = find_install_root(&e.path()) {
                return Some(found);
            }
        }
    }
    None
}

fn is_editor_exe(p: &Path) -> bool {
    p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.eq_ignore_ascii_case("RustEZ.exe"))
}

pub fn install(from: &Path, to: &Path) -> Result<usize, String> {
    let mut n = 0;
    copy_tree(from, to, &mut n)?;
    Ok(n)
}

fn copy_tree(from: &Path, to: &Path, n: &mut usize) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| format!("Couldn't create {}: {e}", to.display()))?;
    for e in std::fs::read_dir(from).map_err(|e| e.to_string())?.flatten() {
        let src = e.path();
        let dst = to.join(e.file_name());
        if src.is_dir() {
            copy_tree(&src, &dst, n)?;
        } else {
            copy_with_retry(&src, &dst)?;
            *n += 1;
        }
    }
    Ok(())
}

fn copy_with_retry(src: &Path, dst: &Path) -> Result<(), String> {
    let mut last = None;
    for _ in 0..40 {
        match std::fs::copy(src, dst) {
            Ok(_) => return Ok(()),
            Err(e) => {
                if dst.exists() {
                    let old = dst.with_extension("old");
                    let _ = std::fs::remove_file(&old);
                    if std::fs::rename(dst, &old).is_ok() && std::fs::copy(src, dst).is_ok() {
                        let _ = std::fs::remove_file(&old);
                        return Ok(());
                    }
                }
                last = Some(e);
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
        }
    }
    Err(format!("Couldn't replace {} (is RustEZ still open?): {}", dst.display(), last.map(|e| e.to_string()).unwrap_or_default()))
}

#[cfg(windows)]
pub fn wait_for_exit(pid: u32, timeout_ms: u32) {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn WaitForSingleObject(h: *mut c_void, ms: u32) -> u32;
        fn CloseHandle(h: *mut c_void) -> i32;
    }
    const SYNCHRONIZE: u32 = 0x0010_0000;
    unsafe {
        let h = OpenProcess(SYNCHRONIZE, 0, pid);
        if !h.is_null() {
            WaitForSingleObject(h, timeout_ms);
            CloseHandle(h);
        }
    }
}

#[cfg(not(windows))]
pub fn wait_for_exit(_pid: u32, timeout_ms: u32) {
    std::thread::sleep(std::time::Duration::from_millis(timeout_ms.min(2000) as u64));
}

pub fn install_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.to_path_buf();
    let dev = dir.components().any(|c| c.as_os_str().eq_ignore_ascii_case("target"));
    (!dev).then_some(dir)
}

pub fn launch_updater(release: &Release) -> Result<(), String> {
    let Some(asset) = &release.zip else { return Err("This release has no .zip to install".into()) };
    let dir = install_dir().ok_or("This copy of RustEZ runs from a build folder, so it can't update itself. Download the release instead.")?;
    let updater = dir.join(UPDATER_EXE);
    if !updater.is_file() {
        return Err(format!("{UPDATER_EXE} is missing from {}", dir.display()));
    }
    let temp = std::env::temp_dir().join(format!("RustEZ-Updater-{}.exe", std::process::id()));
    std::fs::copy(&updater, &temp).map_err(|e| format!("Couldn't start the updater: {e}"))?;
    let mut cmd = std::process::Command::new(&temp);
    cmd.arg("--url")
        .arg(&asset.url)
        .arg("--name")
        .arg(&asset.name)
        .arg("--size")
        .arg(asset.size.to_string())
        .arg("--version")
        .arg(release.version.to_string())
        .arg("--page")
        .arg(&release.page)
        .arg("--target")
        .arg(&dir)
        .arg("--wait")
        .arg(std::process::id().to_string());
    if let Some(sha) = &asset.sha256 {
        cmd.arg("--sha256").arg(sha);
    }
    cmd.spawn().map_err(|e| format!("Couldn't start the updater: {e}"))?;
    Ok(())
}

pub fn clean_old_updaters() {
    let Ok(rd) = std::fs::read_dir(std::env::temp_dir()) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with("RustEZ-Updater-") && name.ends_with(".exe") {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_newest_release_including_prereleases() {
        let json = r#"[
            {"tag_name":"0.0.0-beta","name":"Beta - 0.0.0","draft":false,"prerelease":true,"html_url":"p0","body":"first",
             "assets":[{"name":"RustEZ-0.0.0-beta.zip","browser_download_url":"u0","size":5,"digest":"sha256:ABC"}]},
            {"tag_name":"v0.0.2-beta","name":"","draft":false,"html_url":"p2","body":"","assets":[]},
            {"tag_name":"0.9.0","draft":true,"assets":[]},
            {"tag_name":"not-a-version","assets":[]}
        ]"#;
        let r = parse_releases(json).unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].version.to_string(), "0.0.2-beta");
        assert_eq!(r[0].name, "v0.0.2-beta");
        assert!(r[0].zip.is_none());
        let z = r[1].zip.as_ref().unwrap();
        assert_eq!((z.url.as_str(), z.size, z.sha256.as_deref()), ("u0", 5, Some("abc")));
    }

    #[test]
    fn version_order() {
        let v = |s: &str| parse_version(s).unwrap();
        assert!(v("0.0.1-beta") > v("0.0.0-beta"));
        assert!(v("0.0.1") > v("0.0.1-beta"));
        assert!(v("0.0.1-beta.2") > v("0.0.1-beta"));
        assert_eq!(current(), v(env!("CARGO_PKG_VERSION")));
    }

    #[test]
    fn installs_from_a_nested_folder() {
        let base = std::env::temp_dir().join(format!("rustez_update_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let src = base.join("unzipped/RustEZ");
        std::fs::create_dir_all(src.join("Textures")).unwrap();
        std::fs::write(src.join("RustEZ.exe"), b"new").unwrap();
        std::fs::write(src.join("Textures/a.png"), b"tex").unwrap();
        let dst = base.join("install");
        std::fs::create_dir_all(&dst).unwrap();
        std::fs::write(dst.join("RustEZ.exe"), b"old").unwrap();
        std::fs::write(dst.join("mine.txt"), b"keep").unwrap();
        let root = find_install_root(&base.join("unzipped")).unwrap();
        assert_eq!(install(&root, &dst).unwrap(), 2);
        assert_eq!(std::fs::read(dst.join("RustEZ.exe")).unwrap(), b"new");
        assert_eq!(std::fs::read(dst.join("Textures/a.png")).unwrap(), b"tex");
        assert_eq!(std::fs::read(dst.join("mine.txt")).unwrap(), b"keep");
        let _ = std::fs::remove_dir_all(&base);
    }
}
