//! `arm-run` — boot-image loader skeleton for the Rust port (Sprint 4.5).
//!
//! This is deliberately **not** a boot.  It loads the three blobs the stock
//! vexpress image needs at the addresses the JS harness uses, validates them,
//! and prints a summary.  Default mode then exits with [`EXIT_NOT_PORTED`]
//! because the CPU/MMU/device slices (B17–B19) are not implemented yet.  A
//! loader that printed a prompt would be faking a boot; this one refuses to.
//!
//! ```text
//! arm-run [--root DIR] [--check]
//! ```
//!
//! `--check` is the CI gate: it exits 0 only if every blob exists, fits in the
//! 32-bit address space, does not overlap another blob, and the DTB carries the
//! `0xd00dfeed` magic at its load address.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use arm_core::bus::Bus;
use arm_core::Trap;

/// Load addresses, matching `misc/headless.js` / the vexpress layout.
const DTB_BASE: u32 = 0x0000_0100;
const IMAGE_BASE: u32 = 0x0000_8000;
const INITRAMFS_BASE: u32 = 0x0080_0000;

const DTB_MAGIC: u32 = 0xd00d_feed;

/// Default-mode exit code: the loader succeeded but the machine is not ported.
const EXIT_NOT_PORTED: u8 = 3;
/// Usage / load / validation error.
const EXIT_ERROR: u8 = 2;

struct BlobSpec {
    label: &'static str,
    file: &'static str,
    base: u32,
}

const BLOBS: [BlobSpec; 3] = [
    BlobSpec {
        label: "dtb",
        file: "vexpress-armjs.dtb",
        base: DTB_BASE,
    },
    BlobSpec {
        label: "image",
        file: "Image-3.10.29",
        base: IMAGE_BASE,
    },
    BlobSpec {
        label: "initramfs",
        file: "initramfs.cpio.lzo",
        base: INITRAMFS_BASE,
    },
];

// ---------------------------------------------------------------------------
// Sparse byte-addressed bus
// ---------------------------------------------------------------------------

struct Region {
    base: u32,
    data: Vec<u8>,
}

/// A bytes-backed [`Bus`]: a set of loaded regions, no devices.
///
/// This is the loader's memory model for now.  B19 will replace it with a
/// vexpress-like bus that maps RAM and MMIO; keeping the trait here means the
/// CPU slice can be dropped in without changing the loader.
#[derive(Default)]
struct SparseBus {
    regions: Vec<Region>,
}

impl SparseBus {
    fn load(&mut self, base: u32, data: Vec<u8>) -> Result<(), String> {
        let end = base as u64 + data.len() as u64;
        if end > u64::from(u32::MAX) + 1 {
            return Err(format!(
                "region at {:#010x} (+{} bytes) exceeds the 32-bit address space",
                base,
                data.len()
            ));
        }
        for region in &self.regions {
            let other_end = region.base as u64 + region.data.len() as u64;
            if (base as u64) < other_end && (region.base as u64) < end {
                return Err(format!(
                    "region at {:#010x}..{:#010x} overlaps region at {:#010x}..{:#010x}",
                    base, end, region.base, other_end
                ));
            }
        }
        self.regions.push(Region { base, data });
        self.regions.sort_by_key(|r| r.base);
        Ok(())
    }

    fn region(&self, addr: u32) -> Option<&Region> {
        self.regions.iter().find(|r| {
            let start = r.base as u64;
            let end = start + r.data.len() as u64;
            (addr as u64) >= start && (addr as u64) < end
        })
    }

    fn region_mut(&mut self, addr: u32) -> Option<&mut Region> {
        self.regions.iter_mut().find(|r| {
            let start = r.base as u64;
            let end = start + r.data.len() as u64;
            (addr as u64) >= start && (addr as u64) < end
        })
    }

