//! Unpack one executable from an untrusted, already verified release archive.
use super::{MAX_ARCHIVE_BYTES, MAX_BINARY_BYTES};
use anyhow::{Context, Result, bail, ensure};
use flate2::{Crc, read::DeflateDecoder, read::GzDecoder};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::{Component, Path, PathBuf},
};

const MAX_TAR_SCAN_BYTES: u64 = 256 * 1024 * 1024;

/// Unpack the core named `name` from the archive format its file name states.
pub(super) fn extract(
    archive_path: &Path,
    archive_name: &str,
    name: &str,
    directory: &Path,
) -> Result<tempfile::NamedTempFile> {
    let extracted = if archive_name.ends_with(".zip") {
        extract_zip_exe_binary(archive_path, name, directory)?
    } else if archive_name.ends_with(".tar.gz") {
        extract_tar_gz_binary(archive_path, name, directory)?
    } else {
        extract_gzip_binary(archive_path, directory)?
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(extracted.path(), std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(extracted)
}

/// Verify the extracted binary matches the target OS and CPU architecture header.
pub fn validate_binary_header(path: &Path, os: &str, arch: &str) -> Result<()> {
    let mut file = File::open(path).context("无法打开待校验的内核文件")?;
    let len = file.metadata()?.len();
    ensure!((64..=MAX_BINARY_BYTES).contains(&len), "内核文件体积异常");
    let mut header = [0u8; 64];
    file.read_exact(&mut header)
        .context("无法读取 内核文件头")?;
    match os {
        "linux" | "android" => {
            let machine = u16::from_le_bytes([header[18], header[19]]);
            let (class, expected) = match arch {
                "amd64" => (2, 0x003Eu16),
                "arm64" => (2, 0x00B7u16),
                "armv7" => (1, 0x0028u16),
                other => bail!("不支持的 Linux 架构：{other}"),
            };
            ensure!(
                &header[0..4] == b"\x7fELF" && header[4] == class && header[5] == 1,
                "内核不是适用于当前系统的 ELF 可执行文件"
            );
            ensure!(
                machine == expected,
                "内核架构与当前系统不匹配（ELF machine=0x{machine:04x}）"
            );
        }
        "darwin" => {
            let magic = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
            ensure!(magic == 0xFEED_FACF, "内核不是 64 位 Mach-O 可执行文件");
            let cpu = u32::from_le_bytes([header[4], header[5], header[6], header[7]]);
            let expected = match arch {
                "amd64" => 0x0100_0007u32,
                "arm64" => 0x0100_000Cu32,
                other => bail!("不支持的 macOS 架构：{other}"),
            };
            ensure!(
                cpu == expected,
                "内核架构与当前 macOS 不匹配（cpu=0x{cpu:08x}）"
            );
        }
        "windows" => {
            ensure!(&header[0..2] == b"MZ", "内核不是有效的 Windows PE 文件");
            let pe_offset =
                u32::from_le_bytes([header[60], header[61], header[62], header[63]]) as u64;
            ensure!(pe_offset <= len.saturating_sub(6), "内核 PE 头部偏移无效");
            file.seek(SeekFrom::Start(pe_offset))?;
            let mut pe = [0u8; 6];
            file.read_exact(&mut pe)?;
            ensure!(&pe[0..4] == b"PE\0\0", "内核缺少有效的 PE 签名");
            let machine = u16::from_le_bytes([pe[4], pe[5]]);
            let expected = match arch {
                "amd64" => 0x8664u16,
                "arm64" => 0xAA64u16,
                other => bail!("不支持的 Windows 架构：{other}"),
            };
            ensure!(
                machine == expected,
                "内核架构与当前 Windows 不匹配（machine=0x{machine:04x}）"
            );
        }
        other => bail!("不支持的系统类型：{other}"),
    }
    Ok(())
}

fn extract_gzip_binary(archive_path: &Path, directory: &Path) -> Result<tempfile::NamedTempFile> {
    let file = File::open(archive_path).context("无法打开下载的内核归档")?;
    let mut decoder = GzDecoder::new(file);
    let mut temp = tempfile::NamedTempFile::new_in(directory)?;
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let count = decoder.read(&mut buf).context("解压内核归档失败")?;
        if count == 0 {
            break;
        }
        total = total.saturating_add(count as u64);
        ensure!(total <= MAX_BINARY_BYTES, "解压后的内核超过大小上限");
        temp.as_file_mut().write_all(&buf[..count])?;
    }
    ensure!(total > 0, "解压后的内核为空");
    temp.as_file_mut().flush()?;
    temp.as_file_mut().sync_all()?;
    Ok(temp)
}

fn extract_zip_exe_binary(
    archive_path: &Path,
    name_part: &str,
    directory: &Path,
) -> Result<tempfile::NamedTempFile> {
    let mut file = File::open(archive_path).context("无法打开下载的内核 ZIP 归档")?;
    let file_len = file.metadata()?.len();
    ensure!(
        (22..=MAX_ARCHIVE_BYTES).contains(&file_len),
        "内核 ZIP 归档大小无效"
    );
    let search_len = file_len.min(65_557) as usize;
    file.seek(SeekFrom::Start(file_len - search_len as u64))?;
    let mut tail = vec![0u8; search_len];
    file.read_exact(&mut tail)?;
    let eocd_pos = tail
        .windows(4)
        .rposition(|window| window == [0x50, 0x4B, 0x05, 0x06])
        .context("内核 ZIP 归档缺少中央目录尾部")?;
    ensure!(eocd_pos + 22 <= tail.len(), "内核 ZIP 尾部不完整");
    let eocd = &tail[eocd_pos..];
    let total_entries = u16::from_le_bytes([eocd[10], eocd[11]]) as usize;
    let cd_size = u32::from_le_bytes([eocd[12], eocd[13], eocd[14], eocd[15]]) as u64;
    let cd_offset = u32::from_le_bytes([eocd[16], eocd[17], eocd[18], eocd[19]]) as u64;
    ensure!(
        total_entries <= 64
            && cd_size <= 1024 * 1024
            && cd_offset.saturating_add(cd_size) <= file_len,
        "内核 ZIP 中央目录超出边界"
    );
    file.seek(SeekFrom::Start(cd_offset))?;
    let mut cd = vec![0u8; cd_size as usize];
    file.read_exact(&mut cd)?;

    let mut cursor = 0usize;
    let mut target: Option<(u16, u32, u64, u64, u64)> = None;
    for _ in 0..total_entries {
        ensure!(cursor + 46 <= cd.len(), "内核 ZIP 中央目录条目损坏");
        let entry = &cd[cursor..];
        ensure!(&entry[0..4] == b"PK\x01\x02", "内核 ZIP 中央目录签名无效");
        let method = u16::from_le_bytes([entry[10], entry[11]]);
        let expected_crc = u32::from_le_bytes([entry[16], entry[17], entry[18], entry[19]]);
        let comp_size = u32::from_le_bytes([entry[20], entry[21], entry[22], entry[23]]) as u64;
        let uncomp_size = u32::from_le_bytes([entry[24], entry[25], entry[26], entry[27]]) as u64;
        let name_len = u16::from_le_bytes([entry[28], entry[29]]) as usize;
        let extra_len = u16::from_le_bytes([entry[30], entry[31]]) as usize;
        let comment_len = u16::from_le_bytes([entry[32], entry[33]]) as usize;
        let local_offset = u32::from_le_bytes([entry[42], entry[43], entry[44], entry[45]]) as u64;
        ensure!(
            cursor + 46 + name_len + extra_len + comment_len <= cd.len(),
            "内核 ZIP 条目长度越界"
        );
        let name = std::str::from_utf8(&entry[46..46 + name_len])
            .context("内核 ZIP 条目路径不是有效 UTF-8")?;
        cursor += 46 + name_len + extra_len + comment_len;

        if name.ends_with('/')
            || name.contains("..")
            || name.starts_with('/')
            || name.contains('\\')
        {
            continue;
        }
        let leaf = name.rsplit('/').next().unwrap_or(name);
        if leaf.to_ascii_lowercase().ends_with(".exe")
            && leaf.to_ascii_lowercase().contains(name_part)
        {
            ensure!(
                uncomp_size > 0 && uncomp_size <= MAX_BINARY_BYTES && comp_size <= file_len,
                "内核 ZIP 内可执行文件大小异常"
            );
            target = Some((method, expected_crc, comp_size, uncomp_size, local_offset));
            break;
        }
    }
    let (method, expected_crc, comp_size, uncomp_size, local_offset) =
        target.context("下载的 ZIP 归档中未找到内核可执行文件")?;
    ensure!(
        matches!(method, 0 | 8),
        "内核 ZIP 使用了不支持的压缩方法：{method}"
    );
    ensure!(
        local_offset.saturating_add(30) <= file_len,
        "内核 ZIP 本地头偏移无效"
    );
    file.seek(SeekFrom::Start(local_offset))?;
    let mut local = [0u8; 30];
    file.read_exact(&mut local)?;
    ensure!(&local[0..4] == b"PK\x03\x04", "内核 ZIP 本地头签名无效");
    let local_name_len = u16::from_le_bytes([local[26], local[27]]) as u64;
    let local_extra_len = u16::from_le_bytes([local[28], local[29]]) as u64;
    let data_offset = local_offset
        .saturating_add(30)
        .saturating_add(local_name_len)
        .saturating_add(local_extra_len);
    ensure!(
        data_offset.saturating_add(comp_size) <= file_len,
        "内核 ZIP 压缩数据超出文件边界"
    );
    file.seek(SeekFrom::Start(data_offset))?;

    let mut temp = tempfile::NamedTempFile::new_in(directory)?;
    let mut crc = Crc::new();
    let mut total = 0u64;
    let mut buf = [0u8; 64 * 1024];
    let limited = file.take(comp_size);
    let mut reader: Box<dyn Read> = if method == 0 {
        Box::new(limited)
    } else {
        Box::new(DeflateDecoder::new(limited))
    };
    loop {
        let count = reader.read(&mut buf).context("解压内核 ZIP 数据失败")?;
        if count == 0 {
            break;
        }
        total = total.saturating_add(count as u64);
        ensure!(
            total <= uncomp_size && total <= MAX_BINARY_BYTES,
            "解压后的内核超过预期体积"
        );
        crc.update(&buf[..count]);
        temp.as_file_mut().write_all(&buf[..count])?;
    }
    ensure!(total == uncomp_size, "内核 ZIP 解压后体积不完整");
    ensure!(crc.sum() == expected_crc, "内核 ZIP CRC32 校验失败");
    temp.as_file_mut().flush()?;
    temp.as_file_mut().sync_all()?;
    Ok(temp)
}

fn parse_tar_octal(field: &[u8]) -> Result<u64> {
    let trimmed = field
        .iter()
        .copied()
        .take_while(|&byte| byte != 0)
        .collect::<Vec<_>>();
    let text = std::str::from_utf8(&trimmed)
        .context("tar 头部数值无效")?
        .trim();
    if text.is_empty() {
        return Ok(0);
    }
    u64::from_str_radix(text, 8).context("tar 头部八进制数值无效")
}

fn tar_string(field: &[u8]) -> Result<String> {
    let end = field
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(field.len());
    Ok(std::str::from_utf8(&field[..end])
        .context("tar 路径不是有效 UTF-8")?
        .to_owned())
}

fn safe_relative_entry(raw: &str) -> Result<PathBuf> {
    let path = Path::new(raw);
    ensure!(!path.is_absolute(), "归档包含非法绝对路径");
    let mut clean = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(part) => clean.push(part),
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                bail!("归档包含非法路径跳转")
            }
        }
    }
    ensure!(!clean.as_os_str().is_empty(), "归档条目路径为空");
    Ok(clean)
}

