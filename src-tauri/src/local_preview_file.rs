use std::{
    fs::{self, File, OpenOptions},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Component, Path, PathBuf, Prefix},
};
use windows::{
    core::PCWSTR,
    Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{
            GetDriveTypeW, GetFinalPathNameByHandleW, FILE_ATTRIBUTE_REPARSE_POINT,
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_NAME_NORMALIZED,
        },
    },
};

const DRIVE_FIXED: u32 = 3;

pub(crate) fn check_path(path: &Path) -> Result<(), &'static str> {
    let mut parts = path.components();
    if !matches!(parts.next(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_)))
        || !matches!(parts.next(), Some(Component::RootDir))
    {
        return Err("不读取网络或设备路径");
    }
    for part in parts {
        match part {
            Component::Normal(name) if name.to_string_lossy().contains([':', '\0']) => {
                return Err("不读取文件附加数据流");
            }
            Component::ParentDir => return Err("不读取包含父目录跳转的路径"),
            _ => (),
        }
    }
    let volume: PathBuf = path.components().take(2).collect();
    let wide: Vec<u16> = volume.as_os_str().encode_wide().chain([0]).collect();
    if unsafe { GetDriveTypeW(PCWSTR(wide.as_ptr())) } != DRIVE_FIXED {
        return Err("仅预览本地固定磁盘图片");
    }
    let mut current = volume;
    for part in path.components().skip(2) {
        current.push(part);
        let metadata = fs::symlink_metadata(&current).map_err(|_| "原图片已失效或无读取权限")?;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return Err("不读取链接或重解析路径中的图片");
        }
    }
    Ok(())
}

pub(crate) fn open(path: &Path) -> Option<(File, u64)> {
    check_path(path).ok()?;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)
        .ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return None;
    }
    if !matches_opened_path(&file, path)? {
        return None;
    }
    Some((file, metadata.len()))
}

fn matches_opened_path(file: &File, expected: &Path) -> Option<bool> {
    // 打开后核对实际路径，避免校验期间父目录被换成重解析点。
    let handle = HANDLE(file.as_raw_handle());
    let needed = unsafe { GetFinalPathNameByHandleW(handle, &mut [], FILE_NAME_NORMALIZED) };
    if needed == 0 {
        return None;
    }
    let mut buffer = vec![0; needed as usize];
    let length = unsafe { GetFinalPathNameByHandleW(handle, &mut buffer, FILE_NAME_NORMALIZED) };
    if length == 0 || length >= needed {
        return None;
    }
    let actual = String::from_utf16(buffer.get(..length as usize)?).ok()?;
    let normalized: PathBuf = expected.components().collect();
    Some(actual.eq_ignore_ascii_case(&format!(r"\\?\{}", normalized.display())))
}
