//! "Edit with TizoEditor" in the first page of the Windows 11 right-click menu. Windows only takes such an entry from a
//! packaged program, as a small COM object. All it does is start tizo-editor.exe, found beside this file.
#![allow(non_snake_case)]
use std::{ffi::c_void, os::windows::ffi::OsStringExt, path::PathBuf, process::Command};
use windows::{
    core::{implement, Interface, IUnknown, Result, GUID, HRESULT, PWSTR},
    Win32::{
        Foundation::{BOOL, CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_NOTIMPL, E_POINTER, HMODULE, S_FALSE},
        System::{
            Com::{CoTaskMemFree, IBindCtx, IClassFactory, IClassFactory_Impl},
            LibraryLoader::{GetModuleFileNameW, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT},
        },
        UI::Shell::{IEnumExplorerCommand, IExplorerCommand, IExplorerCommand_Impl, IShellItemArray, SHStrDupW, ECF_DEFAULT, ECS_ENABLED, SIGDN_FILESYSPATH},
    },
};

/// The same number as in AppxManifest.xml.
pub const CLASS: GUID = GUID::from_u128(0x6b1e2c5a_9d3f_4c7b_8a11_5e0f2a7d94c3);

fn editor() -> PathBuf {
    let mut module = HMODULE::default();
    let mut name = [0u16; 1024];
    let length = unsafe {
        let here = editor as *const () as *const u16;
        if GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, windows::core::PCWSTR(here), &mut module).is_err() {
            return PathBuf::new();
        }
        GetModuleFileNameW(module, &mut name) as usize
    };
    PathBuf::from(std::ffi::OsString::from_wide(&name[..length])).with_file_name("tizo-editor.exe")
}

fn text(value: &str) -> Result<PWSTR> {
    let wide: Vec<u16> = value.encode_utf16().chain([0]).collect();
    unsafe { SHStrDupW(windows::core::PCWSTR(wide.as_ptr())) }
}

#[implement(IExplorerCommand)]
struct Edit;

impl IExplorerCommand_Impl for Edit_Impl {
    fn GetTitle(&self, _: Option<&IShellItemArray>) -> Result<PWSTR> {
        text("Edit with TizoEditor")
    }
    fn GetIcon(&self, _: Option<&IShellItemArray>) -> Result<PWSTR> {
        text(&format!("{},0", editor().display()))
    }
    fn GetToolTip(&self, _: Option<&IShellItemArray>) -> Result<PWSTR> {
        Err(E_NOTIMPL.into())
    }
    fn GetCanonicalName(&self) -> Result<GUID> {
        Ok(CLASS)
    }
    fn GetState(&self, _: Option<&IShellItemArray>, _: BOOL) -> Result<u32> {
        Ok(ECS_ENABLED.0 as u32)
    }
    fn Invoke(&self, items: Option<&IShellItemArray>, _: Option<&IBindCtx>) -> Result<()> {
        let Some(items) = items else { return Ok(()) };
        // one window per file, and not a flood of them
        for i in 0..unsafe { items.GetCount()? }.min(5) {
            let path = unsafe {
                let name = items.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH)?;
                let path = std::ffi::OsString::from_wide(name.as_wide());
                CoTaskMemFree(Some(name.0 as *const c_void));
                path
            };
            let _ = Command::new(editor()).arg(path).spawn();
        }
        Ok(())
    }
    fn GetFlags(&self) -> Result<u32> {
        Ok(ECF_DEFAULT.0 as u32)
    }
    fn EnumSubCommands(&self) -> Result<IEnumExplorerCommand> {
        Err(E_NOTIMPL.into())
    }
}

#[implement(IClassFactory)]
struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Option<&IUnknown>, wanted: *const GUID, out: *mut *mut c_void) -> Result<()> {
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let command: IExplorerCommand = Edit.into();
        unsafe { command.query(wanted, out).ok() }
    }
    fn LockServer(&self, _: BOOL) -> Result<()> {
        Ok(())
    }
}

/// # Safety
/// Called by COM with valid pointers.
#[no_mangle]
pub unsafe extern "system" fn DllGetClassObject(class: *const GUID, wanted: *const GUID, out: *mut *mut c_void) -> HRESULT {
    if class.is_null() || wanted.is_null() || out.is_null() {
        return E_POINTER;
    }
    *out = std::ptr::null_mut();
    if *class != CLASS {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    let factory: IClassFactory = Factory.into();
    factory.query(wanted, out)
}

#[no_mangle]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    // the surrogate process that holds this ends on its own
    S_FALSE
}
