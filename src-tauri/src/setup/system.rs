//! What the setup needs from Windows: the registry of this user, shortcuts, processes and free space.
//! On other systems, where the setup only runs for development, small stand-ins take their place. Tests use them on
//! Windows too, so that they never touch the registry of the person who runs them.
use std::{
    io,
    path::{Path, PathBuf},
};

/// A running program.
#[derive(Debug, Clone, PartialEq)]
pub struct Process {
    pub pid: u32,
    pub path: PathBuf,
}

pub use platform::*;

/// Windows compares paths without looking at upper and lower case.
pub fn same_path(a: &Path, b: &Path) -> bool {
    let plain = |p: &Path| p.to_string_lossy().replace('/', "\\").trim_start_matches(r"\\?\").trim_end_matches('\\').to_lowercase();
    plain(a) == plain(b)
}

#[cfg(all(windows, not(test)))]
#[allow(unsafe_code)]
mod platform {
    use std::{ffi::c_void, os::windows::ffi::OsStrExt, time::Duration};

    use windows::{
        Win32::{
            Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WIN32_ERROR},
            Storage::FileSystem::GetDiskFreeSpaceExW,
            System::{
                Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile, STGM_READ},
                Registry::{
                    HKEY_CURRENT_USER, REG_DWORD, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegDeleteTreeW, RegGetValueW, RegSetKeyValueW,
                },
                Threading::{
                    OpenProcess, PROCESS_ACCESS_RIGHTS, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
                    QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
                },
            },
            UI::{
                Shell::{FOLDERID_Desktop, FOLDERID_Programs, IShellLinkW, KF_FLAG_DEFAULT, SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify, SHGetKnownFolderPath, ShellExecuteW, ShellLink},
                WindowsAndMessaging::{
                    EnumWindows, GW_OWNER, GWL_EXSTYLE, GetWindow, GetWindowLongPtrW, GetWindowTextLengthW, GetWindowThreadProcessId, IDYES, IsWindowVisible, MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MB_YESNO,
                    MessageBoxW, SW_SHOWNORMAL, WS_EX_TOOLWINDOW,
                },
            },
        },
        core::{BOOL, GUID, HSTRING, Interface, PCWSTR, PWSTR, w},
    };

    use super::{Process, io, Path, PathBuf};

    fn wide(path: &Path) -> HSTRING {
        HSTRING::from_wide(&path.as_os_str().encode_wide().collect::<Vec<_>>())
    }

    // ---------- registry, always HKEY_CURRENT_USER ----------

    fn checked(code: WIN32_ERROR) -> io::Result<()> {
        if code.0 == 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(code.0 as i32)) }
    }

    /// `name` is empty for the default value of a key.
    pub fn reg_get(key: &str, name: &str) -> Option<String> {
        let (key, name) = (HSTRING::from(key), HSTRING::from(name));
        let mut size = 0u32;
        // SAFETY: the first call only asks for the size, the second one writes into a buffer of that size.
        unsafe {
            checked(RegGetValueW(HKEY_CURRENT_USER, &key, &name, RRF_RT_REG_SZ, None, None, Some(&mut size))).ok()?;
            let mut buffer = vec![0u16; size as usize / 2 + 1];
            size = (buffer.len() * 2) as u32;
            checked(RegGetValueW(HKEY_CURRENT_USER, &key, &name, RRF_RT_REG_SZ, None, Some(buffer.as_mut_ptr().cast()), Some(&mut size))).ok()?;
            let end = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
            Some(String::from_utf16_lossy(&buffer[..end]))
        }
    }

    pub fn reg_set(key: &str, name: &str, value: &str) -> io::Result<()> {
        let data: Vec<u16> = value.encode_utf16().chain([0]).collect();
        // SAFETY: the length is that of the buffer, in bytes.
        checked(unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), REG_SZ.0, Some(data.as_ptr().cast()), (data.len() * 2) as u32) })
    }

    pub fn reg_set_number(key: &str, name: &str, value: u32) -> io::Result<()> {
        // SAFETY: a REG_DWORD has four bytes.
        checked(unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), REG_DWORD.0, Some((&raw const value).cast::<c_void>()), 4) })
    }

    pub fn reg_delete_value(key: &str, name: &str) {
        // SAFETY: a value that does not exist only makes the call fail.
        let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name)) };
    }

    pub fn reg_delete_tree(key: &str) {
        assert!(key.matches('\\').count() >= 2, "never a whole branch of the registry");
        // SAFETY: a key that does not exist only makes the call fail.
        let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(key)) };
    }

    // ---------- folders and shortcuts ----------

    fn known_folder(id: &GUID) -> Option<PathBuf> {
        // SAFETY: the text belongs to the caller, who gives it back.
        unsafe {
            let text = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
            let path = text.to_string().ok();
            CoTaskMemFree(Some(text.0.cast()));
            path.map(PathBuf::from)
        }
    }

    pub fn start_menu() -> Option<PathBuf> {
        known_folder(&FOLDERID_Programs)
    }

    pub fn desktop() -> Option<PathBuf> {
        known_folder(&FOLDERID_Desktop)
    }

    /// COM needs a thread that is prepared for it. A thread of its own never disturbs another part of the program.
    fn with_com<T: Send>(work: impl FnOnce() -> windows::core::Result<T> + Send) -> io::Result<T> {
        std::thread::scope(|scope| {
            let thread = scope.spawn(|| {
                // SAFETY: every successful start is followed by its end on the same thread, after `work` has released its objects.
                unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
                let result = work();
                unsafe { CoUninitialize() };
                result
            });
            thread.join().unwrap_or_else(|_| Err(windows::core::Error::empty())).map_err(io::Error::other)
        })
    }

    pub fn create_shortcut(link: &Path, target: &Path, description: &str) -> io::Result<()> {
        // SAFETY: all texts live until the calls return.
        with_com(|| unsafe {
            let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            shell.SetPath(&wide(target))?;
            shell.SetDescription(&HSTRING::from(description))?;
            if let Some(folder) = target.parent() {
                shell.SetWorkingDirectory(&wide(folder))?;
            }
            shell.cast::<IPersistFile>()?.Save(&wide(link), true)
        })
    }

    pub fn shortcut_target(link: &Path) -> Option<PathBuf> {
        if !link.is_file() {
            return None;
        }
        // SAFETY: the buffer is as long as the call is told by its type.
        let text = with_com(|| unsafe {
            let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            shell.cast::<IPersistFile>()?.Load(&wide(link), STGM_READ)?;
            let mut buffer = [0u16; 1024];
            shell.GetPath(&mut buffer, std::ptr::null_mut(), 0)?;
            let end = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
            Ok(String::from_utf16_lossy(&buffer[..end]))
        });
        text.ok().filter(|t| !t.is_empty()).map(PathBuf::from)
    }

    /// Tells the Explorer to read the file types and icons again.
    pub fn file_types_changed() {
        // SAFETY: this event has no arguments.
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    }

    /// In bytes, for this user, on the drive of an existing folder.
    pub fn free_space(folder: &Path) -> Option<u64> {
        let mut free = 0u64;
        // SAFETY: `free` lives until the call returns.
        unsafe { GetDiskFreeSpaceExW(&wide(folder), Some(&mut free), None, None) }.ok()?;
        Some(free)
    }

    // ---------- processes ----------

    struct Handle(HANDLE);

    impl Handle {
        fn open(pid: u32, rights: PROCESS_ACCESS_RIGHTS) -> Option<Self> {
            // SAFETY: a process that is gone or belongs to someone else only makes the call fail.
            unsafe { OpenProcess(rights, false, pid) }.ok().map(Self)
        }

        fn ended(&self, wait: Duration) -> bool {
            // SAFETY: the handle is open and was opened with the right to wait.
            unsafe { WaitForSingleObject(self.0, wait.as_millis() as u32) == WAIT_OBJECT_0 }
        }
    }

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: the handle is closed once, here.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    // Not in the parts of the `windows` crate that this program already uses.
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn K32EnumProcesses(ids: *mut u32, size: u32, needed: *mut u32) -> i32;
    }

    /// The programs of this user that run from below one of the folders, without this one.
    pub fn processes_in(folders: &[&Path]) -> Vec<Process> {
        let mut ids = vec![0u32; 8192];
        let mut needed = 0u32;
        // SAFETY: the size is that of the buffer, in bytes.
        if unsafe { K32EnumProcesses(ids.as_mut_ptr(), (ids.len() * 4) as u32, &mut needed) } == 0 {
            return Vec::new();
        }
        ids.truncate(needed as usize / 4);
        let below = |path: &Path| path.ancestors().skip(1).any(|parent| folders.iter().any(|folder| super::same_path(folder, parent)));
        let own = std::process::id();
        let found = ids.into_iter().filter(|pid| *pid != 0 && *pid != own).filter_map(|pid| Some(Process { pid, path: program_of(pid)? }));
        found.filter(|process| below(&process.path)).collect()
    }

    fn program_of(pid: u32) -> Option<PathBuf> {
        let process = Handle::open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
        let mut buffer = vec![0u16; 4096];
        let mut length = buffer.len() as u32;
        // SAFETY: `length` is the size of the buffer, and after the call that of the text.
        unsafe { QueryFullProcessImageNameW(process.0, PROCESS_NAME_FORMAT(0), PWSTR(buffer.as_mut_ptr()), &mut length) }.ok()?;
        Some(PathBuf::from(String::from_utf16_lossy(&buffer[..length as usize])))
    }

    pub fn wait_for_exit(pid: u32, wait: Duration) -> bool {
        Handle::open(pid, PROCESS_SYNCHRONIZE).is_none_or(|process| process.ended(wait))
    }

    pub fn terminate(pid: u32) {
        let Some(process) = Handle::open(pid, PROCESS_TERMINATE | PROCESS_SYNCHRONIZE) else { return };
        // SAFETY: the handle was opened with the right to end the process.
        let _ = unsafe { TerminateProcess(process.0, 0) };
        process.ended(Duration::from_secs(5));
    }

    /// How many visible main windows these processes have.
    pub fn count_windows(pids: &[u32]) -> usize {
        unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
            // SAFETY: `list` is the vector below, which lives until EnumWindows returns.
            let list = unsafe { &mut *(list.0 as *mut Vec<u32>) };
            let mut pid = 0;
            // SAFETY: a window that is gone only makes these calls return nothing.
            unsafe {
                GetWindowThreadProcessId(window, Some(&mut pid));
                let owned = GetWindow(window, GW_OWNER).is_ok_and(|owner| !owner.is_invalid());
                // The helper window through which a second process reports to the first one counts as visible.
                let helper = GetWindowLongPtrW(window, GWL_EXSTYLE) & WS_EX_TOOLWINDOW.0 as isize != 0;
                if IsWindowVisible(window).as_bool() && !owned && !helper && GetWindowTextLengthW(window) > 0 {
                    list.push(pid);
                }
            }
            true.into()
        }
        let mut all: Vec<u32> = Vec::new();
        // SAFETY: see above.
        let _ = unsafe { EnumWindows(Some(collect), LPARAM((&raw mut all) as isize)) };
        all.iter().filter(|pid| pids.contains(pid)).count()
    }

    // ---------- messages before there is a window ----------

    pub fn show_error(title: &str, text: &str) {
        // SAFETY: both texts live until the call returns.
        unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(title), MB_OK | MB_ICONERROR) };
    }

    /// Shows a question with Yes and No. On Yes `link` opens in the browser.
    pub fn offer_download(title: &str, text: &str, link: &str) {
        // SAFETY: all texts live until the calls return.
        unsafe {
            if MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(title), MB_YESNO | MB_ICONINFORMATION) == IDYES {
                ShellExecuteW(None, w!("open"), &HSTRING::from(link), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
            }
        }
    }
}

