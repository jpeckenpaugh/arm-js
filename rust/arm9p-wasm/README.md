# arm9p-wasm

Thin wasm C-ABI shim around `../arm9p`. The protocol engine is `no_std`; this
wrapper uses `std` only for the wasm allocator and panic handling. Filesystem
access is delegated to the JS host through `env.host_*` imports.

`misc/rust9p.js` implements those imports over a real directory and exposes a
`Rust9p` object with the small `Net9p` surface that `js/virtio.js` expects.

## Build

```sh
cargo build --manifest-path rust/arm9p-wasm/Cargo.toml \
    --release --target wasm32-unknown-unknown
```

Artifact:

```text
rust/arm9p-wasm/target/wasm32-unknown-unknown/release/arm9p_wasm.wasm
```

## Test 1: fast, no boot (~1 second)

This speaks raw 9P2000.u to the wasm engine over a temporary directory:
version, attach, walk, open, read, stat, create, write, remove, flush.

```sh
node misc/rust9p-selftest.js
```

Expected: `arm9p wasm bridge: all checks passed`.

It also verifies that guest writes land in the host directory and that guest
removes delete host files.

## Test 2: real guest mount

Create a host directory to export:

```sh
SHARE=/tmp/armjs-share
rm -rf "$SHARE"
mkdir -p "$SHARE/sub"
printf 'hello from host\n' > "$SHARE/hello.txt"
printf 'nested file\n' > "$SHARE/sub/nested.txt"
```

Boot with the share:

```sh
node misc/headless.js --9p "$SHARE"
```

Wait for `~ #` (roughly 60-70 seconds), then run these inside the guest:

```sh
mount
ls -l /v9fs
cat /v9fs/hello.txt
cat /v9fs/sub/nested.txt

echo guest-wrote > /v9fs/from-guest.txt
mkdir /v9fs/gdir
ls -l /v9fs
mv /v9fs/from-guest.txt /v9fs/renamed.txt
rm /v9fs/renamed.txt
rmdir /v9fs/gdir
```

Expected:

- `mount` shows `armjs on /v9fs type 9p (rw,sync,dirsync,relatime,trans=virtio)`
- `ls -l /v9fs` shows `hello.txt` and `sub`
- `cat` prints the host file contents
- host-side `ls "$SHARE"` reflects guest-created files/dirs
- after `rm`/`rmdir`, the host directory is clean again

`exit` still panics PID 1 as usual; the harness auto-detaches.

## ABI

```text
init()
alloc(len) -> ptr
dealloc(ptr, len)
handle_request(req_ptr, req_len, out_ptr, out_cap) -> reply_len
    >= 0 : bytes written to out_ptr
    <  0 : out_cap too small; -reply_len is required
```

Host imports (module `env`):

```text
host_root() -> entry
host_lookup(dir, name_ptr, name_len) -> entry
host_meta(entry, out_ptr) -> 0        # out: u8 is_dir, u64 size LE, u32 mtime LE
host_read(entry, off_lo, off_hi, count, out_ptr) -> n
host_write(entry, off_lo, off_hi, data_ptr, len) -> n
host_readdir(entry, out_ptr, cap) -> n   # u32 count, {u32 id, u16 len, name}*
host_create(dir, name_ptr, name_len, is_dir) -> entry
host_remove(entry) -> 0
host_rename(dir, old_ptr, old_len, new_ptr, new_len) -> entry
host_truncate(entry) -> entry
host_now_ms() -> u32
```

Negative returns are `-errno`.

## Notes

- Entry ids are 32-bit slot indices maintained by `misc/rust9p.js`; they are
  also used as QID paths. The guest treats them as opaque.
- Names are bytes on the wire; the Node backend currently converts to UTF-8.
- Timestamps are milliseconds truncated to u32, matching `js/utils.js`.
- The engine is synchronous. A main-thread async backend would need the
  `Step::Call`/`resume` wrapper described in `../arm9p/README.md`.
- `js/virtio.js` was fixed to scatter replies across descriptors; Linux's 9p
  virtio client uses a tiny reply-header descriptor plus payload descriptors.
