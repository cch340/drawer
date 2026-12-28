//! The apps in the Start menu, for Drawer's panel: their names, their icons, and opening them.
//!
//! They come from Windows' own list (`shell:AppsFolder`), which has Store apps too. It also has
//! what isn't an app: links to websites, help pages and uninstallers, which are left out.
//!
//! What's opened is opened by Explorer, as if it had been clicked there. Drawer may run with
//! `uiAccess` (see `access`), and an app or a browser it started itself shouldn't get that from it.

use image::RgbaImage;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{PROPERTYKEY, SIZE};
use windows::Win32::Graphics::Gdi::{BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, GetObjectW, HBITMAP, ReleaseDC};
use windows::Win32::System::Com::{
    CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IBindCtx, IDispatch, IServiceProvider,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, ILCreateFromPathW, ILFree, IShellBrowser, IShellDispatch2, IShellFolderViewDual, IShellItem, IShellItem2, IShellItemImageFactory,
    IShellWindows, KF_FLAG_DEFAULT, SHCreateItemFromParsingName, SHGetKnownFolderItem, SHOpenFolderAndSelectItems, SID_STopLevelBrowser, SIGDN, SIGDN_NORMALDISPLAY,
    SIGDN_PARENTRELATIVEPARSING, SIIGBF, SIIGBF_ICONONLY, SVGIO_BACKGROUND, SWC_DESKTOP, SWFO_NEEDDISPATCH, ShellWindows,
};
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow, SHOW_WINDOW_CMD, SW_SHOWNORMAL};
use windows::core::{BSTR, GUID, HSTRING, Interface, PWSTR};

/// `System.Link.TargetParsingPath`: the file a Start menu entry opens.
const TARGET: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xb9b4b3fc_2b51_4a42_b5d8_324146afcf25), pid: 2 };
/// `System.Link.Arguments`.
const ARGUMENTS: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x436f2667_14e2_4feb_b30a_146c53b5b674), pid: 100 };

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    /// Its name in `shell:AppsFolder` (an AppUserModelID). The same from one start to the next.
    pub id: String,
    /// As the Start menu shows it, in the person's language.
    pub name: String,
    /// Its program, for one that isn't from the Store.
    pub path: Option<PathBuf>,
    /// The program's own name (`winword`), when it means this app and not another one too.
    pub program: Option<String>,
}

/// An entry of the list, as Windows gives it.
struct Entry {
    id: String,
    name: String,
    target: String,
    arguments: String,
}

/// COM on this thread, for as long as it's held.
pub(crate) struct Com(bool);