#[cfg(any(not(windows), test))]
mod platform {
    use std::{cell::RefCell, collections::BTreeMap, time::Duration};

    use super::{Process, io, Path, PathBuf};

    thread_local!(static REGISTRY: RefCell<BTreeMap<(String, String), String>> = const { RefCell::new(BTreeMap::new()) });

    pub fn reg_get(key: &str, name: &str) -> Option<String> {
        REGISTRY.with_borrow(|r| r.get(&(key.to_owned(), name.to_owned())).cloned())
    }
    pub fn reg_set(key: &str, name: &str, value: &str) -> io::Result<()> {
        REGISTRY.with_borrow_mut(|r| r.insert((key.to_owned(), name.to_owned()), value.to_owned()));
        Ok(())
    }
    pub fn reg_set_number(key: &str, name: &str, value: u32) -> io::Result<()> {
        reg_set(key, name, &value.to_string())
    }
    pub fn reg_delete_value(key: &str, name: &str) {
        REGISTRY.with_borrow_mut(|r| r.remove(&(key.to_owned(), name.to_owned())));
    }
    pub fn reg_delete_tree(key: &str) {
        let below = format!("{key}\\");
        REGISTRY.with_borrow_mut(|r| r.retain(|(k, _), _| k != key && !k.starts_with(&below)));
    }
    pub fn start_menu() -> Option<PathBuf> {
        dirs::data_local_dir().map(|d| d.join("start-menu"))
    }
    pub fn desktop() -> Option<PathBuf> {
        dirs::data_local_dir().map(|d| d.join("desktop"))
    }
    pub fn create_shortcut(link: &Path, target: &Path, _description: &str) -> io::Result<()> {
        std::fs::write(link, target.to_string_lossy().as_bytes())
    }
    pub fn shortcut_target(link: &Path) -> Option<PathBuf> {
        std::fs::read_to_string(link).ok().map(PathBuf::from)
    }
    pub fn file_types_changed() {}
    pub fn free_space(_folder: &Path) -> Option<u64> {
        None
    }
    pub fn processes_in(_folders: &[&Path]) -> Vec<Process> {
        Vec::new()
    }
    pub fn wait_for_exit(_pid: u32, _wait: Duration) -> bool {
        true
    }
    pub fn terminate(_pid: u32) {}
    pub fn count_windows(_pids: &[u32]) -> usize {
        0
    }
    pub fn show_error(title: &str, text: &str) {
        eprintln!("{title}: {text}");
    }
    pub fn offer_download(title: &str, text: &str, _link: &str) {
        eprintln!("{title}: {text}");
    }
}
