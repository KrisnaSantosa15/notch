//! Tells the notch when a download finishes. Browsers write to a temporary name and rename it at
//! the end, so watching the Downloads folder for that rename is enough. Costs nothing while idle.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Mutex;
use windows::core::{Result, HSTRING};
use windows::Win32::Foundation::{CloseHandle, ERROR_OPERATION_ABORTED, HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::IO::CancelIoEx;
use windows::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

static DONE: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static WANTED: AtomicBool = AtomicBool::new(false);
/// Handle of the folder while it is being watched.
static FOLDER: AtomicIsize = AtomicIsize::new(0);

/// Names browsers use while a file is still coming in.
const PARTIAL: [&str; 5] = ["crdownload", "part", "partial", "opdownload", "download"];
/// Files that run when opened. The notch shows these in their folder instead.
const RUNS: [&str; 18] = [
    "exe", "msi", "msix", "appx", "appinstaller", "bat", "cmd", "com", "ps1", "vbs", "js", "jse", "wsf", "hta", "scr", "lnk", "reg", "jar",
];

fn ext(name: &str) -> String {
    Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn is_partial(name: &str) -> bool {
    PARTIAL.contains(&ext(name).as_str())
}

pub fn runs_code(path: &str) -> bool {
    RUNS.contains(&ext(path).as_str())
}

pub fn take() -> Vec<PathBuf> {
    std::mem::take(&mut *DONE.lock().unwrap())
}

/// Posts `msg` to the window after each finished download.
pub fn start(hwnd: isize, msg: u32) {
    if !WANTED.swap(true, Ordering::SeqCst) && FOLDER.load(Ordering::SeqCst) == 0 {
        std::thread::spawn(move || {
            if watch(hwnd, msg).is_err() {
                WANTED.store(false, Ordering::SeqCst);
            }
        });
    }
}

/// Stops watching the folder altogether.
pub fn stop() {
    WANTED.store(false, Ordering::SeqCst);
    let folder = FOLDER.load(Ordering::SeqCst);
    if folder != 0 {
        unsafe {
            let _ = CancelIoEx(HANDLE(folder as _), None);
        }
    }
}

fn folder() -> Result<PathBuf> {
    unsafe {
        let raw = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None)?;
        let path = raw.to_string();
        CoTaskMemFree(Some(raw.0 as *const _));
        Ok(PathBuf::from(path.unwrap_or_default()))
    }
}

fn watch(hwnd: isize, msg: u32) -> Result<()> {
    let dir = folder()?;
    unsafe {
        let handle = CreateFileW(
            &HSTRING::from(dir.as_os_str()),
            FILE_LIST_DIRECTORY.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )?;
        let mut buf = vec![0u32; 4096]; // the API wants 4-byte alignment
        let mut before = None;
        FOLDER.store(handle.0 as isize, Ordering::SeqCst);
        while WANTED.load(Ordering::SeqCst) {
            let mut got = 0;
            let size = (buf.len() * 4) as u32;
            if let Err(e) = ReadDirectoryChangesW(handle, buf.as_mut_ptr() as *mut _, size, false, FILE_NOTIFY_CHANGE_FILE_NAME, Some(&mut got), None, None) {
                if e.code() == ERROR_OPERATION_ABORTED.to_hresult() {
                    continue; // switched off, unless it was switched straight back on
                }
                WANTED.store(false, Ordering::SeqCst);
                break;
            }
            let names = parse(std::slice::from_raw_parts(buf.as_ptr() as *const u8, got as usize));
            let done = finished(&names, &mut before);
            if done.is_empty() {
                continue;
            }
            DONE.lock().unwrap().extend(done.into_iter().map(|n| dir.join(n)));
            let _ = PostMessageW(HWND(hwnd as _), msg, WPARAM(0), LPARAM(0));
        }
        FOLDER.store(0, Ordering::SeqCst);
        let _ = CloseHandle(handle);
    }
    Ok(())
}

/// Reads the FILE_NOTIFY_INFORMATION chain: next offset, action, name length in bytes, UTF-16 name.
fn parse(buf: &[u8]) -> Vec<(u32, String)> {
    let word = |at: usize| buf.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize);
    let mut out = Vec::new();
    let mut at = 0;
    while let (Some(next), Some(action), Some(len)) = (word(at), word(at + 4), word(at + 8)) {
        let Some(raw) = buf.get(at + 12..at + 12 + len) else { break };
        let units: Vec<u16> = raw.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        out.push((action as u32, String::from_utf16_lossy(&units)));
        if next == 0 {
            break;
        }
        at += next;
    }
    out
}

/// Final names of files that just lost their temporary name. `before` carries a rename whose two
/// halves arrive in separate reads.
fn finished(events: &[(u32, String)], before: &mut Option<String>) -> Vec<String> {
    let mut done = Vec::new();
    for (action, name) in events {
        if *action == FILE_ACTION_RENAMED_OLD_NAME.0 {
            *before = Some(name.clone());
        } else if *action == FILE_ACTION_RENAMED_NEW_NAME.0 && before.take().is_some_and(|old| is_partial(&old)) && !is_partial(name) {
            done.push(name.clone());
        }
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(list: &[(FILE_ACTION, &str)]) -> Vec<(u32, String)> {
        list.iter().map(|(a, n)| (a.0, n.to_string())).collect()
    }

    #[test]
    fn only_a_finished_download_counts() {
        let (old, new) = (FILE_ACTION_RENAMED_OLD_NAME, FILE_ACTION_RENAMED_NEW_NAME);
        let run = |list: &[(FILE_ACTION, &str)]| finished(&ev(list), &mut None);
        // Chrome renames twice: only the second one is the end
        assert!(run(&[(old, "a1b2.tmp"), (new, "report.pdf.crdownload")]).is_empty());
        assert_eq!(run(&[(old, "report.pdf.crdownload"), (new, "report.pdf")]), ["report.pdf"]);
        assert_eq!(run(&[(old, "x9.zip.part"), (new, "photos.zip")]), ["photos.zip"]);
        assert!(run(&[(old, "draft.txt"), (new, "final.txt")]).is_empty(), "a rename by the user is not a download");
        assert!(run(&[(FILE_ACTION_ADDED, "copied.png")]).is_empty());
    }

    #[test]
    fn a_rename_can_span_two_reads() {
        let mut before = None;
        assert!(finished(&ev(&[(FILE_ACTION_RENAMED_OLD_NAME, "a.iso.crdownload")]), &mut before).is_empty());
        assert_eq!(finished(&ev(&[(FILE_ACTION_RENAMED_NEW_NAME, "a.iso")]), &mut before), ["a.iso"]);
    }

    #[test]
    fn programs_are_never_run_from_the_pill() {
        assert!(runs_code("C:\\d\\Setup.EXE") && runs_code("invoice.pdf.js"));
        assert!(!runs_code("report.pdf") && !runs_code("no_extension"));
    }
}
