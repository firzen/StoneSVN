// Apartment-threaded Explorer commands. Never load the SVN runtime into Explorer.
mod selection;
use selection::*;
use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    path::PathBuf,
    rc::Rc,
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

// Explorer can query children with no item array and without retrying E_PENDING.
#[derive(Default)]
struct MenuSelection {
    paths: Vec<PathBuf>,
    enabled: [bool; VIEWS.len()],
}

impl MenuSelection {
    fn new(paths: Vec<PathBuf>) -> Self {
        let mut enabled = [false; VIEWS.len()];
        if let Some(first) = paths.first().filter(|path| valid(path)) {
            let svn = working_copy(first).is_some();
            let directory = first.is_dir();
            let hint = svn.then(status_hint).flatten();
            for (id, view) in VIEWS.iter().enumerate() {
                let view = if id == 0 { "workspace" } else { view };
                enabled[id] = applicable(view, svn, directory, paths.len())
                    && (!matches!(view, "add" | "revert")
                        || hint
                            .as_ref()
                            .is_none_or(|snapshot| suggested(view, &paths, snapshot)));
            }
        }
        Self { paths, enabled }
    }
}

#[implement(IExplorerCommand, IObjectWithSite)]
struct Menu {
    _lease: Lease,
    id: usize,
    site: RefCell<Option<IUnknown>>,
    selection: Rc<RefCell<MenuSelection>>,
}
impl Menu {
    fn create(
        id: usize,
        site: Option<IUnknown>,
        selection: Rc<RefCell<MenuSelection>>,
    ) -> IExplorerCommand {
        Self {
            _lease: Lease::new(),
            id,
            site: RefCell::new(site),
            selection,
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
        if self.id == 0 {
            self.selection.replace(MenuSelection::default());
        }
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
        Ok(if self.id == 0 {
            ECF_HASSUBCOMMANDS.0 as u32
        } else {
            0
        })
    }
    fn GetState(&self, items: Ref<IShellItemArray>, slow: BOOL) -> Result<u32> {
        if disabled_marker().is_some_and(|p| p.exists()) {
            return Ok(ECS_HIDDEN.0 as u32);
        }
        let visible = if self.id >= 3 {
            self.selection.borrow().enabled[self.id]
        } else {
            if !slow.as_bool() {
                return Err(HRESULT(0x8000000a_u32 as i32).into());
            }
            let selection = MenuSelection::new(self.paths(items).unwrap_or_default());
            let visible = selection.enabled[self.id];
            if self.id == 0 {
                self.selection.replace(selection);
            }
            visible
        };
        Ok(if visible { ECS_ENABLED } else { ECS_HIDDEN }.0 as u32)
    }
    fn Invoke(&self, items: Ref<IShellItemArray>, _: Ref<IBindCtx>) -> Result<()> {
        if self.id == 0 {
            return Err(E_NOTIMPL.into());
        }
        let paths = if self.id >= 3 {
            let selection = self.selection.borrow();
            if !selection.enabled[self.id] {
                return Err(E_FAIL.into());
            }
            selection.paths.clone()
        } else {
            self.paths(items)?
        };
        std::process::Command::new(executable()?)
            .args(["--explorer", VIEWS[self.id]])
            .args(paths)
            .spawn()
            .map_err(|_| Error::from_thread())?;
        Ok(())
    }
    fn EnumSubCommands(&self) -> Result<IEnumExplorerCommand> {
        if self.id != 0 {
            return Err(E_NOTIMPL.into());
        }
        Ok(Commands {
            _lease: Lease::new(),
            next: Cell::new(3),
            site: self.site.borrow().clone(),
            selection: self.selection.clone(),
        }
        .into())
    }
}
#[implement(IEnumExplorerCommand)]
struct Commands {
    _lease: Lease,
    next: Cell<usize>,
    site: Option<IUnknown>,
    selection: Rc<RefCell<MenuSelection>>,
}
impl IEnumExplorerCommand_Impl for Commands_Impl {
    fn Next(&self, n: u32, out: *mut Option<IExplorerCommand>, fetched: *mut u32) -> HRESULT {
        if out.is_null() || (n != 1 && fetched.is_null()) {
            return E_POINTER;
        }
        let count = (n as usize).min(VIEWS.len() - self.next.get());
        unsafe {
            for i in 0..count {
                out.add(i).write(Some(Menu::create(
                    self.next.get() + i,
                    self.site.clone(),
                    self.selection.clone(),
                )));
            }
            if !fetched.is_null() {
                *fetched = count as u32;
            }
        }
        self.next.set(self.next.get() + count);
        if count == n as usize {
            S_OK
        } else {
            S_FALSE
        }
    }
    fn Skip(&self, n: u32) -> Result<()> {
        self.next
            .set((self.next.get() + n as usize).min(VIEWS.len()));
        Ok(())
    }
    fn Reset(&self) -> Result<()> {
        self.next.set(3);
        Ok(())
    }
    fn Clone(&self) -> Result<IEnumExplorerCommand> {
        Ok(Commands {
            _lease: Lease::new(),
            next: self.next.clone(),
            site: self.site.clone(),
            selection: self.selection.clone(),
        }
        .into())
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
        let menu = Menu::create(self.class, None, Rc::default());
        unsafe { menu.query(iid, out).ok() }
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
    let Some(class) = (0..3).find(|i| *clsid == GUID::from_u128(BASE + *i as u128)) else {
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

    fn submenu_uses_parent_state_without_item_array() -> Result<()> {
        let selection = Rc::new(RefCell::new(MenuSelection::default()));
        let child = Menu::create(3, None, selection.clone());
        selection.borrow_mut().enabled[3] = true;
        unsafe {
            if !disabled_marker().is_some_and(|path| path.exists()) {
                assert_eq!(child.GetState(None, false)?, ECS_ENABLED.0 as u32);
            }
            selection.borrow_mut().enabled[3] = false;
            assert_eq!(child.GetState(None, false)?, ECS_HIDDEN.0 as u32);
        }
        Ok(())
    }

    #[test]
    fn classic_classes_and_submenu() -> Result<()> {
        submenu_uses_parent_state_without_item_array()?;
        unsafe {
            for id in 0..3 {
                let mut raw = std::ptr::null_mut();
                DllGetClassObject(&GUID::from_u128(BASE + id), &IClassFactory::IID, &mut raw)
                    .ok()?;
                let factory = IClassFactory::from_raw(raw);
                let menu: IExplorerCommand = factory.CreateInstance(None)?;
                assert_eq!(menu.GetCanonicalName()?, GUID::from_u128(BASE + id));
                if id != 0 {
                    assert_eq!(menu.GetFlags()?, 0);
                    continue;
                }
                let commands = menu.EnumSubCommands()?;
                for index in 3..VIEWS.len() {
                    let mut items = [None];
                    assert_eq!(commands.Next(&mut items, None), S_OK);
                    let command = items[0].take().unwrap();
                    assert_eq!(
                        command.GetCanonicalName()?,
                        GUID::from_u128(BASE + index as u128)
                    );
                }
                assert_eq!(commands.Next(&mut [None], None), S_FALSE);
                commands.Reset()?;
                assert_eq!(commands.Next(&mut [None], None), S_OK);
            }
            assert_eq!(DllCanUnloadNow(), S_OK);
        }
        Ok(())
    }
}
