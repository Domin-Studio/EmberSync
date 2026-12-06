//! READ-ONLY probe of the ASUS Aura GPU RGB controller through the AMD driver's I2C API (ADL).
//! Issues only ADL_DL_I2C_ACTIONREAD transfers (a register read: offset byte + repeated-start read,
//! which does not modify any register). Never writes. Run: cargo run -p embersync-hw --example gpu_probe
#![allow(non_snake_case)]
use std::ffi::{c_char, c_void};

#[repr(C)]
struct AdlI2c {
    iSize: i32,
    iLine: i32,
    iAddress: i32,
    iOffset: i32,
    iAction: i32,
    iSpeed: i32,
    iDataSize: i32,
    pcData: *mut c_char,
}

const ADL_DL_I2C_ACTIONREAD: i32 = 1;
#[allow(dead_code)]
const ADL_DL_I2C_LINE_OEM: i32 = 1;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryA(name: *const u8) -> *mut c_void;
    fn GetProcAddress(m: *mut c_void, name: *const u8) -> *mut c_void;
}

extern "C" fn adl_alloc(size: i32) -> *mut c_void {
    let v = vec![0u8; size.max(0) as usize].into_boxed_slice();
    Box::into_raw(v) as *mut c_void
}

type CreateFn = unsafe extern "C" fn(extern "C" fn(i32) -> *mut c_void, i32, *mut *mut c_void) -> i32;
type NumFn = unsafe extern "C" fn(*mut c_void, *mut i32) -> i32;
type ActiveFn = unsafe extern "C" fn(*mut c_void, i32, *mut i32) -> i32;
type I2cFn = unsafe extern "C" fn(*mut c_void, i32, *mut AdlI2c) -> i32;

fn main() {
    unsafe {
        let lib = LoadLibraryA(c"atiadlxx.dll".as_ptr() as _);
        if lib.is_null() {
            println!("atiadlxx.dll not found (no AMD driver)");
            return;
        }
        let sym = |n: &std::ffi::CStr| GetProcAddress(lib, n.as_ptr() as _);
        let (c, n, a, i) = (
            sym(c"ADL2_Main_Control_Create"),
            sym(c"ADL2_Adapter_NumberOfAdapters_Get"),
            sym(c"ADL2_Adapter_Active_Get"),
            sym(c"ADL2_Display_WriteAndReadI2C"),
        );
        if c.is_null() || n.is_null() || a.is_null() || i.is_null() {
            println!("ADL functions missing");
            return;
        }
        let create: CreateFn = std::mem::transmute(c);
        let num: NumFn = std::mem::transmute(n);
        let active: ActiveFn = std::mem::transmute(a);
        let i2c: I2cFn = std::mem::transmute(i);
        let mut ctx = std::ptr::null_mut();
        let r = create(adl_alloc, 1, &mut ctx);
        println!("ADL2_Main_Control_Create -> {r}");
        let mut count = 0;
        num(ctx, &mut count);
        println!("adapters: {count}");
        for idx in 0..count {
            let mut is_active = 0;
            active(ctx, idx, &mut is_active);
            if is_active == 0 {
                continue;
            }
            for line in 0..8i32 {
                for addr in [0x29u8, 0x2A, 0x67, 0x68] {
                    let read = |reg: u8| -> Result<u8, i32> {
                        let mut b: c_char = 0;
                        let mut req = AdlI2c {
                            iSize: std::mem::size_of::<AdlI2c>() as i32,
                            iLine: line,
                            iAddress: (addr as i32) << 1,
                            iOffset: reg as i32,
                            iAction: ADL_DL_I2C_ACTIONREAD,
                            iSpeed: 100,
                            iDataSize: 1,
                            pcData: &mut b,
                        };
                        let r = i2c(ctx, idx, &mut req);
                        if r == 0 { Ok(b as u8) } else { Err(r) }
                    };
                    match (read(0x20), read(0x21)) {
                        (Ok(hi), Ok(lo)) => {
                            let magic = ((hi as u16) << 8) | lo as u16;
                            println!(
                                "adapter {idx} line {line} addr 0x{addr:02X}: reg20/21 = 0x{magic:04X}{}",
                                if magic == 0x1589 {
                                    "  <-- ASUS Aura GPU signature"
                                } else {
                                    ""
                                }
                            );
                            if magic == 0x1589 {
                                let rgbm: Vec<String> = (0x04..=0x07)
                                    .map(|r| read(r).map(|v| format!("{v:02X}")).unwrap_or("??".into()))
                                    .collect();
                                println!("    R G B mode = {}", rgbm.join(" "));
                            }
                        }
                        (e1, e2) => {
                            let _ = (e1, e2);
                        }
                    }
                }
            }
        }
    }
}
