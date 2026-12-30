//! Installing dust on Windows and taking it off again, for the current user only: no
//! administrator rights, and dust can replace its own executable to update.
//!
//! The installer is this same program built with the `setup` feature, with a finished
//! `dust.exe` inside ([`dust`]). It puts that in the user's programs folder, with a
//! Start menu entry and one in the system's list of installed apps, whose *Uninstall*
//! runs `dust.exe --uninstall`. The windows for both are in `ui::setup`.

use std::path::{Path, PathBuf};
use windows::Win32::Foundation::ERROR_SHARING_VIOLATION;
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile,
};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_DWORD, REG_SZ, REG_VALUE_TYPE, RegDeleteTreeW, RegSetKeyValueW};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Programs, FOLDERID_UserProgramFiles, IShellLinkW, KF_FLAG_CREATE, SHGetKnownFolderPath, ShellLink,
};
use windows::core::{GUID, HSTRING, Interface, w};

/// The `dust.exe` to install, unpacked.
#[cfg(feature = "setup")]
fn dust() -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut exe = Vec::new();
    let mut packed = flate2::read::GzDecoder::new(&include_bytes!(env!("DUST_GZ"))[..]);
    packed.read_to_end(&mut exe).map_err(|e| format!("unpacking dust.exe: {e}"))?;
    Ok(exe)
}
#[cfg(not(feature = "setup"))]
fn dust() -> Result<Vec<u8>, String> {
    Err("this isn't the installer".into())
}

/// Whether this program is the installer.
pub const INSTALLER: bool = cfg!(feature = "setup");

pub const UNINSTALL_ARG: &str = "--uninstall";
/// Install or uninstall without a window.
pub const QUIET_ARG: &str = "--quiet";

const EXE: &str = "dust.exe";
const SHORTCUT: &str = "dust.lnk";
/// dust in the system's list of installed apps.
const ENTRY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\dust";

/// Install dust, or replace the copy that's there. Returns the installed executable.
pub fn install(desktop: bool) -> Result<PathBuf, String> {
    let dust = dust()?;
    let exe = place(&dust, &folder()?)?;
    shortcut(&known_folder(&FOLDERID_Programs)?.join(SHORTCUT), &exe).map_err(|e| format!("Start menu entry: {e}"))?;
    if desktop {
        shortcut(&known_folder(&FOLDERID_Desktop)?.join(SHORTCUT), &exe).map_err(|e| format!("desktop shortcut: {e}"))?;
    }
    register(&exe, dust.len()).map_err(|e| format!("list of installed apps: {e}"))?;
    Ok(exe)
}

/// Take dust off this computer. Settings, history and logins stay.
pub fn uninstall() -> Result<(), String> {
    let folder = folder()?;
    let exe = folder.join(EXE);
    if !exe.exists() {
        return Err("dust isn't installed".into());
    }
    // A running program, as this one is, can't be deleted, only moved.
    // shortcut: it stays in the temporary folder, until Windows cleans that up.
    let aside = std::env::temp_dir().join(format!("dust-uninstalled-{:016x}.exe", fastrand::u64(..)));
    std::fs::rename(&exe, aside).map_err(|e| format!("removing dust.exe: {e}"))?;
    for left in [known_folder(&FOLDERID_Programs), known_folder(&FOLDERID_Desktop)].into_iter().flatten() {
        let _ = std::fs::remove_file(left.join(SHORTCUT));
    }
    // What an update may leave (`update`). The folder goes only if nothing else is in it.
    for left in ["dust.old", "dust.new"] {
        let _ = std::fs::remove_file(folder.join(left));
    }
    let _ = std::fs::remove_dir(&folder);
    // SAFETY: a plain call with a string that outlives it.
    unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(ENTRY)) }.ok().map_err(|e| format!("list of installed apps: {e}"))
}

/// The version of the dust that's installed, if one is ("" when it doesn't say).
pub fn installed() -> Option<String> {
    let exe = folder().ok()?.join(EXE);
    exe.exists().then(|| file_version(&exe).unwrap_or_default())
}

/// The version an executable carries (put there by build.rs in dust's). Asked of the
/// file: the list of installed apps falls behind when dust updates itself.
fn file_version(exe: &Path) -> Option<String> {
    let exe = HSTRING::from(exe);
    // SAFETY: `info` has the size asked for and outlives `fixed`, which points into it
    // and is read only when it's as long as what it's read as.
    unsafe {
        let mut info = vec![0u8; GetFileVersionInfoSizeW(&exe, None) as usize];
        GetFileVersionInfoW(&exe, None, info.len() as u32, info.as_mut_ptr().cast()).ok()?;
        let (mut fixed, mut len) = (std::ptr::null_mut(), 0);
        let found = VerQueryValueW(info.as_ptr().cast(), w!("\\"), &mut fixed, &mut len).as_bool();
        if !found || (len as usize) < size_of::<VS_FIXEDFILEINFO>() {
            return None;
        }
        let v = fixed.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        Some(format!("{}.{}.{}", v.dwFileVersionMS >> 16, v.dwFileVersionMS & 0xffff, v.dwFileVersionLS >> 16))
    }
}

