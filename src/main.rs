//! AHPL command line driver.
//!
//! Usage:
//!   ahpl run   <file.ahpl>          compile in memory and execute
//!   ahpl build <file.ahpl> [-o out] [--target arm64-macos|arm64-baremetal]
//!   ahpl check <file.ahpl>          parse and type-free syntax check only

mod ast;
mod codegen;
mod macho;
mod parser;
mod syntax2;

use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, exit};

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("usage: ahpl <run|build|check> <file.ahpl> [-o out]");
        exit(2);
    }
    match args[0].as_str() {
        "run" => {
            if args.len() < 2 {
                eprintln!("usage: ahpl run <file.ahpl> [--target arm64-macos|arm64-baremetal]");
                exit(2);
            }
            let mut target = codegen::Target::MachO;
            let mut rest: Vec<String> = Vec::new();
            let mut i = 2;
            while i < args.len() {
                if args[i] == "--target" && i + 1 < args.len() {
                    target = match args[i + 1].as_str() {
                        "arm64-macos" => codegen::Target::MachO,
                        "arm64-baremetal" => codegen::Target::BareMetal,
                        other => {
                            eprintln!("ahpl: unknown target '{}'", other);
                            exit(2);
                        }
                    };
                    i += 2;
                } else {
                    rest.push(args[i].clone());
                    i += 1;
                }
            }
            let result = match target {
                codegen::Target::MachO => cmd_run(&args[1], &rest),
                codegen::Target::BareMetal => cmd_run_bare(&args[1]),
            };
            if let Err(e) = result {
                eprintln!("ahpl: {}", e);
                exit(1);
            }
        }
        "build" => {
            if args.len() < 2 {
                eprintln!("usage: ahpl build <file.ahpl> [-o out]");
                exit(2);
            }
            let mut out = None;
            let mut target = codegen::Target::MachO;
            let mut i = 2;
            while i < args.len() {
                if args[i] == "-o" && i + 1 < args.len() {
                    out = Some(args[i + 1].clone());
                    i += 2;
                } else if args[i] == "--target" && i + 1 < args.len() {
                    target = match args[i + 1].as_str() {
                        "arm64-macos" => codegen::Target::MachO,
                        "arm64-baremetal" => codegen::Target::BareMetal,
                        other => {
                            eprintln!("ahpl: unknown target '{}'", other);
                            exit(2);
                        }
                    };
                    i += 2;
                } else {
                    eprintln!("ahpl: unknown argument '{}'", args[i]);
                    exit(2);
                }
            }
            if let Err(e) = cmd_build(&args[1], out.as_deref(), target) {
                eprintln!("ahpl: {}", e);
                exit(1);
            }
        }
        "check" => {
            if args.len() < 2 {
                eprintln!("usage: ahpl check <file.ahpl>");
                exit(2);
            }
            match compile_file(&args[1]) {
                Ok(_) => println!("ok: {}", args[1]),
                Err(e) => {
                    eprintln!("ahpl: {}", e);
                    exit(1);
                }
            }
        }
        other => {
            eprintln!("ahpl: unknown command '{}'", other);
            exit(2);
        }
    }
}

fn compile_file_with(path: &str, target: codegen::Target) -> Result<Vec<u8>, String> {
    let src = expand_uses(path, &mut Vec::new(), &mut Vec::new())?;
    let prog = parser::parse(&src)?;
    let compiled = codegen::compile_for(&prog, target)?;
    match target {
        codegen::Target::MachO => Ok(macho::build_arm64_macho(&compiled.text)),
        codegen::Target::BareMetal => Ok(compiled.text),
    }
}

fn compile_file(path: &str) -> Result<Vec<u8>, String> {
    compile_file_with(path, codegen::Target::MachO)
}

