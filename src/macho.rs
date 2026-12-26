//! Minimal Mach-O 64-bit executable writer for arm64 macOS.
//!
//! Layout:
//!   0x0000  mach_header_64 + load commands
//!   0x1000  __TEXT,__text (machine code + inline data)
//!
//! The resulting file has no dynamic linker dependencies; it uses raw
//! syscalls (x16 = syscall number). An ad-hoc code signature is added by
//! the caller via `codesign`.

const PAGE_SIZE: usize = 0x4000;
const TEXT_OFFSET: usize = 0x1000;
const VM_BASE: u64 = 0x1_0000_0000;

const LC_SEGMENT_64: u32 = 0x19;
const LC_MAIN: u32 = 0x8000_0028;
const LC_BUILD_VERSION: u32 = 0x32;

fn push_u32(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_le_bytes());
}
fn push_u64(buf: &mut Vec<u8>, v: u64) {
    buf.extend_from_slice(&v.to_le_bytes());
}
fn push_str16(buf: &mut Vec<u8>, s: &str) {
    let mut b = [0u8; 16];
    let bytes = s.as_bytes();
    let n = bytes.len().min(16);
    b[..n].copy_from_slice(&bytes[..n]);
    buf.extend_from_slice(&b);
}

pub fn build_arm64_macho(text: &[u8]) -> Vec<u8> {
    let text_seg_size = {
        let raw = TEXT_OFFSET + text.len();
        (raw + PAGE_SIZE - 1) / PAGE_SIZE * PAGE_SIZE
    };
    let mut cmds: Vec<u8> = Vec::new();

    // 1. __PAGEZERO
    push_u32(&mut cmds, LC_SEGMENT_64);
    push_u32(&mut cmds, 72);
    push_str16(&mut cmds, "__PAGEZERO");
    push_u64(&mut cmds, 0);
    push_u64(&mut cmds, 0x1_0000_0000);
    push_u64(&mut cmds, 0);
    push_u64(&mut cmds, 0);
    push_u32(&mut cmds, 0);
    push_u32(&mut cmds, 0);
    push_u32(&mut cmds, 0);
    push_u32(&mut cmds, 0);

    // 2. __TEXT with one section __text
    push_u32(&mut cmds, LC_SEGMENT_64);
    push_u32(&mut cmds, 72 + 80);
    push_str16(&mut cmds, "__TEXT");
    push_u64(&mut cmds, VM_BASE);
    push_u64(&mut cmds, text_seg_size as u64);
    push_u64(&mut cmds, 0);
    push_u64(&mut cmds, text_seg_size as u64);
    push_u32(&mut cmds, 5); // maxprot r-x
    push_u32(&mut cmds, 5); // initprot r-x
    push_u32(&mut cmds, 1); // nsects
    push_u32(&mut cmds, 0); // flags

    // section_64 __text
    push_str16(&mut cmds, "__text");
    push_str16(&mut cmds, "__TEXT");
    push_u64(&mut cmds, VM_BASE + TEXT_OFFSET as u64);
    push_u64(&mut cmds, text.len() as u64);
    push_u32(&mut cmds, TEXT_OFFSET as u32);
    push_u32(&mut cmds, 2); // align 2^2
    push_u32(&mut cmds, 0);
    push_u32(&mut cmds, 0);
    push_u32(&mut cmds, 0x8000_0400); // S_ATTR_PURE_INSTRUCTIONS | S_ATTR_SOME_INSTRUCTIONS
    push_u32(&mut cmds, 0);
    push_u32(&mut cmds, 0);
    push_u32(&mut cmds, 0);

    // 3. LC_DYLD_INFO_ONLY (empty; no rebases/binds/exports needed)
    push_u32(&mut cmds, 0x8000_0022);
    push_u32(&mut cmds, 48);
    for _ in 0..10 {
        push_u32(&mut cmds, 0);
    }

    // 4. LC_LOAD_DYLINKER -> /usr/lib/dyld
    {
        let name = b"/usr/lib/dyld\0";
        let size = (12 + name.len() + 7) / 8 * 8;
        push_u32(&mut cmds, 0x0E);
        push_u32(&mut cmds, size as u32);
        push_u32(&mut cmds, 12);
        cmds.extend_from_slice(name);
        while cmds.len() % 8 != 0 {
            cmds.push(0);
        }
    }

    // 5. LC_UUID
    push_u32(&mut cmds, 0x1B);
    push_u32(&mut cmds, 24);
    for b in 0u8..16 {
        cmds.push(b);
    }

    // 6. LC_BUILD_VERSION (macOS 11.0)
    push_u32(&mut cmds, LC_BUILD_VERSION);
    push_u32(&mut cmds, 24);
    push_u32(&mut cmds, 1); // platform = macOS
    push_u32(&mut cmds, 0x000B_0000);
    push_u32(&mut cmds, 0x000B_0000);
    push_u32(&mut cmds, 0);

    // 7. __LINKEDIT (empty; codesign extends it with the signature)
    push_u32(&mut cmds, LC_SEGMENT_64);
    push_u32(&mut cmds, 72);
    push_str16(&mut cmds, "__LINKEDIT");
    push_u64(&mut cmds, VM_BASE + text_seg_size as u64);
    push_u64(&mut cmds, PAGE_SIZE as u64);
    push_u64(&mut cmds, text_seg_size as u64);
    push_u64(&mut cmds, 0);
    push_u32(&mut cmds, 1); // maxprot r--
    push_u32(&mut cmds, 1); // initprot r--
    push_u32(&mut cmds, 0);
    push_u32(&mut cmds, 0);

    // 8. LC_MAIN
    push_u32(&mut cmds, LC_MAIN);
    push_u32(&mut cmds, 24);
    push_u64(&mut cmds, TEXT_OFFSET as u64);
    push_u64(&mut cmds, 0);

    // 9. LC_LOAD_DYLIB -> /usr/lib/libSystem.B.dylib (never actually called;
    //    present so the kernel/dyld accept the binary on current macOS)
    {
        let name = b"/usr/lib/libSystem.B.dylib\0";
        let size = (24 + name.len() + 7) / 8 * 8;
        push_u32(&mut cmds, 0x0C);
        push_u32(&mut cmds, size as u32);
        push_u32(&mut cmds, 24);
        push_u32(&mut cmds, 0); // timestamp
        push_u32(&mut cmds, 0x0001_0000); // current_version
        push_u32(&mut cmds, 0x0001_0000); // compatibility_version
        cmds.extend_from_slice(name);
        while cmds.len() % 8 != 0 {
            cmds.push(0);
        }
    }

    let ncmds = 9u32;
    let sizeofcmds = cmds.len() as u32;

    let mut out: Vec<u8> = Vec::new();
    // mach_header_64
    push_u32(&mut out, 0xFEED_FACF);
    push_u32(&mut out, 0x0100_000C); // CPU_TYPE_ARM64
    push_u32(&mut out, 0); // CPU_SUBTYPE_ARM64_ALL
    push_u32(&mut out, 2); // MH_EXECUTE
    push_u32(&mut out, ncmds);
    push_u32(&mut out, sizeofcmds);
    push_u32(&mut out, 0x0020_0085); // NOUNDEFS|DYLDLINK|TWOLEVEL|PIE
    push_u32(&mut out, 0);
    out.extend_from_slice(&cmds);
    while out.len() < TEXT_OFFSET {
        out.push(0);
    }
    out.extend_from_slice(text);
    while out.len() < text_seg_size {
        out.push(0);
    }
    out
}
