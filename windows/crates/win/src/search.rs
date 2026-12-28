//! Files for Drawer's panel: finding them by name in Windows' search index, the ones opened
//! before in any app, their icons and pictures, and opening them.
//!
//! All of it can take a while: not for the thread that draws.

use crate::apps::{Com, image_of, open_as_explorer};
use image::RgbaImage;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN, GetDriveTypeW};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CLSIDFromProgID, CoCreateInstance, DISPATCH_FLAGS, DISPATCH_METHOD, DISPATCH_PROPERTYGET, DISPPARAMS, IDispatch, IPersistFile, STGM_READ,
};
use windows::Win32::System::Variant::{VARIANT, VT_BOOL, VT_BSTR};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::UI::Shell::{IShellLinkW, SHFormatDateTimeW, SIIGBF_ICONONLY, SIIGBF_THUMBNAILONLY, SLGP_RAWPATH, ShellLink, StrFormatByteSizeW};
use windows::core::{BSTR, GUID, HSTRING, Interface, PCWSTR};

/// The most the index is asked for: the ones changed last.
const MOST: usize = 5000;

/// The question to the index: names in which every word of `typed` starts a word, or the name
/// itself (for what has a dot or a dash in it: "check-front"). What's typed can't be more than
/// words in it. `None`: there's nothing to look for.
fn query(typed: &str) -> Option<String> {
    let words: Vec<String> = typed
        .split_whitespace()
        // No name has these, and they'd mean something in the question.
        .map(|word| word.chars().filter(|c| !matches!(c, '"' | '*' | '?' | '<' | '>' | '|') && !c.is_control()).collect::<String>())
        .filter(|word| !word.is_empty())
        .map(|word| {
            let quoted = word.replace('\'', "''");
            let start = quoted.replace('[', "[[]").replace('%', "[%]").replace('_', "[_]");
            let start = format!("System.FileName LIKE '{start}%'");
            // The index refuses a word without a letter or a digit.
            if word.chars().any(char::is_alphanumeric) { format!("(CONTAINS(System.FileName, '\"{quoted}*\"') OR {start})") } else { format!("({start})") }
        })
        .collect();
    (!words.is_empty()).then(|| format!("SELECT TOP {MOST} System.ItemUrl FROM SystemIndex WHERE SCOPE='file:' AND {} ORDER BY System.DateModified DESC", words.join(" AND ")))
}

/// The file a `System.ItemUrl` stands for (`file:C:/Users/…`), on a drive of this PC.
fn local_path(url: &str) -> Option<PathBuf> {
    let path = url.strip_prefix("file:")?.trim_start_matches('/').replace('/', "\\");
    is_on_a_drive(&path).then(|| path.into())
}

fn is_on_a_drive(path: &str) -> bool {
    path.as_bytes().get(1..3) == Some(b":\\") && path.as_bytes()[0].is_ascii_alphabetic()
}

/// Calls `name` on an object that's only known by its name (`ADODB.Recordset`).
fn call(object: &IDispatch, name: &str, how: DISPATCH_FLAGS, args: &[VARIANT]) -> windows::core::Result<VARIANT> {
    /// `LOCALE_USER_DEFAULT`
    const LOCALE: u32 = 0x400;
    let name = HSTRING::from(name);
    let mut id = 0;
    // The last one comes first.
    let mut args: Vec<VARIANT> = args.iter().rev().cloned().collect();
    let params = DISPPARAMS { rgvarg: args.as_mut_ptr(), cArgs: args.len() as u32, ..Default::default() };
    let mut result = VARIANT::default();
    unsafe {
        object.GetIDsOfNames(&GUID::zeroed(), &PCWSTR(name.as_ptr()), 1, LOCALE, &mut id)?;
        object.Invoke(id, &GUID::zeroed(), LOCALE, how, &params, Some(&mut result), None, None)?;
    }
    Ok(result)
}

fn is_true(value: &VARIANT) -> bool {
    unsafe {
        let value = &value.Anonymous.Anonymous;
        value.vt == VT_BOOL && value.Anonymous.boolVal.as_bool()
    }
}

/// Empty when it's no text.
fn text_of(value: &VARIANT) -> String {
    unsafe {
        let value = &value.Anonymous.Anonymous;
        if value.vt == VT_BSTR { value.Anonymous.bstrVal.to_string() } else { String::new() }
    }
}

/// The files and folders in the index whose names have what's typed, changed last first. An error
/// when there's no index to ask (Windows Search is off).
pub fn indexed(typed: &str) -> Result<Vec<PathBuf>, String> {
    let Some(query) = query(typed) else { return Ok(Vec::new()) };
    let _com = Com::start();
    ask(&query).map_err(|e| reason(&e))
}

/// Why it failed. Windows has no words for some of its errors, as when Windows Search is off.
fn reason(error: &windows::core::Error) -> String {
    let words = error.message();
    if words.trim().is_empty() { format!("error {:08X}", error.code().0) } else { words }
}

