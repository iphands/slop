//! Embeds the git revision as `GLASS_GIT_SHA` (`<short-sha>[-dirty]`, or `unknown`) so a running
//! glassd can prove which build it is (RULES Rule A, "build actually loaded").

use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn main() {
    let sha = git(&["rev-parse", "--short", "HEAD"]);
    let version = match sha {
        Some(sha) => {
            // Dirty = uncommitted changes anywhere under glass/ (this sub-project).
            let dirty = git(&["status", "--porcelain", "--", ".."])
                .map(|s| !s.is_empty())
                .unwrap_or(false);
            if dirty { format!("{sha}-dirty") } else { sha }
        }
        None => "unknown".to_string(),
    };
    println!("cargo:rustc-env=GLASS_GIT_SHA={version}");

    // Re-run when HEAD moves (checkout or commit) or the index changes (staging).
    let mut watch = vec![
        "HEAD".to_string(),
        "index".to_string(),
        "packed-refs".to_string(),
    ];
    if let Some(r) = git(&["symbolic-ref", "-q", "HEAD"]) {
        watch.push(r);
    }
    for w in watch {
        if let Some(p) = git(&["rev-parse", "--path-format=absolute", "--git-path", &w]) {
            println!("cargo:rerun-if-changed={p}");
        }
    }
    println!("cargo:rerun-if-changed=build.rs");
}