fn matches_target_binary(entry_path: &Path, expected_binary: &str) -> bool {
    let components: Vec<_> = entry_path
        .components()
        .filter_map(|item| match item {
            Component::Normal(part) => part.to_str(),
            _ => None,
        })
        .collect();
    match components.as_slice() {
        [name] => *name == expected_binary,
        [_, name] => *name == expected_binary,
        _ => false,
    }
}

fn extract_tar_gz_binary(
    archive_path: &Path,
    expected_binary: &str,
    directory: &Path,
) -> Result<tempfile::NamedTempFile> {
    let file = File::open(archive_path).context("无法打开下载的内核归档")?;
    let mut decoder = GzDecoder::new(file);
    let mut header = [0u8; 512];
    let mut total_scanned = 0u64;
    let mut pax_path: Option<String> = None;
    loop {
        let mut read = 0usize;
        while read < header.len() {
            let n = decoder
                .read(&mut header[read..])
                .context("解压内核归档失败")?;
            if n == 0 {
                if read == 0 {
                    break;
                }
                bail!("内核归档意外截断");
            }
            read += n;
        }
        if read == 0 || header.iter().all(|&byte| byte == 0) {
            break;
        }
        total_scanned = total_scanned.saturating_add(512);
        ensure!(total_scanned <= MAX_TAR_SCAN_BYTES, "内核归档解压超限");
        let typeflag = header[156];
        let size = parse_tar_octal(&header[124..136])?;
        ensure!(size <= MAX_BINARY_BYTES, "内核归档内单文件超过上限");
        let padded = size.div_ceil(512) * 512;
        total_scanned = total_scanned.saturating_add(padded);
        ensure!(total_scanned <= MAX_TAR_SCAN_BYTES, "内核归档解压超限");

        if typeflag == b'x' {
            let mut pax = vec![0u8; size as usize];
            decoder.read_exact(&mut pax)?;
            skip_padding(&mut decoder, padded - size)?;
            pax_path = parse_pax_path(&pax);
            continue;
        }
        if typeflag == b'L' {
            let mut long_name = vec![0u8; size as usize];
            decoder.read_exact(&mut long_name)?;
            skip_padding(&mut decoder, padded - size)?;
            pax_path = Some(tar_string(&long_name)?);
            continue;
        }

        let name = if let Some(override_name) = pax_path.take() {
            override_name
        } else {
            let prefix = tar_string(&header[345..500])?;
            let short = tar_string(&header[0..100])?;
            if prefix.is_empty() {
                short
            } else {
                format!("{prefix}/{short}")
            }
        };

        if matches!(typeflag, b'0' | 0) {
            let clean = safe_relative_entry(&name)?;
            if matches_target_binary(&clean, expected_binary) {
                ensure!(size > 0, "归档内的内核为空");
                let mut temp = tempfile::NamedTempFile::new_in(directory)?;
                let mut limited = (&mut decoder).take(size);
                let copied =
                    std::io::copy(&mut limited, temp.as_file_mut()).context("提取内核失败")?;
                ensure!(copied == size, "内核提取不完整");
                temp.as_file_mut().flush()?;
                temp.as_file_mut().sync_all()?;
                return Ok(temp);
            }
        } else if matches!(typeflag, b'1' | b'2') {
            // Skip symlinks/hardlinks safely; never materialize them on disk.
        }

        let mut discard = (&mut decoder).take(padded);
        std::io::copy(&mut discard, &mut std::io::sink())?;
    }
    bail!("下载的归档中未找到可执行文件 {expected_binary}")
}

fn skip_padding(reader: &mut impl Read, count: u64) -> Result<()> {
    if count == 0 {
        return Ok(());
    }
    let mut limited = reader.take(count);
    std::io::copy(&mut limited, &mut std::io::sink())?;
    Ok(())
}

fn parse_pax_path(data: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(data).ok()?;
    for line in text.lines() {
        if let Some((_, rest)) = line.split_once(' ')
            && let Some(path) = rest.strip_prefix("path=")
        {
            return Some(path.to_owned());
        }
    }
    None
}
