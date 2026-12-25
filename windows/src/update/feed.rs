use super::{package, LOCAL};
use crate::render::wide;
use serde_json::Value;
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::Win32::Networking::WinHttp::*;

const API: &str = "https://api.github.com/repos/liukunpeng0316/Tapian/releases";
const RELEASES: &str = "https://github.com/liukunpeng0316/Tapian/releases";
const CDN: &str =
    "https://release-assets.githubusercontent.com/github-production-release-asset/1474157888/";
const LIMIT: usize = 16 * 1024 * 1024;
const INVALID: &str = "发布包来源、大小或 SHA-256 信息不完整，已拒绝更新。";

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Channel {
    Preview(u32),
    Stable,
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Version([u32; 3], Channel);

fn number(s: &str) -> Option<u32> {
    if s.len() > 1 && s.starts_with('0') || !s.bytes().all(|x| x.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

fn version(s: &str) -> Option<Version> {
    let (base, channel) = match s.split_once("-preview.") {
        Some((v, n)) => (v, Channel::Preview(number(n)?)),
        None => (s, Channel::Stable),
    };
    let mut p = base.split('.');
    let core = [number(p.next()?)?, number(p.next()?)?, number(p.next()?)?];
    p.next().is_none().then_some(Version(core, channel))
}

#[derive(Debug)]
pub(super) struct Asset {
    pub version: String,
    pub size: usize,
    pub digest: String,
    pub(super) url: String,
}

fn match_asset(r: &Value, v: &str, asset: &Value) -> Result<Asset, String> {
    let id = r["id"].as_u64().filter(|&i| i > 0).ok_or(INVALID)?;
    let aid = asset["id"].as_u64().filter(|&i| i > 0).ok_or(INVALID)?;
    let name = format!("Tapian-{v}-Windows-x64.zip");
    let url = format!("{RELEASES}/download/v{v}/{name}");
    let size = asset["size"]
        .as_u64()
        .filter(|s| (1..=LIMIT as u64).contains(s))
        .ok_or(INVALID)?;
    let digest = asset["digest"]
        .as_str()
        .and_then(|s| s.strip_prefix("sha256:"))
        .ok_or(INVALID)?;
    if r["url"] != format!("{API}/{id}")
        || r["html_url"] != format!("{RELEASES}/tag/v{v}")
        || asset["url"] != format!("{API}/assets/{aid}")
        || asset["browser_download_url"] != url
        || asset["state"] != "uploaded"
        || digest.len() != 64
        || !digest.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(INVALID.into());
    }
    Ok(Asset {
        version: v.into(),
        size: size as usize,
        digest: digest.to_ascii_lowercase(),
        url,
    })
}

fn select(data: &[u8], local: &str) -> Result<Option<Asset>, String> {
    let list: Vec<Value> =
        serde_json::from_slice(data).map_err(|_| "无法读取 GitHub 发布信息。")?;
    let installed = version(local).ok_or("当前版本号无效。")?;
    // Select the highest applicable tag first. Never fall back from a broken digest.
    let candidate = list
        .iter()
        .filter_map(|r| {
            let v = r["tag_name"].as_str()?.strip_prefix('v')?;
            let ver = version(v)?;
            let preview = ver.1 != Channel::Stable;
            if r["draft"] != false
                || r["prerelease"] != preview
                || ver <= installed
                || preview && installed.1 == Channel::Stable
            {
                return None;
            }
            let name = format!("Tapian-{v}-Windows-x64.zip");
            let mut assets = r["assets"].as_array()?.iter().filter(|a| a["name"] == name);
            let asset = assets.next()?;
            let result = if assets.next().is_some() {
                Err(INVALID.into())
            } else {
                match_asset(r, v, asset)
            };
            Some((ver, result))
        })
        .max_by(|a, b| a.0.cmp(&b.0));
    candidate.map(|(_, asset)| asset).transpose()
}

pub(super) fn lookup() -> Result<Option<Asset>, String> {
    select(
        &fetch(&format!("{API}?per_page=100"), 4 * 1024 * 1024, false)?,
        LOCAL,
    )
}

pub(super) fn download(asset: &Asset) -> Result<package::Package, String> {
    let data = fetch(&asset.url, asset.size, true)?;
    package::verify(asset, &data)
}

struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
const NET: &str = "无法连接 GitHub，请稍后再试。";
fn checked(handle: *mut c_void) -> Result<Handle, String> {
    if handle.is_null() {
        Err(NET.into())
    } else {
        Ok(Handle(handle))
    }
}

// No URL parser ambiguity: the first URL is constructed locally and only one
// redirect to the release blob namespace for this exact repository is allowed.
fn endpoint(url: &str, redirected: bool) -> Result<(&str, &str), String> {
    if !url
        .bytes()
        .all(|b| b.is_ascii_graphic() && b != b'\\' && b != b'#')
    {
        return Err(INVALID.into());
    }
    if redirected {
        let key = url
            .strip_prefix(CDN)
            .ok_or(INVALID)?
            .split('?')
            .next()
            .unwrap_or_default();
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
            return Err(INVALID.into());
        }
    } else if !(url.starts_with(&format!("{RELEASES}/download/"))
        || url == format!("{API}?per_page=100"))
    {
        return Err(INVALID.into());
    }
    let rest = url.strip_prefix("https://").ok_or(INVALID)?;
    Ok(rest.split_at(rest.find('/').ok_or(INVALID)?))
}

fn fetch(url: &str, limit: usize, asset: bool) -> Result<Vec<u8>, String> {
    let start = Instant::now();
    let mut target = url.to_owned();
    unsafe {
        let session = checked(WinHttpOpen(
            wide(package::BANNER).as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        if WinHttpSetTimeouts(session.0, 10000, 10000, 10000, 15000) == 0 {
            return Err(NET.into());
        }
        for hop in 0..=1 {
            let (host, path) = endpoint(&target, hop != 0)?;
            let connection = checked(WinHttpConnect(session.0, wide(host).as_ptr(), 443, 0))?;
            let req = checked(WinHttpOpenRequest(
                connection.0,
                windows_sys::core::w!("GET"),
                wide(path).as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE,
            ))?;
            let disable = WINHTTP_DISABLE_REDIRECTS
                | WINHTTP_DISABLE_COOKIES
                | WINHTTP_DISABLE_AUTHENTICATION;
            if WinHttpSetOption(
                req.0,
                WINHTTP_OPTION_DISABLE_FEATURE,
                (&disable as *const u32).cast(),
                4,
            ) == 0
                || WinHttpSendRequest(req.0, null(), 0, null(), 0, 0, 0) == 0
                || WinHttpReceiveResponse(req.0, null_mut()) == 0
            {
                return Err(NET.into());
            }
            let mut status = 0u32;
            if WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                (&mut status as *mut u32).cast(),
                &mut 4,
                null_mut(),
            ) == 0
            {
                return Err(NET.into());
            }
            if matches!(status, 301 | 302 | 303 | 307 | 308) && asset && hop == 0 {
                let mut buf = [0u16; 8192];
                let mut size = size_of_val(&buf) as u32;
                if WinHttpQueryHeaders(
                    req.0,
                    WINHTTP_QUERY_LOCATION,
                    null(),
                    buf.as_mut_ptr().cast(),
                    &mut size,
                    null_mut(),
                ) == 0
                {
                    return Err(INVALID.into());
                }
                target = String::from_utf16(&buf[..size as usize / 2]).map_err(|_| INVALID)?;
                continue;
            }
            if status != 200 {
                return Err(format!("GitHub 返回 HTTP {status}，请稍后再试。"));
            }
            let mut data = Vec::new();
            let mut buf = [0u8; 32768];
            loop {
                let mut count = 0;
                if start.elapsed() > Duration::from_secs(90)
                    || WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut count)
                        == 0
                {
                    return Err(NET.into());
                }
                if count == 0 {
                    return Ok(data);
                }
                if data.len() + count as usize > limit {
                    return Err(INVALID.into());
                }
                data.extend_from_slice(&buf[..count as usize]);
            }
        }
    }
    Err(INVALID.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn release(v: &str) -> Value {
        let tag = format!("v{v}");
        let name = format!("Tapian-{v}-Windows-x64.zip");
        json!({"id":1, "url":format!("{API}/1"),"html_url":format!("{RELEASES}/tag/{tag}"),
            "tag_name":tag,"prerelease":v.contains('-'),"draft":false,
            "assets":[{"id":2,"url":format!("{API}/assets/2"),"name":name,
                "browser_download_url":format!("{RELEASES}/download/{tag}/{name}"),
                "state":"uploaded","size":100,"digest":format!("sha256:{}","a".repeat(64))}]})
    }
    fn parse(r: Value, local: &str) -> Result<Option<String>, String> {
        select(&serde_json::to_vec(&r).unwrap(), local).map(|r| r.map(|a| a.version))
    }
    #[test]
    fn order_and_channel() {
        let releases = json!([
            release("1.9.1"),
            release("1.10.0-preview.2"),
            release("1.10.0-preview.10")
        ]);
        assert_eq!(
            parse(releases.clone(), "1.9.0").unwrap().as_deref(),
            Some("1.9.1")
        );
        assert_eq!(
            parse(releases.clone(), "1.10.0-preview.2")
                .unwrap()
                .as_deref(),
            Some("1.10.0-preview.10")
        );
        for local in ["1.10.0-preview.10", "1.10.0", "1.12.0-preview.1"] {
            assert_eq!(parse(releases.clone(), local).unwrap(), None);
        }
        assert_eq!(
            parse(json!([release("1.10.0")]), "1.10.0-preview.10")
                .unwrap()
                .as_deref(),
            Some("1.10.0")
        );
        for bad in [
            "1.2.0-preview.01",
            "1.2.0-preview.",
            "1.2.0-preview.-1",
            "v1.2.3",
            "1.2.3-rc.1",
            "1.2.3+meta",
            "1.2.3.4",
            "1.2.03",
            "1.2.3-preview.4294967296",
        ] {
            assert!(version(bad).is_none(), "{bad}");
        }
    }
    #[test]
    fn skip_unrelated_releases() {
        let mut mac = release("2.0.0");
        mac["assets"][0]["name"] = json!("Tapian-2.0.0-macOS-arm64.zip");
        let mut other = release("2.0.0");
        other["assets"][0]["name"] = json!("Tapian-2.0.0-Windows-arm64.zip");
        let mut draft = release("3.0.0");
        draft["draft"] = json!(true);
        let mut inconsistent = release("2.0.0-preview.3");
        inconsistent["prerelease"] = json!(false);
        assert_eq!(
            parse(
                json!([mac, other, draft, inconsistent, release("1.0.0-preview.9")]),
                "1.0.0-preview.2"
            )
            .unwrap()
            .as_deref(),
            Some("1.0.0-preview.9")
        );
    }
    #[test]
    fn reject_invalid_metadata_no_downgrade_fallback() {
        for (field, value) in [
            ("url", json!("https://example.org")),
            ("browser_download_url", json!("https://github.com/other")),
            ("size", json!(0)),
            ("size", json!(LIMIT + 1)),
            ("state", json!("starter")),
            ("digest", Value::Null),
            ("digest", json!("sha256:abc")),
            ("digest", json!(format!("sha256:{}", "g".repeat(64)))),
        ] {
            let mut broken = release("2.0.1");
            broken["assets"][0][field] = value;
            assert!(
                parse(json!([broken, release("2.0.0")]), "1.0.0").is_err(),
                "{field}"
            );
        }
        let mut other = release("2.0.0");
        other["html_url"] = json!("https://github.com/example/Tapian/releases/tag/v2.0.0");
        assert!(parse(json!([other]), "1.0.0").is_err());
        assert!(select(b"{", "1.0.0").is_err());
    }
    #[test]
    fn cdn_redirects() {
        let valid = format!("{CDN}dead-beef?sig=abc%2F");
        assert!(endpoint(&valid, true).is_ok());
        for bad in [
            valid.replace("https:", "http:"),
            valid.replace("1474157888", "7"),
            valid.replace(".com/", ".com.evil/"),
            valid.replace(".com/", ".com@evil/"),
            format!("{CDN}../id"),
            format!("{CDN}abc\\x"),
            format!("{valid}#"),
        ] {
            assert!(endpoint(&bad, true).is_err(), "{bad}");
        }
        assert!(endpoint(&valid, false).is_err());
    }
    #[test]
    #[ignore = "explicit read-only network probe, downloads but never runs the published reference ZIP"]
    fn live_reference() {
        let data = fetch(&format!("{API}?per_page=100"), 4 * 1024 * 1024, false).unwrap();
        let list: Vec<Value> = serde_json::from_slice(&data).unwrap();
        let r = list
            .into_iter()
            .find(|r| r["tag_name"] == "v0.1.1-preview.2")
            .unwrap();
        let asset = select(&serde_json::to_vec(&vec![r]).unwrap(), "0.1.1-preview.1")
            .unwrap()
            .unwrap();
        let bytes = fetch(&asset.url, asset.size, true).unwrap();
        assert_eq!(bytes.len(), asset.size);
        assert_eq!(package::sha256(&bytes).unwrap(), asset.digest);
        assert_eq!(
            asset.digest,
            "1c14ede254749c7ec4e5595bfc7bbcf43e374745d14d4da3fe99b79b70112cee"
        );
        assert!(package::verify(&asset, &bytes).is_err()); // no embedded updater ID before preview.3
    }
}