/// After an update from inside dust: show the new version in the list of installed
/// apps too. Does nothing in a copy that wasn't installed.
pub fn keep_version() {
    let here = std::env::current_exe().and_then(|p| p.canonicalize()).ok();
    let installed = folder().ok().and_then(|f| f.join(EXE).canonicalize().ok());
    if here.is_some()
        && here == installed
        && let Err(e) = set_text("DisplayVersion", env!("CARGO_PKG_VERSION"))
    {
        log_debug!("list of installed apps: {e}");
    }
}

/// `%LOCALAPPDATA%\Programs\dust`.
fn folder() -> Result<PathBuf, String> {
    Ok(known_folder(&FOLDERID_UserProgramFiles)?.join("dust"))
}

/// Write `dust` as the executable in `folder`. Next to it first, so that the copy
/// there is replaced whole or not at all.
fn place(dust: &[u8], folder: &Path) -> Result<PathBuf, String> {
    let (exe, new) = (folder.join(EXE), folder.join("dust.new"));
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    // Windows doesn't let a running program's file be opened to write.
    if exe.exists()
        && let Err(e) = std::fs::OpenOptions::new().write(true).open(&exe)
    {
        return Err(if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION.0 as i32) {
            "dust is open. Close it, then try again.".into()
        } else {
            format!("replacing dust.exe: {e}")
        });
    }
    let placed = std::fs::write(&new, dust).and_then(|()| std::fs::rename(&new, &exe));
    if let Err(e) = placed {
        let _ = std::fs::remove_file(&new);
        return Err(format!("writing dust.exe: {e}"));
    }
    Ok(exe)
}

fn register(exe: &Path, size: usize) -> windows::core::Result<()> {
    let path = exe.display();
    set_text("DisplayName", "dust")?;
    set_text("DisplayVersion", env!("CARGO_PKG_VERSION"))?;
    set_text("DisplayIcon", &path.to_string())?;
    set_text("Publisher", "domknez")?;
    set_text("URLInfoAbout", env!("CARGO_PKG_REPOSITORY"))?;
    set_text("UninstallString", &format!("\"{path}\" {UNINSTALL_ARG}"))?;
    set_text("QuietUninstallString", &format!("\"{path}\" {UNINSTALL_ARG} {QUIET_ARG}"))?;
    set_number("EstimatedSize", (size / 1024) as u32)?;
    set_number("NoModify", 1)?;
    set_number("NoRepair", 1)
}

fn set_text(name: &str, value: &str) -> windows::core::Result<()> {
    let bytes: Vec<u8> = value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    set(name, REG_SZ, &bytes)
}

fn set_number(name: &str, value: u32) -> windows::core::Result<()> {
    set(name, REG_DWORD, &value.to_le_bytes())
}

/// Set a value of dust's entry in the list of installed apps, made if it isn't there.
fn set(name: &str, kind: REG_VALUE_TYPE, value: &[u8]) -> windows::core::Result<()> {
    // SAFETY: the strings and `value`, whose length is given, outlive the call.
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(ENTRY),
            &HSTRING::from(name),
            kind.0,
            Some(value.as_ptr().cast()),
            value.len() as u32,
        )
    }
    .ok()
}

/// One of the user's folders, wherever it was moved to (the desktop to OneDrive, say).
fn known_folder(id: &GUID) -> Result<PathBuf, String> {
    // SAFETY: the path is copied, then freed as the call asks.
    unsafe {
        let path = SHGetKnownFolderPath(id, KF_FLAG_CREATE, None).map_err(|e| format!("Windows folder: {e}"))?;
        let copied = path.to_string();
        CoTaskMemFree(Some(path.as_ptr().cast()));
        copied.map(PathBuf::from).map_err(|e| format!("Windows folder: {e}"))
    }
}

/// A shortcut to `target` at `at`, replacing one that's there.
fn shortcut(at: &Path, target: &Path) -> windows::core::Result<()> {
    // SAFETY: COM is set up on this thread first; the strings outlive the calls.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(target))?;
        link.cast::<IPersistFile>()?.Save(&HSTRING::from(at), true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dust_is_placed_and_replaced_but_not_while_open() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("dust-test-install-{:016x}", fastrand::u64(..)));
        let exe = place(b"one", &dir).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"one");
        assert_eq!(place(b"two", &dir).unwrap(), exe);
        assert_eq!(std::fs::read(&exe).unwrap(), b"two");
        // Shared for reading only, as a running program's file is.
        let open = std::fs::OpenOptions::new().read(true).share_mode(1).open(&exe).unwrap();
        assert!(place(b"three", &dir).unwrap_err().starts_with("dust is open"));
        drop(open);
        assert_eq!(std::fs::read(&exe).unwrap(), b"two", "left as it was");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "nothing else left");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_program_says_its_version() {
        // build.rs gives this test program dust's version, as it does dust.exe.
        let version = file_version(&std::env::current_exe().unwrap());
        assert_eq!(version.as_deref(), Some(env!("CARGO_PKG_VERSION")));
        assert_eq!(file_version(Path::new("no-such.exe")), None);
    }

    #[test]
    fn a_shortcut_is_written() {
        let at = std::env::temp_dir().join(format!("dust-test-{:016x}.lnk", fastrand::u64(..)));
        shortcut(&at, &std::env::current_exe().unwrap()).unwrap();
        assert!(at.exists());
        std::fs::remove_file(at).unwrap();
    }
}