impl Com {
    pub(crate) fn start() -> Com {
        // Fails when the thread has it in another way already, which works too.
        Com(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.is_ok())
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

/// The apps now, by name. Takes a moment: not for the thread that draws.
pub fn list() -> Vec<App> {
    let _com = Com::start();
    let entries = entries().unwrap_or_default();
    let own = std::env::current_exe().ok();
    pick(entries, own.as_deref())
}

fn entries() -> windows::core::Result<Vec<Entry>> {
    let mut list = Vec::new();
    unsafe {
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        let all: IEnumShellItems = folder.BindToHandler(None::<&IBindCtx>, &BHID_EnumItems)?;
        loop {
            let mut next = [None];
            if all.Next(&mut next, None).is_err() {
                break;
            }
            let [Some(item)] = next else { break };
            let (Some(name), Some(id)) = (display_name(&item, SIGDN_NORMALDISPLAY), display_name(&item, SIGDN_PARENTRELATIVEPARSING)) else { continue };
            let more = item.cast::<IShellItem2>().ok();
            let property = |key: &PROPERTYKEY| more.as_ref().and_then(|i| i.GetString(key).ok()).map(|s| take(s)).unwrap_or_default();
            list.push(Entry { id, name, target: property(&TARGET), arguments: property(&ARGUMENTS) });
        }
    }
    Ok(list)
}

fn display_name(item: &IShellItem, kind: SIGDN) -> Option<String> {
    unsafe { item.GetDisplayName(kind).ok().map(|s| take(s)) }.filter(|s| !s.is_empty())
}

/// Text Windows allocated for the caller, which has to free it.
unsafe fn take(text: PWSTR) -> String {
    unsafe {
        let copy = text.to_string().unwrap_or_default();
        CoTaskMemFree(Some(text.0 as *const _));
        copy
    }
}

/// The program a target starts, if it's a file on a drive. (`::{…}` is a part of Windows, and
/// some installers write a whole command line.)
fn program(target: &str) -> Option<&Path> {
    let on_a_drive = target.as_bytes().get(1..3) == Some(b":\\") && target.as_bytes()[0].is_ascii_alphabetic();
    (on_a_drive && !target.contains('"')).then(|| Path::new(target))
}

fn stem(path: &Path) -> Option<String> {
    path.file_stem().map(|s| s.to_string_lossy().to_lowercase())
}

fn is_app(entry: &Entry) -> bool {
    const DOCUMENTS: [&str; 10] = ["html", "htm", "url", "txt", "chm", "pdf", "rtf", "md", "hlp", "xps"];
    let ending = |of: &str| Path::new(of).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let is_link = |of: &str| of.split_once("://").is_some_and(|(scheme, _)| scheme.chars().all(|c| c.is_ascii_alphanumeric()));
    let removes = entry.name.to_lowercase().starts_with("uninstall") || program(&entry.target).and_then(stem).is_some_and(|s| s.starts_with("unins"));
    !(removes || is_link(&entry.id) || is_link(&entry.target) || DOCUMENTS.contains(&ending(&entry.target).as_str()))
}

/// The apps among `entries`, by name. `own`: Drawer itself, which opening again only shows the panel.
fn pick(entries: Vec<Entry>, own: Option<&Path>) -> Vec<App> {
    let own = own.map(|p| p.to_string_lossy().to_lowercase());
    let entries: Vec<Entry> = entries.into_iter().filter(|e| is_app(e) && own.as_ref().is_none_or(|own| e.target.to_lowercase() != *own)).collect();
    let mut shared: HashMap<String, usize> = HashMap::new();
    for stem in entries.iter().filter_map(|e| program(&e.target).and_then(stem)) {
        *shared.entry(stem).or_default() += 1;
    }
    let mut apps: Vec<App> = entries
        .into_iter()
        .map(|e| {
            let path = program(&e.target).map(Path::to_path_buf);
            // "cmd" is Command Prompt, not every entry that starts cmd.exe to do something.
            let program = path.as_deref().and_then(stem).filter(|s| e.arguments.is_empty() || shared[s] == 1);
            App { id: e.id, name: e.name, path, program }
        })
        .collect();
    apps.sort_by_cached_key(|a| (a.name.to_lowercase(), a.id.clone()));
    apps.dedup_by(|a, b| a.id == b.id);
    apps
}

fn parsing_name(id: &str) -> String {
    format!("shell:AppsFolder\\{id}")
}

/// An app's icon, about `size` pixels wide, with its colors multiplied by their alpha. Can take
/// a while: not for the thread that draws.
pub fn icon(id: &str, size: u32) -> Option<RgbaImage> {
    let _com = Com::start();
    image_of(&HSTRING::from(parsing_name(id)), size, SIIGBF_ICONONLY)
}

/// The image Windows has of something, by its name for Windows (a file's path).
pub(crate) fn image_of(name: &HSTRING, size: u32, kind: SIIGBF) -> Option<RgbaImage> {
    unsafe {
        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(name, None::<&IBindCtx>).ok()?;
        let bitmap = factory.GetImage(SIZE { cx: size as i32, cy: size as i32 }, kind).ok()?;
        let image = pixels(bitmap);
        let _ = DeleteObject(bitmap.into());
        image
    }
}

unsafe fn pixels(bitmap: HBITMAP) -> Option<RgbaImage> {
    unsafe {
        let mut about = BITMAP::default();
        if GetObjectW(bitmap.into(), std::mem::size_of::<BITMAP>() as i32, Some(&mut about as *mut _ as *mut _)) == 0 {
            return None;
        }
        let (w, h) = (about.bmWidth, about.bmHeight.abs());
        if !(1..=1024).contains(&w) || !(1..=1024).contains(&h) {
            return None;
        }
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // the top row first
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut data = vec![0u8; (w * h * 4) as usize];
        let screen = GetDC(None);
        let rows = GetDIBits(screen, bitmap, 0, h as u32, Some(data.as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, screen);
        if rows != h {
            return None;
        }
        // An old icon without alpha says 0 everywhere.
        let opaque = data.as_chunks::<4>().0.iter().all(|p| p[3] == 0);
        for p in data.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
            if opaque {
                p[3] = 255;
            }
        }
        RgbaImage::from_raw(w as u32, h as u32, data)
    }
}

/// Lets what's opened next come to the front. Only works while this app is in front itself, so
/// call it before closing the window something was chosen in.
pub fn let_others_come_forward() {
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
}

/// Opens an app from [`list`]. Can take a while: not for the thread that draws.
pub fn open(id: &str) -> Result<(), String> {
    open_as_explorer(&parsing_name(id))
}

/// Opens a web address in the default browser. Can take a while.
pub fn open_address(url: &str) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) || url.contains(['"', ' ']) {
        return Err("that isn't a web address".into());
    }
    open_as_explorer(url)
}

pub(crate) fn open_as_explorer(what: &str) -> Result<(), String> {
    let _com = Com::start();
    // Without Explorer's desktop (another shell, or it's restarting), Drawer does it itself.
    through_explorer(what, "", SW_SHOWNORMAL).or_else(|_| crate::access::start(Path::new(what), ""))
}

/// Has the Explorer that shows the desktop open `what`.
fn through_explorer(what: &str, arguments: &str, show: SHOW_WINDOW_CMD) -> windows::core::Result<()> {
    unsafe {
        let shown: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        let mut hwnd = 0;
        // 0: CSIDL_DESKTOP.
        let desktop = shown.FindWindowSW(&VARIANT::from(0i32), &VARIANT::default(), SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH)?;
        let browser: IShellBrowser = desktop.cast::<IServiceProvider>()?.QueryService(&SID_STopLevelBrowser)?;
        let behind: IDispatch = browser.QueryActiveShellView()?.GetItemObject(SVGIO_BACKGROUND)?;
        let shell: IShellDispatch2 = behind.cast::<IShellFolderViewDual>()?.Application()?.cast()?;
        let none = VARIANT::default();
        shell.ShellExecute(&BSTR::from(what), &VARIANT::from(BSTR::from(arguments)), &none, &none, &VARIANT::from(show.0))
    }
}