fn ask(query: &str) -> windows::core::Result<Vec<PathBuf>> {
    let text = |s: &str| VARIANT::from(BSTR::from(s));
    let set: IDispatch = unsafe { CoCreateInstance(&CLSIDFromProgID(windows::core::w!("ADODB.Recordset"))?, None, CLSCTX_INPROC_SERVER)? };
    call(&set, "Open", DISPATCH_METHOD, &[text(query), text("Provider=Search.CollatorDSO;Extended Properties='Application=Windows'")])?;
    let empty = is_true(&call(&set, "EOF", DISPATCH_PROPERTYGET, &[])?);
    let mut files = Vec::new();
    if !empty {
        // 2: adClipString. All rows in one text, which is far quicker than one by one.
        let all = call(&set, "GetString", DISPATCH_METHOD, &[VARIANT::from(2i32), VARIANT::from(-1i32), text(""), text("\n"), text("")])?;
        files = text_of(&all).lines().filter_map(local_path).collect();
    }
    let _ = call(&set, "Close", DISPATCH_METHOD, &[]);
    Ok(files)
}

/// The files and folders opened before in any app, as File Explorer keeps them, newest first.
pub fn opened_before() -> Vec<PathBuf> {
    let Some(folder) = std::env::var_os("APPDATA").map(|d| Path::new(&d).join(r"Microsoft\Windows\Recent")) else { return Vec::new() };
    let _com = Com::start();
    opened_in(&folder)
}

fn opened_in(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut links: Vec<(SystemTime, PathBuf)> = entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    links.sort_by_key(|(when, _)| std::cmp::Reverse(*when));
    let mut files: Vec<PathBuf> = Vec::new();
    for (_, link) in links {
        // Only what's here: asking about a server that's gone takes many seconds.
        if let Some(file) = target(&link).filter(|f| is_here(f) && f.exists())
            && !files.contains(&file)
        {
            files.push(file);
        }
    }
    files
}

/// What a shortcut leads to, as it says itself: it isn't looked for when it has moved.
fn target(link: &Path) -> Option<PathBuf> {
    unsafe {
        let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        shell.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(link.as_os_str()), STGM_READ).ok()?;
        let mut path = [0u16; 1024];
        shell.GetPath(&mut path, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32).ok()?;
        Some(until_zero(&path)).filter(|p| !p.is_empty()).map(PathBuf::from)
    }
}

/// On a drive of this PC, not on a server.
fn is_here(path: &Path) -> bool {
    let text = path.to_string_lossy();
    if !is_on_a_drive(&text) {
        return false;
    }
    // 2: removable, 3: fixed. Not 4, a server's folder with a letter.
    matches!(unsafe { GetDriveTypeW(&HSTRING::from(&text[..3])) }, 2 | 3)
}

/// A file's icon, about `size` pixels wide, with its colors multiplied by their alpha.
pub fn icon(path: &Path, size: u32) -> Option<RgbaImage> {
    let _com = Com::start();
    image_of(&HSTRING::from(path.as_os_str()), size, SIIGBF_ICONONLY)
}

/// The picture File Explorer shows of a file (of a photo, a video, a document), at most `size`
/// pixels wide and high. `None` when it would show only an icon.
pub fn picture(path: &Path, size: u32) -> Option<RgbaImage> {
    let _com = Com::start();
    image_of(&HSTRING::from(path.as_os_str()), size, SIIGBF_THUMBNAILONLY)
}

/// The file's contents aren't on this PC (OneDrive and others): reading it would download it.
pub fn is_online_only(about: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    about.file_attributes() & (FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0 | FILE_ATTRIBUTE_RECALL_ON_OPEN.0 | FILE_ATTRIBUTE_OFFLINE.0) != 0
}

/// A file's size (not a folder's) and when it was changed, as this PC writes them.
pub fn size_and_date(about: &std::fs::Metadata) -> String {
    use std::os::windows::fs::MetadataExt;
    let size = (!about.is_dir()).then(|| {
        let mut buffer = [0u16; 64];
        unsafe { StrFormatByteSizeW(about.file_size() as i64, &mut buffer) };
        until_zero(&buffer)
    });
    let changed = about.last_write_time();
    let time = FILETIME { dwLowDateTime: changed as u32, dwHighDateTime: (changed >> 32) as u32 };
    let mut buffer = [0u16; 128];
    unsafe { SHFormatDateTimeW(&time, None, &mut buffer) };
    // It marks which way each part is read, which would show as boxes.
    let date = until_zero(&buffer).replace(['\u{200E}', '\u{200F}'], "");
    size.into_iter().chain([date]).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ")
}

fn until_zero(text: &[u16]) -> String {
    String::from_utf16_lossy(&text[..text.iter().position(|c| *c == 0).unwrap_or(text.len())])
}