    fn read_be_u32(&self, addr: u32) -> Option<u32> {
        let region = self.region(addr)?;
        let offset = (addr - region.base) as usize;
        let bytes = region.data.get(offset..offset + 4)?;
        Some(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn read_le_u32(&self, addr: u32) -> Option<u32> {
        let region = self.region(addr)?;
        let offset = (addr - region.base) as usize;
        let bytes = region.data.get(offset..offset + 4)?;
        Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }
}

impl Bus for SparseBus {
    fn read_u8(&mut self, addr: u32) -> Result<u8, Trap> {
        let region = self.region(addr).ok_or(Trap::DataAbort)?;
        let offset = (addr - region.base) as usize;
        region.data.get(offset).copied().ok_or(Trap::DataAbort)
    }

    fn write_u8(&mut self, addr: u32, value: u8) -> Result<(), Trap> {
        let region = self.region_mut(addr).ok_or(Trap::DataAbort)?;
        let offset = (addr - region.base) as usize;
        let slot = region.data.get_mut(offset).ok_or(Trap::DataAbort)?;
        *slot = value;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Loader
// ---------------------------------------------------------------------------

struct Loaded {
    label: &'static str,
    base: u32,
    len: usize,
}

fn human_len(len: usize) -> String {
    let mut s = String::new();
    let digits = len.to_string();
    let bytes = digits.as_bytes();
    for (i, b) in bytes.iter().enumerate() {
        if i != 0 && (bytes.len() - i) % 3 == 0 {
            s.push(',');
        }
        s.push(*b as char);
    }
    s
}

fn load(root: &Path) -> Result<(SparseBus, Vec<Loaded>), String> {
    let mut bus = SparseBus::default();
    let mut loaded = Vec::new();
    for spec in &BLOBS {
        let path: PathBuf = root.join(spec.file);
        let data = std::fs::read(&path)
            .map_err(|err| format!("cannot read {}: {}", path.display(), err))?;
        if data.is_empty() {
            return Err(format!("{} is empty", path.display()));
        }
        let len = data.len();
        bus.load(spec.base, data)
            .map_err(|err| format!("{}: {}", spec.label, err))?;
        loaded.push(Loaded {
            label: spec.label,
            base: spec.base,
            len,
        });
    }
    Ok((bus, loaded))
}

fn validate(bus: &SparseBus, loaded: &[Loaded]) -> Result<u32, String> {
    let magic = bus
        .read_be_u32(DTB_BASE)
        .ok_or_else(|| "DTB load address is not mapped".to_string())?;
    if magic != DTB_MAGIC {
        return Err(format!(
            "DTB magic at {:#010x} is {:#010x}, expected {:#010x}",
            DTB_BASE, magic, DTB_MAGIC
        ));
    }
    let _ = loaded;
    Ok(magic)
}

fn print_summary(root: &Path, bus: &SparseBus, loaded: &[Loaded], magic: u32) {
    println!("arm-run loader (skeleton)");
    println!("root: {}", root.display());
    for item in loaded {
        let end = item.base as u64 + item.len as u64;
        println!(
            "  {:<10} {:#010x}  {:>12} bytes  end {:#010x}",
            item.label,
            item.base,
            human_len(item.len),
            end
        );
    }
    println!(
        "  {:<10} {:#010x}  magic {:#010x} ({})",
        "dtb check",
        DTB_BASE,
        magic,
        if magic == DTB_MAGIC { "ok" } else { "BAD" }
    );
    let entry_word = bus.read_le_u32(IMAGE_BASE).unwrap_or(0);
    println!(
        "image entry: {:#010x} (raw ARM Image; first word {:#010x})",
        IMAGE_BASE, entry_word
    );
    let bytes: usize = loaded.iter().map(|item| item.len).sum();
    println!(
        "loaded {} regions, {} bytes total",
        loaded.len(),
        human_len(bytes)
    );
}

fn usage(program: &str) {
    eprintln!("usage: {} [--root DIR] [--check]", program);
    eprintln!("  --root DIR   directory holding Image-3.10.29, initramfs.cpio.lzo,");
    eprintln!("               and vexpress-armjs.dtb (default: current directory)");
    eprintln!("  --check      validate the images and exit 0 (CI gate)");
}

fn main() -> ExitCode {
    let mut args = std::env::args();
    let program = args.next().unwrap_or_else(|| "arm-run".to_string());
    let mut root = PathBuf::from(".");
    let mut check = false;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--root" => match args.next() {
                Some(dir) => root = PathBuf::from(dir),
                None => {
                    eprintln!("arm-run: --root needs a directory");
                    return ExitCode::from(EXIT_ERROR);
                }
            },
            "--check" => check = true,
            "-h" | "--help" => {
                usage(&program);
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("arm-run: unknown argument {:?}", other);
                usage(&program);
                return ExitCode::from(EXIT_ERROR);
            }
        }
    }

    let (bus, loaded) = match load(&root) {
        Ok(value) => value,
        Err(err) => {
            eprintln!("arm-run: {}", err);
            return ExitCode::from(EXIT_ERROR);
        }
    };
    let magic = match validate(&bus, &loaded) {
        Ok(magic) => magic,
        Err(err) => {
            eprintln!("arm-run: {}", err);
            return ExitCode::from(EXIT_ERROR);
        }
    };

    print_summary(&root, &bus, &loaded, magic);

    if check {
        println!("check: ok");
        return ExitCode::SUCCESS;
    }

    eprintln!(
        "arm-run: images loaded, but CPU/MMU/devices are not yet ported (B17–B19); \
         refusing to fake a boot"
    );
    ExitCode::from(EXIT_NOT_PORTED)
}