/// Shows a file in its folder, selected. Can take a while.
pub fn show_in_folder(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err("it isn't there any more".into());
    }
    let _com = Com::start();
    unsafe {
        let list = ILCreateFromPathW(&HSTRING::from(path.as_os_str()));
        if list.is_null() {
            return Err("Windows can't find it".into());
        }
        let result = SHOpenFolderAndSelectItems(list, None, 0).map_err(|e| e.message());
        ILFree(Some(list));
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

    fn entry(name: &str, id: &str, target: &str, arguments: &str) -> Entry {
        Entry { id: id.into(), name: name.into(), target: target.into(), arguments: arguments.into() }
    }

    #[test]
    fn only_apps_are_kept() {
        let list = vec![
            entry("Word", "Microsoft.Office.WINWORD.EXE.15", r"C:\Office\WINWORD.EXE", ""),
            entry("Calculator", "Calc_8wekyb3d8bbwe!App", "", ""),
            entry("Control Panel", "Microsoft.Windows.ControlPanel", "::{5399E694-6CE5-4D6C-8FCE-1D8870FDCBA0}", ""),
            entry("Services", r"{1AC1}\services.msc", r"C:\WINDOWS\system32\services.msc", ""),
            entry("Command Prompt", r"{1AC1}\cmd.exe", r"C:\WINDOWS\system32\cmd.exe", ""),
            entry("Build tools", "tools", r"C:\WINDOWS\system32\cmd.exe", "/k vars.bat"),
            entry("Edge", "MSEdge", r"C:\Edge\msedge.exe", "--from-start"),
            entry("Quoted", "quoted", r#""C:\WINDOWS\cmd.exe" "/K" x"#, ""),
            entry("Python help", "https://docs.python.org/", "https://docs.python.org/", ""),
            entry("Tool on the web", "web", r"C:\Tool\Tool.url", ""),
            entry("Manual", "manual", r"C:\Tool\Manual.CHM", ""),
            entry("Uninstall Tool", "a", r"C:\Tool\remove.exe", ""),
            entry("Tool entfernen", "b", r"C:\Tool\unins000.exe", ""),
            entry("Drawer", "drawer", r"C:\Program Files\Drawer\Drawer.exe", ""),
        ];
        let apps = pick(list, Some(Path::new(r"c:\program files\drawer\Drawer.exe")));
        let names: Vec<&str> = apps.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["Build tools", "Calculator", "Command Prompt", "Control Panel", "Edge", "Quoted", "Services", "Word"]);
        let programs: Vec<Option<&str>> = apps.iter().map(|a| a.program.as_deref()).collect();
        assert_eq!(programs, [None, None, Some("cmd"), None, Some("msedge"), None, Some("services"), Some("winword")]);
        assert_eq!(apps[5].path, None, "a command line is no file");
    }

    #[test]
    fn this_pcs_apps() {
        let _ = crate::test_util::com_security();
        let apps = list();
        assert!(!apps.is_empty());
        let mut ids: Vec<&String> = apps.iter().map(|a| &a.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), apps.len(), "each once");
        assert!(apps.iter().all(|a| !a.name.is_empty() && !a.id.contains("://")));
        let explorer = apps.iter().find(|a| a.id == "Microsoft.Windows.Explorer").expect("every PC has File Explorer");
        let icon = icon(&explorer.id, 48).expect("its icon");
        assert!(icon.width() >= 24 && icon.pixels().any(|p| p.0[3] > 0), "{}", icon.width());
        assert!(super::icon("No.Such.App", 48).is_none());
    }

    #[test]
    fn explorer_opens_things_for_us() {
        let _ = crate::test_util::com_security();
        // Hidden, and all it does is make an empty file.
        let dir = crate::test_util::tempdir();
        let made = dir.join("made.txt");
        let _com = Com::start();
        let system = crate::access::system_dir().expect("the system folder");
        // No desktop (some build machines): `open_as_explorer` then starts it itself.
        if through_explorer(&system.join("fsutil.exe").to_string_lossy(), &format!("file createnew \"{}\" 0", made.display()), SW_HIDE).is_ok() {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while !made.exists() && std::time::Instant::now() < end {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            assert!(made.exists(), "Explorer ran it");
        }
    }

    #[test]
    fn only_web_addresses_are_opened_as_one() {
        let _ = crate::test_util::com_security();
        for bad in ["file:///C:/x", "calc.exe", "ms-settings:", "https://a.b/\" --flag", "javascript:alert(1)"] {
            assert!(open_address(bad).is_err(), "{bad}");
        }
        assert!(show_in_folder(Path::new(r"C:\no such folder\x.exe")).is_err());
    }
}
