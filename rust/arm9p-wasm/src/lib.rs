//! Thin wasm C-ABI shim around `arm9p`.
//!
//! The protocol engine is `no_std`; this wrapper uses `std` only to get a
//! wasm allocator and panic handling. All filesystem access is delegated to
//! the JS host through `env.host_*` imports.
//!
//! ABI:
//!   init()
//!   alloc(len) -> ptr
//!   dealloc(ptr, len)
//!   handle_request(req_ptr, req_len, out_ptr, out_cap) -> reply_len
//!       reply_len >= 0 : bytes written to out_ptr
//!       reply_len <  0 : written to out_ptr was too small; -reply_len needed

use std::cell::UnsafeCell;
use std::ptr;
use std::slice;

use arm9p::{DirEntry, Entry, Errno, HostFs, Machine, Meta};

struct JsFs;

fn errno(code: u32) -> Errno {
    match code {
        1 => Errno::Perm,
        2 => Errno::NotFound,
        5 => Errno::Io,
        13 => Errno::Perm,
        16 => Errno::Busy,
        17 => Errno::Exists,
        20 => Errno::NotDir,
        21 => Errno::IsDir,
        22 => Errno::Inval,
        28 => Errno::NoSpace,
        39 => Errno::Other(39), // ENOTEMPTY
        95 => Errno::NotSupported,
        n => Errno::Other(n),
    }
}

fn entry(ret: i32) -> Result<Entry, Errno> {
    if ret < 0 {
        Err(errno((-ret) as u32))
    } else {
        Ok(Entry(ret as u32))
    }
}

#[link(wasm_import_module = "env")]
extern "C" {
    fn host_root() -> i32;
    fn host_lookup(dir: u32, name: *const u8, name_len: u32) -> i32;
    fn host_meta(entry: u32, out: *mut u8) -> i32;
    fn host_read(
        entry: u32,
        offset_lo: u32,
        offset_hi: u32,
        count: u32,
        out: *mut u8,
    ) -> i32;
    fn host_write(
        entry: u32,
        offset_lo: u32,
        offset_hi: u32,
        data: *const u8,
        len: u32,
    ) -> i32;
    fn host_readdir(entry: u32, out: *mut u8, cap: u32) -> i32;
    fn host_create(dir: u32, name: *const u8, name_len: u32, is_dir: u32) -> i32;
    fn host_remove(entry: u32) -> i32;
    fn host_rename(
        dir: u32,
        old: *const u8,
        old_len: u32,
        new: *const u8,
        new_len: u32,
    ) -> i32;
    fn host_truncate(entry: u32) -> i32;
    fn host_now_ms() -> u32;
}

impl HostFs for JsFs {
    fn root(&mut self) -> Result<Entry, Errno> {
        entry(unsafe { host_root() })
    }

    fn lookup(&mut self, dir: Entry, name: &[u8]) -> Result<Entry, Errno> {
        entry(unsafe { host_lookup(dir.0, name.as_ptr(), name.len() as u32) })
    }

    fn meta(&mut self, e: Entry) -> Result<Meta, Errno> {
        let mut out = [0u8; 17];
        let r = unsafe { host_meta(e.0, out.as_mut_ptr()) };
        if r < 0 {
            return Err(errno((-r) as u32));
        }
        let is_dir = out[0] != 0;
        let size = u64::from_le_bytes(out[1..9].try_into().unwrap());
        let mtime_ms = u32::from_le_bytes(out[9..13].try_into().unwrap());
        let mode = u32::from_le_bytes(out[13..17].try_into().unwrap());
        Ok(Meta {
            is_dir,
            size,
            mtime_ms,
            mode,
        })
    }

    fn read(&mut self, e: Entry, offset: u64, count: u32) -> Result<Vec<u8>, Errno> {
        let mut buf = vec![0u8; count as usize];
        let r = unsafe {
            host_read(
                e.0,
                offset as u32,
                (offset >> 32) as u32,
                count,
                buf.as_mut_ptr(),
            )
        };
        if r < 0 {
            return Err(errno((-r) as u32));
        }
        buf.truncate(r as usize);
        Ok(buf)
    }

