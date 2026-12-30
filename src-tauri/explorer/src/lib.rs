// Apartment-threaded Explorer commands. Never load the SVN runtime into Explorer.
mod overlay;
mod selection;
use selection::*;
use std::{
    cell::RefCell,
    ffi::c_void,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Globalization::GetUserDefaultUILanguage,
        System::{Com::*, LibraryLoader::*, Ole::*},
        UI::Shell::*,
    },
};

const BASE: u128 = 0x7910b70a_56cf_41b8_aac2_65679fa14100;
const VIEWS: [&str; 11] = [
    "menu",
    "update",
    "commit",
    "workspace",
    "log",
    "diff",
    "revert",
    "add",
    "cleanup",
    "properties",
    "checkout",
];
const LABELS: [[&str; 11]; 5] = [
    [
        "StoneSVN",
        "SVN Update…",
        "SVN Commit…",
        "Open in StoneSVN",
        "SVN Timeline",
        "Show diff",
        "Revert…",
        "Add…",
        "Cleanup…",
        "Properties",
        "SVN Checkout…",
    ],
    [
        "StoneSVN",
        "SVN 更新…",
        "SVN 提交…",
        "在 StoneSVN 中打开",
        "SVN 时间线",
        "查看差异",
        "还原…",
        "添加…",
        "清理…",
        "属性",
        "SVN 检出…",
    ],
    [
        "StoneSVN",
        "SVN 更新…",
        "SVN 提交…",
        "在 StoneSVN 中開啟",
        "SVN 時間軸",
        "檢視差異",
        "還原…",
        "新增…",
        "清理…",
        "屬性",
        "SVN 取出…",
    ],
    [
        "StoneSVN",
        "SVN 更新…",
        "SVN コミット…",
        "StoneSVN で開く",
        "SVN タイムライン",
        "差分を表示",
        "元に戻す…",
        "追加…",
        "クリーンアップ…",
        "プロパティ",
        "SVN チェックアウト…",
    ],
    [
        "StoneSVN",
        "SVN 업데이트…",
        "SVN 커밋…",
        "StoneSVN에서 열기",
        "SVN 타임라인",
        "차이 보기",
        "되돌리기…",
        "추가…",
        "정리…",
        "속성",
        "SVN 체크아웃…",
    ],
];

fn status_hint() -> Option<String> {
    let file = hint_path()?;
    let meta = file.metadata().ok()?;
    if meta.len() > 262144 || meta.modified().ok()?.elapsed().ok()?.as_secs() > 15 {
        return None;
    }
    std::fs::read_to_string(file).ok()
}

fn executable() -> Result<PathBuf> {
    unsafe {
        let mut module = HMODULE::default();
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(DllGetClassObject as *const () as *const u16),
            &mut module,
        )?;
        let mut buf = vec![0; 32768];
        let n = GetModuleFileNameW(Some(module), &mut buf) as usize;
        if n == 0 || n >= buf.len() {
            return Err(E_FAIL.into());
        }
        let mut path =
            PathBuf::from(String::from_utf16(&buf[..n]).map_err(|_| Error::from(E_FAIL))?);
        path.pop(); // explorer/stonesvn_explorer.dll
        path.set_file_name("StoneSVN.exe");
        Ok(path)
    }
}

fn file_path(item: IShellItem) -> Result<PathBuf> {
    unsafe {
        let name = item.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = name.to_string();
        CoTaskMemFree(Some(name.0.cast()));
        path.map(PathBuf::from).map_err(|_| E_INVALIDARG.into())
    }
}

static LIVE: AtomicUsize = AtomicUsize::new(0);
struct Lease;
impl Lease {
    fn new() -> Self {
        LIVE.fetch_add(1, Ordering::SeqCst);
        Self
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        LIVE.fetch_sub(1, Ordering::SeqCst);
    }
}