/// Recursively inline `@use "relative/path.ahpl"` lines (v2 module form).
fn expand_uses(
    path: &str,
    stack: &mut Vec<String>,
    seen: &mut Vec<String>,
) -> Result<String, String> {
    let canon = fs::canonicalize(path).unwrap_or_else(|_| path.into());
    let key = canon.to_string_lossy().to_string();
    if stack.iter().any(|p| p == &key) {
        return Err(format!("circular @use involving '{}'", path));
    }
    if seen.iter().any(|p| p == &key) {
        return Ok(String::new());
    }
    seen.push(key.clone());
    let src = fs::read_to_string(path).map_err(|e| format!("cannot read '{}': {}", path, e))?;
    let dir = std::path::Path::new(path)
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_default();
    stack.push(key);
    let mut out = String::new();
    for line in src.lines() {
        let t = line.trim();
        if t.starts_with("@use") {
            let rest = t[4..].trim();
            if let Some(name) = rest.strip_prefix('"').and_then(|r| r.strip_suffix('"')) {
                let child = dir.join(name);
                let child_str = child.to_string_lossy().to_string();
                let expanded = expand_uses(&child_str, stack, seen)?;
                out.push_str(&expanded);
                out.push('\n');
                continue;
            }
        }
        out.push_str(line);
        out.push('\n');
    }
    stack.pop();
    Ok(out)
}

fn sign_and_chmod(path: &str) -> Result<(), String> {
    let status = Command::new("codesign")
        .args(["--force", "--sign", "-", path])
        .status()
        .map_err(|e| format!("failed to run codesign: {}", e))?;
    if !status.success() {
        return Err("codesign failed".to_string());
    }
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
        .map_err(|e| format!("chmod failed: {}", e))?;
    Ok(())
}

fn cmd_build(path: &str, out: Option<&str>, target: codegen::Target) -> Result<(), String> {
    let bytes = compile_file_with(path, target)?;
    let out_path = match out {
        Some(o) => o.to_string(),
        None => {
            let stem = std::path::Path::new(path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("a.out");
            stem.to_string()
        }
    };
    fs::write(&out_path, &bytes).map_err(|e| format!("cannot write '{}': {}", out_path, e))?;
    match target {
        codegen::Target::MachO => sign_and_chmod(&out_path)?,
        codegen::Target::BareMetal => {
            fs::set_permissions(&out_path, fs::Permissions::from_mode(0o644))
                .map_err(|e| format!("chmod failed: {}", e))?;
        }
    }
    println!("built {}", out_path);
    Ok(())
}

fn cmd_run_bare(path: &str) -> Result<(), String> {
    let bytes = compile_file_with(path, codegen::Target::BareMetal)?;
    let tmp = format!("/tmp/ahpl-kernel-{}.bin", std::process::id());
    fs::write(&tmp, &bytes).map_err(|e| format!("cannot write temp file: {}", e))?;
    let status = Command::new("qemu-system-aarch64")
        .args([
            "-M", "virt",
            "-cpu", "cortex-a72",
            "-display", "none",
            "-serial", "stdio",
            "-monitor", "none",
            "-kernel", &tmp,
        ])
        .status()
        .map_err(|e| format!("failed to run qemu-system-aarch64: {}", e))?;
    let _ = fs::remove_file(&tmp);
    if !status.success() {
        if let Some(code) = status.code() {
            exit(code);
        }
    }
    Ok(())
}

fn cmd_run(path: &str, prog_args: &[String]) -> Result<(), String> {
    let bytes = compile_file(path)?;
    let tmp = format!("/tmp/ahpl-run-{}.bin", std::process::id());
    fs::write(&tmp, &bytes).map_err(|e| format!("cannot write temp file: {}", e))?;
    sign_and_chmod(&tmp)?;
    let status = Command::new(&tmp)
        .args(prog_args)
        .status()
        .map_err(|e| format!("failed to execute '{}': {}", tmp, e))?;
    let _ = fs::remove_file(&tmp);
    if let Some(code) = status.code() {
        if code != 0 {
            exit(code);
        }
    } else {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = status.signal() {
            eprintln!("ahpl: program terminated by signal {}", sig);
            exit(128 + sig);
        }
    }
    Ok(())
}
