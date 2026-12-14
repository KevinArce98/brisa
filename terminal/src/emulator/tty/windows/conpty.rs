use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Error};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::FromRawHandle;
use std::{mem, ptr};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, S_OK};
use windows_sys::Win32::System::Console::{
    COORD, ClosePseudoConsole, CreatePseudoConsole, HPCON, ResizePseudoConsole,
};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_APPLICATION_DIR, LoadLibraryExW};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CREATE_UNICODE_ENVIRONMENT, CreateProcessW, EXTENDED_STARTUPINFO_PRESENT, InitializeProcThreadAttributeList,
    PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOEXW, STARTUPINFOW,
    UpdateProcThreadAttribute,
};
use windows_sys::core::{HRESULT, PWSTR};
use windows_sys::{s, w};

use super::blocking::{UnblockedReader, UnblockedWriter};
use super::child::ChildExitWatcher;
use super::{Pty, command_line, wide};
use crate::emulator::{Command, GridSize};

const PIPE_CAPACITY: usize = 0x10_0000;

type CreateFunction = unsafe extern "system" fn(COORD, HANDLE, HANDLE, u32, *mut HPCON) -> HRESULT;
type ResizeFunction = unsafe extern "system" fn(HPCON, COORD) -> HRESULT;
type CloseFunction = unsafe extern "system" fn(HPCON);

struct ConptyApi {
    create: CreateFunction,
    resize: ResizeFunction,
    close: CloseFunction,
}

impl ConptyApi {
    fn new() -> Self {
        Self::bundled().unwrap_or(Self {
            create: CreatePseudoConsole,
            resize: ResizePseudoConsole,
            close: ClosePseudoConsole,
        })
    }

    fn bundled() -> Option<Self> {
        type Loaded = unsafe extern "system" fn() -> isize;
        unsafe {
            let module = LoadLibraryExW(w!("conpty.dll"), ptr::null_mut(), LOAD_LIBRARY_SEARCH_APPLICATION_DIR);
            if module.is_null() {
                return None;
            }
            let create = GetProcAddress(module, s!("CreatePseudoConsole"))?;
            let resize = GetProcAddress(module, s!("ResizePseudoConsole"))?;
            let close = GetProcAddress(module, s!("ClosePseudoConsole"))?;
            Some(Self {
                create: mem::transmute::<Loaded, CreateFunction>(create),
                resize: mem::transmute::<Loaded, ResizeFunction>(resize),
                close: mem::transmute::<Loaded, CloseFunction>(close),
            })
        }
    }
}

pub struct Conpty {
    handle: HPCON,
    api: ConptyApi,
}

unsafe impl Send for Conpty {}

impl Conpty {
    pub fn resize(&mut self, size: GridSize) {
        unsafe { (self.api.resize)(self.handle, coordinates(size)) };
    }
}

impl Drop for Conpty {
    fn drop(&mut self) {
        unsafe { (self.api.close)(self.handle) }
    }
}

fn coordinates(size: GridSize) -> COORD {
    COORD { X: size.columns as i16, Y: size.lines as i16 }
}

fn pipe() -> io::Result<(HANDLE, HANDLE)> {
    let (mut read, mut write): (HANDLE, HANDLE) = (ptr::null_mut(), ptr::null_mut());
    if unsafe { CreatePipe(&mut read, &mut write, ptr::null(), 0) } == 0 {
        return Err(Error::last_os_error());
    }
    Ok((read, write))
}

pub fn new(command: &Command, size: GridSize, _window_id: u64) -> io::Result<Pty> {
    let api = ConptyApi::new();
    let (output_read, output_write) = pipe()?;
    let (input_read, input_write) = pipe()?;
    let mut handle: HPCON = 0;
    let result = unsafe { (api.create)(coordinates(size), input_read, output_write, 0, &mut handle) };
    unsafe {
        CloseHandle(input_read);
        CloseHandle(output_write);
    }
    let output = unsafe { File::from_raw_handle(output_read) };
    let input = unsafe { File::from_raw_handle(input_write) };
    if result != S_OK {
        return Err(Error::from_raw_os_error(result));
    }
    let conpty = Conpty { handle, api };

    let mut startup: STARTUPINFOEXW = unsafe { mem::zeroed() };
    startup.StartupInfo.cb = mem::size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.dwFlags |= STARTF_USESTDHANDLES;
    let mut size_needed: usize = 0;
    unsafe { InitializeProcThreadAttributeList(ptr::null_mut(), 1, 0, &mut size_needed) };
    let mut attributes = vec![0u8; size_needed].into_boxed_slice();
    startup.lpAttributeList = attributes.as_mut_ptr() as _;
    if unsafe { InitializeProcThreadAttributeList(startup.lpAttributeList, 1, 0, &mut size_needed) } == 0 {
        return Err(Error::last_os_error());
    }
    let attached = unsafe {
        UpdateProcThreadAttribute(
            startup.lpAttributeList,
            0,
            PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
            conpty.handle as *mut std::ffi::c_void,
            mem::size_of::<HPCON>(),
            ptr::null_mut(),
            ptr::null_mut(),
        )
    };
    if attached == 0 {
        return Err(Error::last_os_error());
    }

    let mut line = wide(&command_line(command));
    let directory = command.working_directory.as_ref().map(wide);
    let environment = environment_block(&command.env);
    let mut flags = EXTENDED_STARTUPINFO_PRESENT;
    if environment.is_some() {
        flags |= CREATE_UNICODE_ENVIRONMENT;
    }
    let mut process: PROCESS_INFORMATION = unsafe { mem::zeroed() };
    let created = unsafe {
        CreateProcessW(
            ptr::null(),
            line.as_mut_ptr() as PWSTR,
            ptr::null_mut(),
            ptr::null_mut(),
            0,
            flags,
            environment.as_ref().map_or(ptr::null_mut(), |block| block.as_ptr() as *mut std::ffi::c_void),
            directory.as_ref().map_or(ptr::null(), |directory| directory.as_ptr()),
            &mut startup.StartupInfo as *mut STARTUPINFOW,
            &mut process,
        )
    };
    if created == 0 {
        return Err(Error::last_os_error());
    }
    unsafe { CloseHandle(process.hThread) };

    Ok(Pty {
        conpty,
        output: UnblockedReader::new(output, PIPE_CAPACITY),
        input: UnblockedWriter::new(input, PIPE_CAPACITY),
        child_watcher: ChildExitWatcher::new(process.hProcess)?,
    })
}

fn environment_block(custom: &HashMap<String, String>) -> Option<Vec<u16>> {
    if custom.is_empty() {
        return None;
    }
    let mut block = Vec::new();
    let mut seen = HashSet::new();
    let mut add = |key: &OsStr, value: &OsStr| {
        if seen.insert(key.to_ascii_uppercase()) {
            block.extend(key.encode_wide());
            block.push('=' as u16);
            block.extend(value.encode_wide());
            block.push(0);
        }
    };
    for (key, value) in custom {
        add(OsStr::new(key), OsStr::new(value));
    }
    for (key, value) in std::env::vars_os() {
        add(&key, &value);
    }
    block.push(0);
    Some(block)
}
