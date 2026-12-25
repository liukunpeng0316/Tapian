use super::feed::Asset;
use std::{
    io::{Cursor, Read},
    ptr::null,
};
use windows_sys::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};

pub(super) const BANNER: &str = concat!(
    "Tapian.Windows.x64/",
    env!("CARGO_PKG_VERSION"),
    "/portable"
);
// Install the executable last so a locked notice never leaves the launch path empty.
pub(super) const FILES: [&str; 3] = ["LICENSE", "THIRD-PARTY-NOTICES.txt", "Tapian.exe"];
const MIB: usize = 1024 * 1024;
const LIMITS: [usize; 3] = [MIB, 4 * MIB, 32 * MIB];
const INVALID: &str = "更新包的文件、版本或架构不符，已拒绝安装。";

pub(super) struct Package {
    pub version: String,
    pub files: [Vec<u8>; 3],
}

pub(super) fn sha256(data: &[u8]) -> Result<String, String> {
    let mut hash = [0u8; 32];
    if unsafe {
        BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            null(),
            0,
            data.as_ptr(),
            data.len().try_into().map_err(|_| INVALID)?,
            hash.as_mut_ptr(),
            32,
        )
    } != 0
    {
        return Err("无法计算 SHA-256。".into());
    }
    Ok(hash.iter().map(|b| format!("{b:02x}")).collect())
}

fn executable(data: &[u8], version: &str) -> bool {
    if data.len() < 64 || !data.starts_with(b"MZ") {
        return false;
    }
    let offset = u32::from_le_bytes(data[60..64].try_into().unwrap()) as usize;
    let Some(header) = data.get(offset..).filter(|h| h.len() >= 96) else {
        return false;
    };
    let banner = format!("Tapian.Windows.x64/{version}/portable");
    header.starts_with(b"PE\0\0\x64\x86")
        && header[24..26] == [0x0b, 2] // PE32+
        && header[92..94] == [2, 0] // Windows GUI
        && header[23] & 0x20 == 0 // not a DLL
        && data.windows(banner.len()).any(|s| s == banner.as_bytes())
}

pub(super) fn verify(asset: &Asset, data: &[u8]) -> Result<Package, String> {
    if asset.size != data.len() || sha256(data)? != asset.digest {
        return Err("下载大小或 SHA-256 校验失败，已拒绝安装。".into());
    }
    // Our publisher emits a single-disk, comment-free, three-entry ZIP.
    // Bound the directory count before letting the decoder allocate its index.
    let footer = data.last_chunk::<22>().ok_or(INVALID)?;
    if !footer.starts_with(b"PK\x05\x06\0\0\0\0\x03\0\x03\0") || footer[20..] != [0, 0] {
        return Err(INVALID.into());
    }
    let mut archive = zip::ZipArchive::new(Cursor::new(data)).map_err(|_| INVALID)?;
    if archive.len() != FILES.len() || archive.offset() != 0 {
        return Err(INVALID.into());
    }
    // Reject duplicates, aliases, overlapping and unlisted local entries.
    archive.validate_header_consistency().map_err(|_| INVALID)?;
    let mut files: [Vec<u8>; 3] = Default::default();
    for i in 0..archive.len() {
        let file = archive.by_index(i).map_err(|_| INVALID)?;
        let index = FILES
            .iter()
            .position(|n| n.as_bytes() == file.name_raw())
            .ok_or(INVALID)?;
        let size = file.size();
        let limit = LIMITS[index];
        let mode = file.unix_mode().unwrap_or(0) & 0o170000;
        if file.name().map_err(|_| INVALID)? != FILES[index]
            || !files[index].is_empty()
            || !file.is_file()
            || file.encrypted()
            || !matches!(mode, 0 | 0o100000)
            || file.external_attributes() & 0x410 != 0
            || !(1..=limit as u64).contains(&size)
        {
            return Err(INVALID.into());
        }
        file.take(size + 1)
            .read_to_end(&mut files[index])
            .map_err(|_| INVALID)?;
        if files[index].len() as u64 != size {
            return Err(INVALID.into());
        }
    }
    if !executable(&files[2], &asset.version) {
        return Err(INVALID.into());
    }
    Ok(Package {
        version: asset.version.clone(),
        files,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update::LOCAL;
    use std::io::Write;
    use zip::{write::SimpleFileOptions, ZipWriter};
    fn asset(data: &[u8]) -> Asset {
        Asset {
            version: LOCAL.into(),
            size: data.len(),
            digest: sha256(data).unwrap(),
            url: String::new(),
        }
    }
    fn archive(names: &[&str], exe: &[u8]) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for name in names {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(if *name == "Tapian.exe" { exe } else { b"text" })
                .unwrap();
        }
        zip.finish().unwrap().into_inner()
    }
    fn fake_exe() -> Vec<u8> {
        let mut data = vec![0u8; 256];
        data[..2].copy_from_slice(b"MZ");
        data[60] = 64;
        data[64..70].copy_from_slice(b"PE\0\0\x64\x86");
        data[88..90].copy_from_slice(&[11, 2]);
        data[156] = 2;
        data.extend_from_slice(BANNER.as_bytes());
        data
    }
    #[test]
    fn digest_size_pe_and_version() {
        assert_eq!(
            sha256(b"abc").unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let mut exe = fake_exe();
        let bytes = archive(&FILES, &exe);
        assert!(verify(&asset(&bytes), &bytes).is_ok());
        let mut a = asset(&bytes);
        a.version = "9.0.0".into();
        assert!(verify(&a, &bytes).is_err());
        let mut a = asset(&bytes);
        a.size += 1;
        assert!(verify(&a, &bytes).is_err());
        let mut a = asset(&bytes);
        a.digest = "0".repeat(64);
        assert!(verify(&a, &bytes).is_err());
        exe[68] = 0xaa;
        let data = archive(&FILES, &exe);
        assert!(verify(&asset(&data), &data).is_err());
    }
    #[test]
    fn archive_allowlist_and_limits() {
        let exe = fake_exe();
        for name in [
            "../LICENSE",
            "other.dll",
            "C:\\LICENSE",
            "LICENSE:stream",
            "license",
            "a/../LICENSE",
            "\\LICENSE",
        ] {
            let bytes = archive(&[name, FILES[1], FILES[2]], &exe);
            assert!(verify(&asset(&bytes), &bytes).is_err(), "{name}");
        }
        let mut bytes = archive(&FILES, &exe);
        bytes[30] = b'X'; // local file header differs from central directory
        assert!(verify(&asset(&bytes), &bytes).is_err());
        let bytes = archive(&[FILES[0], FILES[2]], &exe);
        assert!(verify(&asset(&bytes), &bytes).is_err());
        let bytes = archive(&[FILES[0], FILES[1], FILES[2], "extra.dll"], &exe);
        assert!(verify(&asset(&bytes), &bytes).is_err());
        let mut bytes = archive(&FILES, &exe);
        let start = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        bytes[start + 24..start + 28].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(verify(&asset(&bytes), &bytes).is_err());
    }
    #[test]
    #[ignore = "run by build.ps1 against the just-built ZIP"]
    fn published_zip() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../build/Tapian-{LOCAL}-Windows-x64.zip"));
        let bytes = std::fs::read(path).unwrap();
        verify(&asset(&bytes), &bytes).unwrap();
    }
}