    fn write(&mut self, e: Entry, offset: u64, data: &[u8]) -> Result<u32, Errno> {
        let r = unsafe {
            host_write(
                e.0,
                offset as u32,
                (offset >> 32) as u32,
                data.as_ptr(),
                data.len() as u32,
            )
        };
        if r < 0 {
            Err(errno((-r) as u32))
        } else {
            Ok(r as u32)
        }
    }

    fn read_dir(&mut self, e: Entry) -> Result<Vec<DirEntry>, Errno> {
        // Serialized as: u32 count, then repeat { u32 id, u16 name_len, name }.
        let cap = 64 * 1024usize;
        let mut buf = vec![0u8; cap];
        let r = unsafe { host_readdir(e.0, buf.as_mut_ptr(), cap as u32) };
        if r < 0 {
            return Err(errno((-r) as u32));
        }
        let n = r as usize;
        if n < 4 {
            return Ok(Vec::new());
        }
        let count = u32::from_le_bytes(buf[0..4].try_into().unwrap()) as usize;
        let mut out = Vec::with_capacity(count);
        let mut p = 4usize;
        for _ in 0..count {
            if p + 6 > n {
                return Err(Errno::Inval);
            }
            let id = u32::from_le_bytes(buf[p..p + 4].try_into().unwrap());
            let len = u16::from_le_bytes(buf[p + 4..p + 6].try_into().unwrap()) as usize;
            p += 6;
            if p + len > n {
                return Err(Errno::Inval);
            }
            out.push(DirEntry {
                name: buf[p..p + len].to_vec(),
                entry: Entry(id),
            });
            p += len;
        }
        Ok(out)
    }

    fn create(&mut self, dir: Entry, name: &[u8], is_dir: bool) -> Result<Entry, Errno> {
        entry(unsafe {
            host_create(
                dir.0,
                name.as_ptr(),
                name.len() as u32,
                if is_dir { 1 } else { 0 },
            )
        })
    }

    fn remove(&mut self, e: Entry) -> Result<(), Errno> {
        let r = unsafe { host_remove(e.0) };
        if r < 0 {
            Err(errno((-r) as u32))
        } else {
            Ok(())
        }
    }

    fn rename(&mut self, dir: Entry, old: &[u8], new: &[u8]) -> Result<Entry, Errno> {
        entry(unsafe {
            host_rename(
                dir.0,
                old.as_ptr(),
                old.len() as u32,
                new.as_ptr(),
                new.len() as u32,
            )
        })
    }

    fn truncate(&mut self, e: Entry) -> Result<Entry, Errno> {
        entry(unsafe { host_truncate(e.0) })
    }

    fn now_ms(&self) -> u32 {
        unsafe { host_now_ms() }
    }
}

struct Global(UnsafeCell<Option<Machine<JsFs>>>);
unsafe impl Sync for Global {}

static MACHINE: Global = Global(UnsafeCell::new(None));

#[no_mangle]
pub extern "C" fn init() {
    unsafe {
        *MACHINE.0.get() = Some(Machine::new(JsFs));
    }
}

#[no_mangle]
pub extern "C" fn alloc(len: u32) -> *mut u8 {
    let mut v: Vec<u8> = Vec::with_capacity(len as usize);
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

#[no_mangle]
pub extern "C" fn dealloc(ptr: *mut u8, len: u32) {
    if ptr.is_null() || len == 0 {
        return;
    }
    unsafe {
        drop(Vec::from_raw_parts(ptr, 0, len as usize));
    }
}

#[no_mangle]
pub extern "C" fn handle_request(
    req_ptr: *const u8,
    req_len: u32,
    out_ptr: *mut u8,
    out_cap: u32,
) -> i32 {
    if req_ptr.is_null() || out_ptr.is_null() {
        return -22; // EINVAL
    }
    let frame = unsafe { slice::from_raw_parts(req_ptr, req_len as usize) };
    let machine = match unsafe { (*MACHINE.0.get()).as_mut() } {
        Some(m) => m,
        None => return -22,
    };
    let reply = machine.handle(frame);
    if reply.len() > out_cap as usize {
        return -(reply.len() as i32);
    }
    unsafe {
        ptr::copy_nonoverlapping(reply.as_ptr(), out_ptr, reply.len());
    }
    reply.len() as i32
}
