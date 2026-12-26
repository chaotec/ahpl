//! End-to-end tests: compile AHPL sources to native binaries and run them.

use std::fs;
use std::process::Command;

fn build_and_run(name: &str, src: &str) -> String {
    let dir = std::env::temp_dir().join(format!("ahpl-test-{}-{}", name, std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let src_path = dir.join(format!("{}.ahpl", name));
    let bin_path = dir.join(name);
    fs::write(&src_path, src).unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_ahpl"))
        .args(["build", src_path.to_str().unwrap(), "-o", bin_path.to_str().unwrap()])
        .output()
        .expect("run ahpl build");
    assert!(
        out.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let run = Command::new(&bin_path).output().expect("run built binary");
    assert!(
        run.status.success(),
        "program failed with {:?}: {}",
        run.status.code(),
        String::from_utf8_lossy(&run.stderr)
    );
    String::from_utf8_lossy(&run.stdout).to_string()
}

#[test]
fn hello_prints_text_and_arithmetic() {
    let out = build_and_run(
        "hello",
        "@main 0\n  p \"hi\\n\"\n  * 1 #2 #3\n  + 0 #1 1\n  p 0\n  p \"\\n\"\n",
    );
    assert_eq!(out, "hi\n7\n");
}

#[test]
fn recursion_and_fib() {
    let out = build_and_run(
        "fib",
        "@fib 1\n  < 1 0 #2\n  ? 1\n    r 0\n  - 4 0 #1\n  c 3 @fib 4\n  - 6 0 #2\n  c 5 @fib 6\n  + 2 3 5\n  r 2\n\n@main 0\n  c 0 @fib #20\n  p 0\n  p \"\\n\"\n",
    );
    assert_eq!(out, "6765\n");
}

#[test]
fn while_loop_and_modulo() {
    let out = build_and_run(
        "gcd",
        "@gcd 2\n  != 3 1 #0\n  ^ 3\n    % 2 0 1\n    = 0 1\n    = 1 2\n    != 3 1 #0\n  r 0\n\n@main 0\n  c 0 @gcd #1071 #462\n  p 0\n  p \"\\n\"\n",
    );
    assert_eq!(out, "21\n");
}

#[test]
fn negatives_and_comparisons() {
    let out = build_and_run(
        "cmp",
        "@main 0\n  - 0 #0 #42\n  p 0\n  p \"\\n\"\n  < 1 #5 #3\n  p 1\n  p \"\\n\"\n  >= 2 #5 #5\n  p 2\n  p \"\\n\"\n  * 4 #2 #3\n  == 3 4 #6\n  ? 3\n    p \"ok\\n\"\n  :\n    p \"bad\\n\"\n",
    );
    assert_eq!(out, "-42\n0\n1\nok\n");
}

#[test]
fn reports_parse_error() {
    let dir = std::env::temp_dir().join(format!("ahpl-test-bad-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let src = dir.join("bad.ahpl");
    fs::write(&src, "@main 0\n  = 0\n").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_ahpl"))
        .args(["check", src.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("expects 3 fields"));
}

fn build_and_run_allow_fail(name: &str, src: &str) -> (Option<i32>, String) {
    let dir = std::env::temp_dir().join(format!("ahpl-test-{}-{}", name, std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let src_path = dir.join(format!("{}.ahpl", name));
    let bin_path = dir.join(name);
    fs::write(&src_path, src).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_ahpl"))
        .args(["build", src_path.to_str().unwrap(), "-o", bin_path.to_str().unwrap()])
        .output()
        .expect("run ahpl build");
    assert!(out.status.success(), "build failed: {}", String::from_utf8_lossy(&out.stderr));
    let run = Command::new(&bin_path).output().expect("run built binary");
    (run.status.code(), String::from_utf8_lossy(&run.stdout).to_string())
}

#[test]
fn safe_buffer_reads_and_writes_in_bounds() {
    let out = build_and_run(
        "buf_ok",
        "@main 0\n  c 0 @buf #4\n  c _ @bset 0 #0 #11\n  c _ @bset 0 #3 #44\n  c 1 @blen 0\n  p 1\n  p \" \"\n  c 2 @bget 0 #0\n  p 2\n  p \" \"\n  c 3 @bget 0 #3\n  p 3\n  p \"\\n\"\n",
    );
    assert_eq!(out, "4 11 44\n");
}

#[test]
fn safe_buffer_out_of_bounds_traps() {
    let (code, out) = build_and_run_allow_fail(
        "buf_trap",
        "@main 0\n  c 0 @buf #3\n  c 1 @bget 0 #3\n  p 1\n  p \"unreachable\\n\"\n",
    );
    assert_eq!(code, Some(134), "expected trap exit 134, got {:?}", code);
    assert_eq!(out, "");
}

#[test]
fn inlines_small_leaf_functions() {
    let out = build_and_run(
        "inline",
        "@sq 1\n  * 1 0 0\n  r 1\n\n@add3 3\n  * 4 1 2\n  + 3 0 4\n  r 3\n\n@main 0\n  = 0 #0\n  = 1 #0\n  < 2 1 #10\n  ^ 2\n    c 4 @sq 1\n    + 3 0 4\n    c 5 @add3 #1 1 #2\n    + 0 3 5\n    + 1 1 #1\n    < 2 1 #10\n  p 0\n  p \"\\n\"\n",
    );
    assert_eq!(out, "385\n");
}

#[test]
fn unsigned_loop_modulo_is_correct() {
    let out = build_and_run(
        "nonneg_mod",
        "@main 0\n  = 0 #0\n  = 1 #0\n  < 2 1 #1000000\n  ^ 2\n    % 3 1 #7\n    + 0 0 3\n    + 1 1 #1\n    < 2 1 #1000000\n  p 0\n  p \"\\n\"\n",
    );
    assert_eq!(out, "2999997\n");
}

fn check_fails(name: &str, src: &str) -> String {
    let dir = std::env::temp_dir().join(format!("ahpl-test-{}-{}", name, std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let src_path = dir.join(format!("{}.ahpl", name));
    fs::write(&src_path, src).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_ahpl"))
        .args(["check", src_path.to_str().unwrap()])
        .output()
        .expect("run ahpl check");
    assert!(!out.status.success(), "check unexpectedly succeeded");
    String::from_utf8_lossy(&out.stderr).to_string()
}

#[test]
fn compile_time_checks_catch_undefined_function() {
    let err = check_fails("undef", "@main 0\n  c 0 @nope #1\n");
    assert!(err.contains("undefined function 'nope'"), "{}", err);
}

#[test]
fn compile_time_checks_catch_wrong_arity() {
    let err = check_fails("arity", "@f 1\n  r 0\n@main 0\n  c 0 @f #1 #2\n");
    assert!(err.contains("expects 1 argument"), "{}", err);
}

#[test]
fn compile_time_checks_catch_duplicate_function() {
    let err = check_fails("dup", "@f 1\n  r 0\n@f 1\n  r 0\n@main 0\n  c 0 @f #1\n");
    assert!(err.contains("duplicate function 'f'"), "{}", err);
}

// ---- v2 cell form ----

#[test]
fn v2_hello_and_arithmetic() {
    let out = build_and_run(
        "v2_hello",
        "@main 0\n  p \"hi\\n\"\n  = 0 #2\n  * 0 0 #3\n  + 0 0 #1\n  p 0\n  p \"\\n\"\n",
    );
    assert_eq!(out, "hi\n7\n");
}

#[test]
fn v2_fib_recursion() {
    let out = build_and_run(
        "v2_fib",
        "@fib 1\n  ? < 0 #2\n    r 0\n  :\n    - 1 0 #1\n    c 2 @fib 1\n    - 1 0 #2\n    c 3 @fib 1\n    + 4 2 3\n    r 4\n@main 0\n  = 0 #20\n  c 1 @fib 0\n  p 1\n  p \"\\n\"\n",
    );
    assert_eq!(out, "6765\n");
}

#[test]
fn v2_while_and_modulo() {
    let out = build_and_run(
        "v2_mod",
        "@main 0\n  = 0 #0\n  = 1 #0\n  ^ < 1 #1000000\n    % 2 1 #7\n    + 0 0 2\n    + 1 1 #1\n  p 0\n  p \"\\n\"\n",
    );
    assert_eq!(out, "2999997\n");
}

#[test]
fn v2_array_store_load_and_call() {
    let out = build_and_run(
        "v2_arr",
        "@fill 2\n  = 2 #0\n  ^ < 2 1\n    * 3 2 #8\n    + 3 0 3\n    s 3 #0 1\n    + 2 2 #1\n  r #0\n@main 0\n  c 0 @alloc #80\n  c _ @fill 0 #10\n  l 1 0 #9\n  p 1\n  p \"\\n\"\n",
    );
    assert_eq!(out, "10\n");
}

#[test]
fn v2_reports_bad_instruction() {
    let err = check_fails("v2_bad", "@main 0\n  zz 1 2\n");
    assert!(err.contains("unknown instruction"), "{}", err);
}

#[test]
fn v2_reports_undefined_function() {
    let err = check_fails("v2_undef", "@main 0\n  c 0 @nope #1\n");
    assert!(err.contains("undefined function 'nope'"), "{}", err);
}

#[test]
fn v2_hbuf_bounds_and_values() {
    let out = build_and_run(
        "v2_hbuf",
        "@main 0\n  c 0 @hbuf #4\n  c _ @bset 0 #0 #11\n  c _ @bset 0 #3 #44\n  c 1 @blen 0\n  c 2 @bget 0 #0\n  c 3 @bget 0 #3\n  p 1\n  p \" \"\n  p 2\n  p \" \"\n  p 3\n  p \"\\n\"\n",
    );
    assert_eq!(out, "4 11 44\n");
}

#[test]
fn v2_string_prelude() {
    let out = build_and_run(
        "v2_str",
        "@main 0\n  c 0 @alloc #64\n  c 1 @str_cat 0 \"ab\" \"cd\"\n  c _ @prints 0\n  p \" \"\n  p 1\n  p \"\\n\"\n  c 2 @atoi \"1234\"\n  p 2\n  p \"\\n\"\n  c 3 @str_eq 0 \"abcd\"\n  c 4 @str_find 0 \"cd\"\n  p 3\n  p \" \"\n  p 4\n  p \"\\n\"\n",
    );
    assert_eq!(out, "abcd 4\n1234\n1 2\n");
}

#[test]
fn v2_clock_and_sleep() {
    let out = build_and_run(
        "v2_clock",
        "@main 0\n  c 0 @now_ms\n  c _ @sleep_ms #30\n  c 1 @now_ms\n  - 2 1 0\n  ? >= 2 #20\n    p \"ok\\n\"\n  :\n    p \"bad\\n\"\n",
    );
    assert_eq!(out, "ok\n");
}

#[test]
fn v2_use_inlines_module() {
    let dir = std::env::temp_dir().join(format!("ahpl-test-use-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("lib.ahpl"), "@add 2\n  + 2 0 1\n  r 2\n").unwrap();
    let main = dir.join("main.ahpl");
    fs::write(&main, "@use \"lib.ahpl\"\n@main 0\n  c 0 @add #3 #4\n  p 0\n  p \"\\n\"\n").unwrap();
    let bin = dir.join("main");
    let out = Command::new(env!("CARGO_BIN_EXE_ahpl"))
        .args(["build", main.to_str().unwrap(), "-o", bin.to_str().unwrap()])
        .output()
        .expect("run ahpl build");
    assert!(out.status.success(), "build failed: {}", String::from_utf8_lossy(&out.stderr));
    let run = Command::new(&bin).output().expect("run built binary");
    assert!(run.status.success());
    assert_eq!(String::from_utf8_lossy(&run.stdout), "7\n");
}

#[test]
fn v2_syscall_returns_pid_and_negative_errno() {
    let out = build_and_run(
        "v2_syscall",
        "@main 0\n  c 0 @syscall #20\n  p 0\n  p \"\\n\"\n  c 1 @syscall #6 #999999\n  p 1\n  p \"\\n\"\n",
    );
    let mut lines = out.lines();
    let pid: i64 = lines.next().unwrap().parse().unwrap();
    assert!(pid > 0);
    assert_eq!(lines.next().unwrap(), "-9");
}

#[test]
fn v2_syscall_arity_is_checked() {
    let err = check_fails("v2_sysc_arity", "@main 0\n  c 0 @syscall\n");
    assert!(err.contains("syscall takes 1 to 7 arguments"), "{}", err);
}

#[test]
fn nginx_example_compiles() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = Command::new(env!("CARGO_BIN_EXE_ahpl"))
        .args(["check", root.join("examples/nginx.ahpl").to_str().unwrap()])
        .output()
        .expect("run ahpl check");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn ahpkg_new_add_build_run() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = std::env::temp_dir().join(format!("ahpl-test-pkg-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let ahpkg = dir.join("ahpkg");
    let out = Command::new(env!("CARGO_BIN_EXE_ahpl"))
        .args(["build", root.join("pkg/ahpkg.ahpl").to_str().unwrap(), "-o", ahpkg.to_str().unwrap()])
        .output()
        .expect("build ahpkg");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));

    let run = |args: &[&str]| -> std::process::Output {
        Command::new(&ahpkg).args(args).current_dir(&dir).output().expect("run ahpkg")
    };
    let out = run(&["new", "demo"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));

    let proj = dir.join("demo");
    fs::create_dir_all(proj.join("lib")).unwrap();
    fs::write(proj.join("lib/util.ahpl"), "@add 2\n  + 2 0 1\n  r 2\n").unwrap();
    fs::write(
        proj.join("ahpl.pkg"),
        format!(
            "name demo\nversion 0.1.0\nmain main.ahpl\ncompiler {}\n",
            env!("CARGO_BIN_EXE_ahpl")
        ),
    )
    .unwrap();
    fs::write(proj.join("main.ahpl"), "@main 0\n  c 0 @add #20 #22\n  p 0\n  p \"\\n\"\n").unwrap();

    let out = Command::new(&ahpkg).args(["add", "util", "lib/util.ahpl"]).current_dir(&proj).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));

    let out = Command::new(&ahpkg).args(["run"]).current_dir(&proj).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.trim_end().ends_with("42"), "stdout: {}", stdout);
}

#[test]
fn self_hosted_compiler_supports_v2() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = std::env::temp_dir().join(format!("ahpl-test-sh-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let ahplc = dir.join("ahplc");
    let out = Command::new(env!("CARGO_BIN_EXE_ahpl"))
        .args([
            "build",
            root.join("compiler/ahplc.ahpl").to_str().unwrap(),
            "-o",
            ahplc.to_str().unwrap(),
        ])
        .output()
        .expect("build ahplc");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));

    let src = dir.join("fib.ahpl");
    fs::write(
        &src,
        "@fib 1\n  ? < 0 #2\n    r 0\n  :\n    - 1 0 #1\n    c 2 @fib 1\n    - 1 0 #2\n    c 3 @fib 1\n    + 4 2 3\n    r 4\n@main 0\n  c 0 @fib #10\n  p 0\n  p \"\\n\"\n",
    )
    .unwrap();
    let bin = dir.join("fib");
    let out = Command::new(&ahplc)
        .args([src.to_str().unwrap(), bin.to_str().unwrap()])
        .output()
        .expect("run ahplc");
    assert!(out.status.success(), "ahplc failed: {}", String::from_utf8_lossy(&out.stderr));
    let _ = Command::new("codesign")
        .args(["--force", "--sign", "-", bin.to_str().unwrap()])
        .output();
    let run = Command::new(&bin).output().expect("run built binary");
    assert!(run.status.success());
    assert_eq!(String::from_utf8_lossy(&run.stdout), "55\n");
}