#[implement(IExplorerCommand, IExplorerCommandState, IObjectWithSite)]
struct Menu {
    _lease: Lease,
    id: usize,
    site: RefCell<Option<IUnknown>>,
}
impl Menu {
    fn create(id: usize) -> IExplorerCommand {
        Self {
            _lease: Lease::new(),
            id,
            site: RefCell::new(None),
        }
        .into()
    }
    fn paths(&self, items: Ref<IShellItemArray>) -> Result<Vec<PathBuf>> {
        unsafe {
            if let Some(items) = items.as_ref() {
                let count = items.GetCount()?;
                if count > 0 {
                    return (0..count).map(|i| file_path(items.GetItemAt(i)?)).collect();
                }
            }
            // Directory background commands receive a site instead of a selection.
            let site = self.site.borrow().clone().ok_or(Error::from(E_FAIL))?;
            let view: IFolderView =
                IUnknown_QueryService(&site, &IFolderView::IID).or_else(|_| {
                    let browser: IShellBrowser =
                        IUnknown_QueryService(&site, &SID_STopLevelBrowser)?;
                    browser.QueryActiveShellView()?.cast()
                })?;
            let folder: IPersistFolder2 = view.GetFolder()?;
            let pidl = folder.GetCurFolder()?;
            let item = SHCreateItemFromIDList(pidl);
            CoTaskMemFree(Some(pidl.cast()));
            Ok(vec![file_path(item?)?])
        }
    }
}
impl IObjectWithSite_Impl for Menu_Impl {
    fn SetSite(&self, site: Ref<IUnknown>) -> Result<()> {
        self.site.replace(site.cloned());
        Ok(())
    }
    fn GetSite(&self, iid: *const GUID, out: *mut *mut c_void) -> Result<()> {
        let site = self.site.borrow().clone().ok_or(Error::from(E_FAIL))?;
        unsafe { site.query(iid, out).ok() }
    }
}
impl IExplorerCommand_Impl for Menu_Impl {
    fn GetTitle(&self, _: Ref<IShellItemArray>) -> Result<PWSTR> {
        let lang = unsafe { GetUserDefaultUILanguage() };
        let row = match lang {
            0x404 | 0xc04 | 0x1404 => 2,
            _ if lang & 1023 == 4 => 1,
            0x411 => 3,
            0x412 => 4,
            _ => 0,
        };
        unsafe { SHStrDupW(&HSTRING::from(LABELS[row][self.id])) }
    }
    fn GetToolTip(&self, _: Ref<IShellItemArray>) -> Result<PWSTR> {
        Err(E_NOTIMPL.into())
    }
    fn GetIcon(&self, _: Ref<IShellItemArray>) -> Result<PWSTR> {
        let filename = if self.id == 0 {
            "StoneSVN"
        } else {
            VIEWS[self.id]
        };
        let icon = executable()?
            .with_file_name("explorer")
            .join(format!("{filename}.ico"));
        unsafe { SHStrDupW(&HSTRING::from(format!("{},0", icon.display()))) }
    }
    fn GetCanonicalName(&self) -> Result<GUID> {
        Ok(GUID::from_u128(BASE + self.id as u128))
    }
    fn GetFlags(&self) -> Result<u32> {
        Ok(0)
    }
    fn GetState(&self, items: Ref<IShellItemArray>, slow: BOOL) -> Result<u32> {
        IExplorerCommandState_Impl::GetState(self, items, slow)
    }
    fn Invoke(&self, items: Ref<IShellItemArray>, _: Ref<IBindCtx>) -> Result<()> {
        if self.id == 0 || disabled_marker().is_some_and(|p| p.exists()) {
            return Err(E_FAIL.into());
        }
        let paths = self.paths(items)?;
        std::process::Command::new(executable()?)
            .args(["--explorer", VIEWS[self.id]])
            .args(paths)
            .spawn()
            .map_err(|_| Error::from_thread())?;
        Ok(())
    }
    fn EnumSubCommands(&self) -> Result<IEnumExplorerCommand> {
        Err(E_NOTIMPL.into())
    }
}
impl IExplorerCommandState_Impl for Menu_Impl {
    fn GetState(&self, items: Ref<IShellItemArray>, slow: BOOL) -> Result<u32> {
        if disabled_marker().is_some_and(|p| p.exists()) {
            return Ok(ECS_HIDDEN.0 as u32);
        }
        if !slow.as_bool() {
            return Err(HRESULT(0x8000000a_u32 as i32).into());
        }
        let Ok(paths) = self.paths(items) else {
            // A static cascade can be evaluated before Explorer attaches its site.
            // Its individual verbs still require and validate their own targets.
            return Ok(if self.id == 0 {
                ECS_ENABLED
            } else {
                ECS_HIDDEN
            }
            .0 as u32);
        };
        let view = if self.id == 0 {
            "workspace"
        } else {
            VIEWS[self.id]
        };
        let visible = paths.first().is_some_and(|p| {
            valid(p)
                && applicable(view, working_copy(p).is_some(), p.is_dir(), paths.len())
                && (!matches!(view, "add" | "revert")
                    || status_hint().is_none_or(|snapshot| suggested(view, &paths, &snapshot)))
        });
        Ok(if visible { ECS_ENABLED } else { ECS_HIDDEN }.0 as u32)
    }
}
#[implement(IClassFactory)]
struct Factory {
    _lease: Lease,
    class: usize,
}
impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<IUnknown>,
        iid: *const GUID,
        out: *mut *mut c_void,
    ) -> Result<()> {
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        if self.class >= VIEWS.len() {
            let handler = overlay::Overlay::create(self.class - VIEWS.len());
            unsafe { handler.query(iid, out).ok() }
        } else {
            let menu = Menu::create(self.class);
            unsafe { menu.query(iid, out).ok() }
        }
    }
    fn LockServer(&self, lock: BOOL) -> Result<()> {
        if lock.as_bool() {
            LIVE.fetch_add(1, Ordering::SeqCst);
        } else {
            LIVE.fetch_sub(1, Ordering::SeqCst);
        }
        Ok(())
    }
}
#[no_mangle]
unsafe extern "system" fn DllGetClassObject(
    clsid: *const GUID,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    if clsid.is_null() || iid.is_null() || out.is_null() {
        return E_POINTER;
    }
    *out = std::ptr::null_mut();
    let Some(class) =
        (0..VIEWS.len() + overlay::COUNT).find(|i| *clsid == GUID::from_u128(BASE + *i as u128))
    else {
        return CLASS_E_CLASSNOTAVAILABLE;
    };
    let factory: IClassFactory = Factory {
        _lease: Lease::new(),
        class,
    }
    .into();
    factory.query(iid, out)
}
#[no_mangle]
extern "system" fn DllCanUnloadNow() -> HRESULT {
    if LIVE.load(Ordering::SeqCst) == 0 {
        S_OK
    } else {
        S_FALSE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registered_commands_expose_state_and_unique_ids() -> Result<()> {
        unsafe {
            for id in 0..VIEWS.len() {
                let mut raw = std::ptr::null_mut();
                let clsid = GUID::from_u128(BASE + id as u128);
                DllGetClassObject(&clsid, &IClassFactory::IID, &mut raw).ok()?;
                let factory = IClassFactory::from_raw(raw);
                let menu: IExplorerCommand = factory.CreateInstance(None)?;
                let _: IExplorerCommandState = menu.cast()?;
                assert_eq!(menu.GetCanonicalName()?, clsid);
                assert_eq!(menu.GetFlags()?, 0);
            }
            assert_eq!(DllCanUnloadNow(), S_OK);
        }
        Ok(())
    }
}
