//! Build script. Two jobs:
//!
//! 1. Make cargo re-evaluate the crate when `TRACKSIDE_DEV` changes so the self-updater's
//!    `option_env!("TRACKSIDE_DEV")` dev-build guard can't get stuck as a stale cached value when
//!    switching between dev builds (Build-Trackside.ps1 sets it) and release builds (the release
//!    tool doesn't).
//!
//! 2. Stamp the short git commit into the binary as `TRACKSIDE_BUILD`, so the boot banner can say
//!    WHICH build a log came from. Same-tag hotfixes reuse the version string - 1.0.7 shipped two
//!    of them - so "Trackside v1.0.8" alone cannot tell an original from a hotfix, and the archived
//!    .pdb for one will not symbolize a stack from the other. Without this stamp the per-release
//!    symbols are only half useful.
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=TRACKSIDE_DEV");

    let commit = Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".to_string());

    // Mark a dirty tree so a hand-built DLL is never mistaken for the tagged commit it sits on.
    let dirty = Command::new("git")
        .args(["status", "--porcelain", "--untracked-files=no"])
        .output()
        .ok()
        .map(|o| !o.stdout.is_empty())
        .unwrap_or(false);

    let stamp = if dirty { format!("{commit}+") } else { commit };
    println!("cargo:rustc-env=TRACKSIDE_BUILD={stamp}");

    // HEAD moves without any tracked source changing (a new commit, a checkout), and the stamp has
    // to follow it - otherwise a rebuild bakes in a stale commit id, which is worse than no stamp at
    // all because it points confidently at the wrong .pdb.
    //
    // Resolve every path with `git rev-parse --git-path`, never by joining onto one git dir. Two
    // layouts break the naive approach and BOTH exist in this project:
    //   * a WORKTREE's .git is a FILE holding a gitdir: pointer, so "../.git/HEAD" does not exist;
    //   * in a worktree, HEAD is per-worktree but refs/heads/<branch> lives in the COMMON dir, so
    //     joining the ref onto --absolute-git-dir points at a file that is never written.
    // The first cost a stale stamp on the private clone; the second cost one HERE, on a worktree,
    // after the first fix was assumed to generalise.
    //
    // HEAD alone is not enough either: it changes on a branch SWITCH, while a new COMMIT on the
    // current branch only rewrites refs/heads/<branch>.
    let git_path = |arg: &str| -> Option<std::path::PathBuf> {
        Command::new("git")
            .args(["rev-parse", "--git-path", arg])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| std::path::PathBuf::from(s.trim()))
            .filter(|p| p.exists())
    };
    let mut watch: Vec<std::path::PathBuf> = ["HEAD", "packed-refs"].iter().filter_map(|a| git_path(a)).collect();
    if let Some(r) = Command::new("git")
        .args(["symbolic-ref", "--quiet", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        if let Some(p) = git_path(&r) {
            watch.push(p);
        }
    }
    for p in watch {
        println!("cargo:rerun-if-changed={}", p.display());
    }

    // Compile the tiny MSVC SEH helper (`__try/__except`) so Rust hooks and pumps can
    // catch hardware exceptions cleanly without taking down the game process.
    let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR unset"));
    let src = std::path::Path::new("src").join("seh_guard.c");
    let obj = out_dir.join("seh_guard.obj");
    let lib = out_dir.join("seh_guard.lib");
    println!("cargo:rerun-if-changed={}", src.display());

    let cl_status = Command::new("cl.exe")
        .args(["/nologo", "/c", "/O2", "/MD"])
        .arg(format!("/Fo{}", obj.display()))
        .arg(&src)
        .status()
        .expect("failed to invoke cl.exe for seh_guard.c");
    assert!(cl_status.success(), "cl.exe failed compiling seh_guard.c");

    let lib_status = Command::new("lib.exe")
        .arg("/nologo")
        .arg(format!("/OUT:{}", lib.display()))
        .arg(&obj)
        .status()
        .expect("failed to invoke lib.exe for seh_guard.lib");
    assert!(lib_status.success(), "lib.exe failed archiving seh_guard.lib");

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=seh_guard");
}