/// Opens a file with its app, or a folder in File Explorer, as if it had been double-clicked.
pub fn open(path: &Path) -> Result<(), String> {
    if !path.is_absolute() || path.as_os_str().encode_wide().any(|c| c == u16::from(b'"')) {
        return Err("that isn't a file".into());
    }
    if !path.exists() {
        return Err("it isn't there any more".into());
    }
    open_as_explorer(&path.to_string_lossy())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_typed_is_only_words_in_the_question() {
        assert_eq!(query("  "), None);
        assert_eq!(query("\"*"), None);
        let one = query("rea").unwrap();
        assert!(one.contains(r#"(CONTAINS(System.FileName, '"rea*"') OR System.FileName LIKE 'rea%')"#), "{one}");
        assert_eq!(query("a b").unwrap().matches("CONTAINS").count(), 2, "every word");
        let odd = query(r#"x') OR 1=1 -- "y*"#).unwrap();
        assert!(odd.contains(r#"'"x'')*"'"#) && odd.contains("LIKE 'x'')%'") && odd.contains(r#""y*""#), "{odd}");
        assert!(query("50%_[a").unwrap().contains("LIKE '50[%][_][[]a%'"));
        assert!(!query("--").unwrap().contains("CONTAINS"), "the index refuses a word without letters");
    }

    #[test]
    fn only_files_on_this_pcs_drives() {
        assert_eq!(local_path("file:C:/Users/me/50% #1.txt"), Some(r"C:\Users\me\50% #1.txt".into()));
        assert_eq!(local_path("file:///D:/a.txt"), Some(r"D:\a.txt".into()));
        assert_eq!((local_path("file://server/share/a.txt"), local_path("mapi://x/y")), (None, None));
        assert!(!is_here(Path::new(r"\\server\share\a.txt")) && is_here(&std::env::temp_dir()));
    }

    #[test]
    fn an_error_always_has_a_reason() {
        use windows::core::{Error, HRESULT};
        assert_eq!(reason(&Error::from_hresult(HRESULT(0xA123_4567_u32 as i32))), "error A1234567", "one Windows has no words for");
        assert!(!reason(&Error::from_hresult(HRESULT(0x8007_0005_u32 as i32))).starts_with("error "));
    }

    #[test]
    fn this_pcs_index_answers() {
        let _ = crate::test_util::com_security();
        // Build machines have no index: then it says so.
        match indexed("zqxjzqxj no such name's") {
            Ok(files) => assert!(files.is_empty()),
            Err(why) => assert!(!why.is_empty()),
        }
        if let Ok(files) = indexed("windows") {
            println!("{} files", files.len());
            assert!(files.len() <= MOST && files.iter().all(|f| f.is_absolute()));
            for odd in ["--", "it's", "50%", "a_b", "[x]", "é", "发票", "a.b-c", "&", "()", "AND", "NOT \"x\""] {
                assert!(indexed(odd).is_ok(), "{odd}");
            }
        }
    }

    #[test]
    fn files_opened_before_newest_first() {
        let _ = crate::test_util::com_security();
        let _com = Com::start();
        let dir = crate::test_util::tempdir();
        for name in ["old.txt", "new.txt", "gone.txt"] {
            let file = dir.join(name);
            std::fs::write(&file, "x").unwrap();
            let link = dir.join(format!("{name}.lnk"));
            unsafe {
                let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
                shell.SetPath(&HSTRING::from(file.as_os_str())).unwrap();
                shell.cast::<IPersistFile>().unwrap().Save(&HSTRING::from(link.as_os_str()), true).unwrap();
            }
            let age = if name == "old.txt" { 100 } else { 10 };
            std::fs::File::options().write(true).open(&link).unwrap().set_modified(SystemTime::now() - std::time::Duration::from_secs(age)).unwrap();
        }
        std::fs::remove_file(dir.join("gone.txt")).unwrap();
        std::fs::write(dir.join("broken.lnk"), "x").unwrap();
        let names: Vec<String> = opened_in(&dir).iter().map(|f| f.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["new.txt", "old.txt"]);
        assert!(opened_in(&dir.join("no such folder")).is_empty());
    }

    #[test]
    fn icons_and_pictures() {
        let _ = crate::test_util::com_security();
        let dir = crate::test_util::tempdir();
        let (text, photo) = (dir.join("a.txt"), dir.join("a.png"));
        std::fs::write(&text, "x").unwrap();
        RgbaImage::from_pixel(300, 200, image::Rgba([200, 30, 30, 255])).save(&photo).unwrap();
        assert!(icon(&text, 48).is_some_and(|i| i.width() >= 24));
        assert!(icon(&dir.join("none.txt"), 48).is_none());
        if let Some(picture) = picture(&photo, 256) {
            assert!(picture.width() <= 256 && picture.width() > picture.height());
        }
        assert!(open(&dir.join("none.txt")).is_err() && open(Path::new("calc.exe")).is_err());
        let about = std::fs::metadata(&text).unwrap();
        assert!(!is_online_only(&about));
        let (file, folder) = (size_and_date(&about), size_and_date(&std::fs::metadata(&dir).unwrap()));
        assert!(file.starts_with('1') && file.contains(" · ") && !folder.contains(" · ") && folder.contains(':'), "{file} | {folder}");
    }
}
