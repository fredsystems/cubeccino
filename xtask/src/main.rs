// Copyright (C) 2026 Fred Clausen
// Use of this source code is governed by an MIT-style
// license that can be found in the LICENSE file or at
// https://opensource.org/licenses/MIT.

//! Build and CI orchestration tool for the Cubeccino workspace.
//!
//! This is a `cargo xtask` binary -- run it with `cargo xtask <subcommand>`.
//! It provides subcommands for building, testing, linting, formatting,
//! generating coverage reports, checking dependencies and compiling the
//! stylesheet.
//!
//! This crate is **not** production code. `color-eyre` is acceptable here.

use std::{
    io,
    path::{Path, PathBuf},
    process::{Output, Stdio},
};

use clap::{Parser, Subcommand, ValueEnum};
use clap_verbosity_flag::{InfoLevel, Verbosity};
use color_eyre::{Result, eyre::eyre};
use duct::cmd;
use tracing::level_filters::LevelFilter;
use tracing_log::AsTrace;

fn main() -> Result<()> {
    color_eyre::install()?;
    let args = Args::parse();
    tracing_subscriber::fmt()
        .with_max_level(args.log_level())
        .without_time()
        .init();

    if let Err(err) = args.run() {
        tracing::error!("{err}");
        std::process::exit(1);
    }
    Ok(())
}

/// CLI argument parser for `cargo xtask`.
#[derive(Debug, Parser)]
#[command(bin_name = "cargo xtask", styles = clap_cargo::style::CLAP_STYLING)]
struct Args {
    /// The subcommand to run.
    #[command(subcommand)]
    command: Command,

    /// Verbosity level; repeat `-v` to increase, `-q` to decrease.
    #[command(flatten)]
    verbosity: Verbosity<InfoLevel>,
}

impl Args {
    fn run(self) -> Result<()> {
        self.command.run()
    }

    fn log_level(&self) -> LevelFilter {
        self.verbosity.log_level_filter().as_trace()
    }
}

#[derive(Clone, Debug, Subcommand)]
enum Command {
    /// Run the full CI pipeline (lint, rustdoc, deny, machete, app checks, build, test)
    ///
    /// For pre-commit hooks use `cargo xtask precommit` instead -- it skips
    /// checks already covered by separate pre-commit hooks (clippy, rustfmt,
    /// typos, markdownlint).
    Ci,

    /// Build the library crates and xtask with all features
    #[command(visible_alias = "b")]
    Build,

    /// Clippy (warnings denied) over the library crates and xtask
    ///
    /// Does not touch the app crate, whose renderer features need the
    /// dev shell's native libraries; see `check-app`.
    #[command(visible_alias = "c")]
    Check,

    /// A wasm32 library check, then clippy (warnings denied) over the app crate for every renderer
    ///
    /// First compile-checks the library crates for wasm32, then runs clippy
    /// once per renderer feature (`web` on wasm32, `desktop` on the host)
    /// plus once with no features. Needs the Nix dev shell.
    #[command(visible_alias = "ca")]
    CheckApp,

    /// Verify the library crates compile on the MSRV toolchain (`cargo check`, no clippy)
    #[command(visible_alias = "cm")]
    CheckMsrv,

    /// Build the workspace rustdoc with warnings denied
    #[command(visible_alias = "cdo")]
    CheckDocs,

    /// Generate an lcov code coverage report at `target/lcov.info`
    #[command(visible_alias = "cov")]
    Coverage,

    /// Compile the Tailwind stylesheet to `cubeccino/assets/main.css`
    Css {
        /// Recompile whenever a source file changes.
        #[arg(long)]
        watch: bool,

        /// Minify the output (release builds).
        #[arg(long)]
        minify: bool,
    },

    /// Serve the app with hot reload, recompiling the stylesheet on change
    ///
    /// Runs Tailwind in watch mode alongside `dx serve` and stops Tailwind
    /// when `dx` exits.
    #[command(visible_alias = "s")]
    Serve {
        /// The renderer to serve.
        #[arg(long, value_enum, default_value_t = ServePlatform::Web)]
        platform: ServePlatform,
    },

    /// Check dependency licences, advisories, bans and sources with `cargo-deny`
    #[command(visible_alias = "cd")]
    Deny,

    /// Check for unused dependencies with `cargo-machete`
    #[command(visible_alias = "m")]
    Machete,

    /// Lint clippy, formatting, typos and markdown
    #[command(visible_alias = "l")]
    Lint,

    /// Run clippy over the whole workspace (libraries and app)
    #[command(visible_alias = "cl")]
    LintClippy,

    /// Check for formatting issues
    #[command(visible_alias = "lf")]
    LintFormatting,

    /// Lint markdown files
    #[command(visible_alias = "md")]
    LintMarkdown,

    /// Check for typos
    #[command(visible_alias = "lt")]
    LintTypos,

    /// Apply clippy's machine-applicable fixes to the library crates
    #[command(visible_alias = "fc")]
    FixClippy,

    /// Fix formatting issues
    #[command(visible_alias = "fmt")]
    FixFormatting,

    /// Fix typos
    #[command(visible_alias = "typos")]
    FixTypos,

    /// Run every test (nextest + doctests)
    #[command(visible_alias = "t")]
    Test,

    /// Run doctests
    #[command(visible_alias = "td")]
    TestDocs,

    /// Run unit and integration tests under cargo-nextest
    #[command(visible_alias = "tl")]
    TestLibs,

    /// Compile all benchmarks without running them
    #[command(visible_alias = "bc")]
    BenchCompile,

    /// Lightweight pre-commit check (test + machete)
    #[command(visible_alias = "pc")]
    Precommit,
}

impl Command {
    fn run(self) -> Result<()> {
        match self {
            Self::Ci => ci(),
            Self::Build => build(),
            Self::Check => check(),
            Self::CheckApp => check_app(),
            Self::CheckMsrv => check_msrv(),
            Self::CheckDocs => check_docs(),
            Self::Coverage => coverage(),
            Self::Css { watch, minify } => {
                css(CssMode::from_flag(watch), CssOutput::from_flag(minify))
            }
            Self::Serve { platform } => serve(platform),
            Self::Deny => deny(),
            Self::Machete => machete(),
            Self::Lint => lint(),
            Self::LintClippy => lint_clippy(),
            Self::LintFormatting => lint_format(),
            Self::LintMarkdown => lint_markdown(),
            Self::LintTypos => lint_typos(),
            Self::FixClippy => fix_clippy(),
            Self::FixFormatting => fix_format(),
            Self::FixTypos => fix_typos(),
            Self::Test => test(),
            Self::TestDocs => test_docs(),
            Self::TestLibs => test_libs(),
            Self::BenchCompile => bench_compile(),
            Self::Precommit => precommit(),
        }
    }
}

/// The package selection of every `--all-features` gate: the whole workspace
/// except the app crate.
///
/// The app's `web`, `desktop` and `mobile` features each select a different
/// Dioxus renderer, so `--all-features` is not a meaningful combination for
/// it. The app is covered per renderer by [`check_app`] and with no features
/// by [`test_libs`] / [`test_docs`].
const LIB_SCOPE: [&str; 3] = ["--workspace", "--exclude", APP_PACKAGE];

/// The Dioxus application crate.
const APP_PACKAGE: &str = "cubeccino";

/// One renderer build of the app crate that [`check_app`] lints.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct AppTarget {
    /// The app feature selecting the renderer, or `None` for no features.
    feature: Option<&'static str>,
    /// An explicit `--target` triple, or `None` for the host.
    target: Option<&'static str>,
}

/// Every renderer combination the app must lint cleanly under.
///
/// `mobile` is deliberately absent: it needs the Android/iOS toolchains,
/// which arrive with the mobile versions of the plan.
const APP_TARGETS: [AppTarget; 3] = [
    AppTarget {
        feature: None,
        target: None,
    },
    AppTarget {
        feature: Some("web"),
        target: Some(WASM_TARGET),
    },
    AppTarget {
        feature: Some("desktop"),
        target: None,
    },
];

/// The library crates that must build for wasm32 with no features.
///
/// [`check_app`] checks them directly and without features, so their own
/// wasm32 build is covered regardless of which crates and features the app
/// pulls in. Every `cubeccino-*` crate other than the app is either here or
/// in `WASM_EXCLUDED`.
const WASM_LIBRARIES: [&str; 5] = [
    "cubeccino-core",
    "cubeccino-scramble",
    "cubeccino-stackmat",
    "cubeccino-stats",
    "cubeccino-timer",
];

/// The library crates that are deliberately not built for wasm32.
///
/// `cubeccino-store` is reachable only through the app's `server` feature, so
/// it never ships in a browser bundle.
///
/// Only a test reads this list, to keep every crate classified one way or the
/// other, so it is compiled for tests alone.
#[cfg(test)]
const WASM_EXCLUDED: [&str; 1] = ["cubeccino-store"];

/// The wasm32 target the browser renderer is built for.
const WASM_TARGET: &str = "wasm32-unknown-unknown";

/// The `cargo check` arguments building every [`WASM_LIBRARIES`] crate for
/// wasm32 in one invocation.
///
/// Default target selection and no features: test and bench targets pull
/// host-only dev-dependencies that do not build for wasm32. This is a compile
/// check only; code that compiles for wasm32 but panics at run time, such as
/// reading a clock, is not caught.
fn wasm_library_check_args() -> Vec<&'static str> {
    let mut args = vec!["check"];
    for library in WASM_LIBRARIES {
        args.extend(["-p", library]);
    }
    args.extend(["--target", WASM_TARGET]);
    args
}

/// The `cargo clippy` arguments for one [`AppTarget`].
///
/// A wasm32 build uses cargo's default target selection (library and
/// binaries): test and bench targets pull host-only dev-dependencies that do
/// not build for wasm32.
fn app_clippy_args(app: AppTarget) -> Vec<&'static str> {
    let mut args = vec!["clippy", "-p", APP_PACKAGE];
    if let Some(feature) = app.feature {
        args.extend(["--features", feature]);
    }
    if let Some(target) = app.target {
        args.extend(["--target", target]);
    } else {
        args.push("--all-targets");
    }
    args.extend(["--", "-D", "warnings"]);
    args
}

/// Whether [`css`] keeps running and recompiles on change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CssMode {
    /// Compile once and exit.
    Once,
    /// Recompile on change until stdin closes.
    ///
    /// Tailwind exits on stdin EOF, which stops a watcher orphaned by its
    /// parent going away. `cargo xtask css --watch` hands it the terminal's
    /// stdin; [`serve`] hands it a pipe it owns.
    Watch,
}

impl CssMode {
    const fn from_flag(watch: bool) -> Self {
        if watch { Self::Watch } else { Self::Once }
    }
}

/// Whether [`css`] minifies its output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CssOutput {
    Readable,
    Minified,
}

impl CssOutput {
    const fn from_flag(minify: bool) -> Self {
        if minify {
            Self::Minified
        } else {
            Self::Readable
        }
    }
}

/// The Tailwind input stylesheet.
const CSS_INPUT: &str = "cubeccino/styles/main.css";
/// The compiled stylesheet the app loads as an asset.
const CSS_OUTPUT: &str = "cubeccino/assets/main.css";

/// The `tailwindcss` arguments for a given mode and output style.
fn css_args(mode: CssMode, output: CssOutput) -> Vec<&'static str> {
    let mut args = vec!["-i", CSS_INPUT, "-o", CSS_OUTPUT];
    if output == CssOutput::Minified {
        args.push("--minify");
    }
    match mode {
        CssMode::Once => {}
        CssMode::Watch => args.push("--watch"),
    }
    args
}

/// The `dx serve` platform selected by `cargo xtask serve`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum ServePlatform {
    /// The browser renderer.
    Web,
    /// The native desktop renderer.
    Desktop,
}

/// The `tailwindcss` arguments for the stylesheet watcher [`serve`] runs.
///
/// Bare `--watch`: Tailwind exits when its stdin closes. [`serve`] owns the
/// watcher's stdin pipe, so it neither exits early when xtask's own stdin is
/// closed, e.g. under `</dev/null`, nor outlives an xtask that dies.
fn serve_watcher_args() -> Vec<&'static str> {
    css_args(CssMode::Watch, CssOutput::Readable)
}

/// The `dx` arguments serving the app on one [`ServePlatform`].
fn serve_args(platform: ServePlatform) -> Vec<&'static str> {
    let platform = match platform {
        ServePlatform::Web => "web",
        ServePlatform::Desktop => "desktop",
    };
    vec!["serve", "--package", APP_PACKAGE, "--platform", platform]
}

/// The workspace root, where every path in this file is relative to.
///
/// `cargo xtask` keeps the caller's working directory, so a bare relative
/// path only works from the root. The xtask crate sits directly below the
/// root, which makes its manifest directory's parent the root regardless of
/// where the command is run from.
///
/// The manifest directory is read from the environment at run time: `cargo
/// run` sets it to the checkout actually being built. The compile-time value
/// is only a fallback, because a build directory shared between worktrees can
/// hold a binary compiled for another checkout.
fn workspace_root() -> Result<PathBuf> {
    let manifest_dir = std::env::var_os("CARGO_MANIFEST_DIR")
        .map_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")), PathBuf::from);
    root_from_manifest_dir(&manifest_dir)
}

/// The workspace root for the xtask crate's manifest directory `dir`.
fn root_from_manifest_dir(dir: &Path) -> Result<PathBuf> {
    dir.parent().map(Path::to_path_buf).ok_or_else(|| {
        eyre!(
            "the xtask manifest directory {} has no parent",
            dir.display()
        )
    })
}

/// Whether the compiled stylesheet at `output` still has to be generated.
fn css_is_missing(output: &Path) -> bool {
    !output.exists()
}

/// Compile the stylesheet once if it has not been generated yet.
///
/// The app embeds it with `asset!`, which fails the build when the file is
/// absent, so every path that compiles the app calls this first.
fn ensure_css() -> Result<()> {
    if css_is_missing(&workspace_root()?.join(CSS_OUTPUT)) {
        tracing::info!("compiling the missing stylesheet {CSS_OUTPUT}");
        css(CssMode::Once, CssOutput::Readable)?;
    }
    Ok(())
}

/// Run the full CI pipeline.
///
/// Ordered for fast feedback: lint first (cheapest), then rustdoc, the
/// dependency policy gates, the per-renderer app lint, and only then the
/// build and the test suite.
fn ci() -> Result<()> {
    lint()?;
    check_docs()?;
    deny()?;
    machete()?;
    build()?;
    test()?;
    bench_compile()?;
    Ok(())
}

/// Build the library crates and xtask with all features.
fn build() -> Result<()> {
    let mut args = vec!["build"];
    args.extend(LIB_SCOPE);
    args.extend(["--all-targets", "--all-features"]);
    run_cargo(args)
}

/// Clippy with warnings denied over [`LIB_SCOPE`].
///
/// This is what the cross-platform CI matrix runs on every OS, so it must
/// not need the dev shell's native libraries.
fn check() -> Result<()> {
    let mut args = vec!["clippy"];
    args.extend(LIB_SCOPE);
    args.extend(["--all-targets", "--all-features", "--", "-D", "warnings"]);
    run_cargo(args)
}

/// A wasm32 compile check of the [`WASM_LIBRARIES`], then clippy with warnings
/// denied over the app crate, once per [`APP_TARGETS`].
///
/// The library check runs first because it is the cheapest gate.
fn check_app() -> Result<()> {
    ensure_css()?;
    run_cargo(wasm_library_check_args())?;
    for app in APP_TARGETS {
        run_cargo(app_clippy_args(app))?;
    }
    Ok(())
}

/// Verify the library crates compile on the MSRV toolchain.
///
/// Deliberately `cargo check`, not clippy, with warnings not denied: the MSRV
/// contract is "it builds on `rust-version`", and two drifting clippy lint
/// sets under `-D warnings` cannot both be satisfied. The caller selects the
/// toolchain (CI pins it to the workspace `rust-version`).
fn check_msrv() -> Result<()> {
    let mut args = vec!["check"];
    args.extend(LIB_SCOPE);
    args.extend(["--all-targets", "--all-features"]);
    run_cargo(args)
}

/// Build the workspace rustdoc with every rustdoc warning denied.
///
/// Catches broken and private intra-doc links, which neither clippy nor
/// `cargo check` see. The flag is set on this one invocation only.
fn check_docs() -> Result<()> {
    let mut args = vec!["doc", "--no-deps"];
    args.extend(LIB_SCOPE);
    args.push("--all-features");
    cmd("cargo", args)
        .dir(workspace_root()?)
        .env("RUSTDOCFLAGS", "-D warnings")
        .run_with_trace()?;
    Ok(())
}

/// Generate an lcov coverage report under cargo-nextest.
fn coverage() -> Result<()> {
    ensure_css()?;
    run_cargo(vec![
        "llvm-cov",
        "nextest",
        "--workspace",
        "--lcov",
        "--output-path",
        "target/lcov.info",
    ])
}

/// Compile the Tailwind stylesheet.
fn css(mode: CssMode, output: CssOutput) -> Result<()> {
    cmd("tailwindcss", css_args(mode, output))
        .dir(workspace_root()?)
        .run_with_trace()?;
    Ok(())
}

/// Serve the app on `platform` with the stylesheet recompiling on change.
///
/// Tailwind runs in the background for as long as `dx` does; it is stopped
/// whether `dx` succeeds or fails, and `dx`'s result is returned.
///
/// The watcher's stdin is a pipe owned by this process rather than xtask's own
/// stdin. Tailwind exits when its stdin closes, so the watcher neither exits
/// early when xtask's stdin is closed (for example under `</dev/null`) nor
/// outlives an xtask that dies without cleaning up: the operating system
/// closes the pipe and Tailwind exits.
fn serve(platform: ServePlatform) -> Result<()> {
    ensure_css()?;
    let root = workspace_root()?;
    let mut tailwind = std::process::Command::new("tailwindcss");
    tailwind
        .args(serve_watcher_args())
        .current_dir(&root)
        .stdin(Stdio::piped());
    tracing::info!("running command: {:?}", tailwind);
    let mut watcher = tailwind.spawn()?;
    let dx = cmd("dx", serve_args(platform)).dir(&root).run_with_trace();
    // Tailwind is useless without `dx`; a failure to stop it must not hide
    // the result of the serve itself. Closing its stdin first lets it exit on
    // its own; the kill covers a watcher that is slow to notice.
    drop(watcher.stdin.take());
    if let Err(err) = watcher.kill() {
        tracing::warn!("failed to stop tailwindcss: {err}");
    }
    if let Err(err) = watcher.wait() {
        tracing::warn!("failed to reap tailwindcss: {err}");
    }
    dx?;
    Ok(())
}

/// Check licence compatibility and known-vulnerable dependencies.
fn deny() -> Result<()> {
    run_cargo(vec!["deny", "check"])
}

/// Check for unused dependencies.
fn machete() -> Result<()> {
    cmd!("cargo-machete")
        .dir(workspace_root()?)
        .run_with_trace()?;
    Ok(())
}

/// Lint clippy, formatting, typos and markdown.
fn lint() -> Result<()> {
    lint_clippy()?;
    lint_format()?;
    lint_typos()?;
    lint_markdown()
}

/// Clippy over the libraries ([`check`]) and every app renderer ([`check_app`]).
fn lint_clippy() -> Result<()> {
    check()?;
    check_app()
}

/// Apply clippy's machine-applicable fixes over [`LIB_SCOPE`].
fn fix_clippy() -> Result<()> {
    let mut args = vec!["clippy"];
    args.extend(LIB_SCOPE);
    args.extend([
        "--all-targets",
        "--all-features",
        "--fix",
        "--allow-dirty",
        "--allow-staged",
        "--",
        "-D",
        "warnings",
    ]);
    run_cargo(args)
}

/// Check formatting.
fn lint_format() -> Result<()> {
    run_cargo(vec!["fmt", "--all", "--check"])
}

/// Fix formatting.
fn fix_format() -> Result<()> {
    run_cargo(vec!["fmt", "--all"])
}

/// Lint markdown files with markdownlint-cli2.
///
/// The globs exclude build output, the direnv cache (which holds full copies
/// of the flake inputs) and vendored `node_modules`.
fn lint_markdown() -> Result<()> {
    cmd!(
        "markdownlint-cli2",
        "**/*.md",
        "!target",
        "!**/target",
        "!.direnv",
        "!**/.direnv",
        "!**/node_modules"
    )
    .dir(workspace_root()?)
    .run_with_trace()?;
    Ok(())
}

/// Check for typos.
fn lint_typos() -> Result<()> {
    cmd!("typos").dir(workspace_root()?).run_with_trace()?;
    Ok(())
}

/// Fix typos.
fn fix_typos() -> Result<()> {
    cmd!("typos", "-w")
        .dir(workspace_root()?)
        .run_with_trace()?;
    Ok(())
}

/// Run every test: nextest, then doctests.
fn test() -> Result<()> {
    test_libs()?;
    test_docs()
}

/// Run doctests: the libraries with all features, the app with none.
fn test_docs() -> Result<()> {
    let mut libs = vec!["test"];
    libs.extend(LIB_SCOPE);
    libs.extend(["--doc", "--all-features"]);
    run_cargo(libs)?;
    if package_has_lib_target(APP_PACKAGE)? {
        ensure_css()?;
        run_cargo(vec!["test", "-p", APP_PACKAGE, "--doc"])?;
    }
    Ok(())
}

/// Whether the app crate currently has a library target (doctests only run
/// on library targets, and `cargo test --doc` errors without one).
fn package_has_lib_target(package: &str) -> Result<bool> {
    Ok(workspace_root()?
        .join(package)
        .join("src")
        .join("lib.rs")
        .exists())
}

/// Run unit and integration tests under cargo-nextest.
///
/// Two passes: the libraries with all features, then the app with no
/// features (see [`LIB_SCOPE`] for why the app is never built with all
/// features). Explicit target flags exclude benchmarks; benchmark
/// compilation is verified separately by [`bench_compile`].
fn test_libs() -> Result<()> {
    let mut libs = vec!["nextest", "run", "--no-tests", "warn"];
    libs.extend(LIB_SCOPE);
    libs.extend(["--lib", "--bins", "--tests", "--examples", "--all-features"]);
    run_cargo(libs)?;

    // Default target selection for the app: it may not have a library target,
    // and cargo's defaults already leave benchmarks out.
    ensure_css()?;
    run_cargo(vec![
        "nextest",
        "run",
        "--no-tests",
        "warn",
        "-p",
        APP_PACKAGE,
    ])
}

/// Compile all benchmarks without running them.
fn bench_compile() -> Result<()> {
    let mut args = vec!["bench", "--no-run"];
    args.extend(LIB_SCOPE);
    run_cargo(args)
}

/// Lightweight pre-commit check.
///
/// The separate pre-commit hooks already run clippy, rustfmt, typos and
/// markdownlint, so this runs only what they do not: the test suite and the
/// unused-dependency check.
fn precommit() -> Result<()> {
    test()?;
    machete()
}

/// Run a cargo subcommand in the workspace root.
///
/// Package selection, `deny.toml` discovery and relative output paths such as
/// the coverage report all depend on the working directory, so no cargo
/// invocation inherits the caller's.
fn run_cargo(args: Vec<&str>) -> Result<()> {
    cmd("cargo", args).dir(workspace_root()?).run_with_trace()?;
    Ok(())
}

/// An extension trait for `duct::Expression` that logs the command before
/// running it.
trait ExpressionExt {
    /// Run the command, logging it first (and again on failure).
    fn run_with_trace(&self) -> io::Result<Output>;
}

impl ExpressionExt for duct::Expression {
    fn run_with_trace(&self) -> io::Result<Output> {
        tracing::info!("running command: {:?}", self);
        self.run().inspect_err(|_| {
            // The command may have scrolled off the screen, so repeat it here.
            tracing::error!("failed to run command: {:?}", self);
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{
        APP_TARGETS, AppTarget, Args, CSS_INPUT, Command, CssMode, CssOutput, ServePlatform,
        WASM_EXCLUDED, WASM_LIBRARIES, app_clippy_args, css_args, css_is_missing,
        root_from_manifest_dir, serve_args, serve_watcher_args, wasm_library_check_args,
        workspace_root,
    };
    use clap::{CommandFactory, Parser};
    use std::path::Path;

    #[test]
    fn cli_definition_is_consistent() {
        Args::command().debug_assert();
    }

    #[test]
    fn app_without_features_lints_all_targets_on_the_host() {
        assert_eq!(
            app_clippy_args(AppTarget {
                feature: None,
                target: None
            }),
            [
                "clippy",
                "-p",
                "cubeccino",
                "--all-targets",
                "--",
                "-D",
                "warnings"
            ]
        );
    }

    #[test]
    fn web_app_lints_default_targets_on_wasm32() {
        assert_eq!(
            app_clippy_args(AppTarget {
                feature: Some("web"),
                target: Some("wasm32-unknown-unknown")
            }),
            [
                "clippy",
                "-p",
                "cubeccino",
                "--features",
                "web",
                "--target",
                "wasm32-unknown-unknown",
                "--",
                "-D",
                "warnings"
            ]
        );
    }

    #[test]
    fn every_renderer_feature_is_checked_exactly_once() {
        let features: Vec<_> = APP_TARGETS.iter().map(|app| app.feature).collect();
        assert_eq!(features, [None, Some("web"), Some("desktop")]);
    }

    #[test]
    fn wasm_libraries_are_checked_in_one_featureless_invocation() {
        assert_eq!(
            wasm_library_check_args(),
            [
                "check",
                "-p",
                "cubeccino-core",
                "-p",
                "cubeccino-scramble",
                "-p",
                "cubeccino-stackmat",
                "-p",
                "cubeccino-stats",
                "-p",
                "cubeccino-timer",
                "--target",
                "wasm32-unknown-unknown"
            ]
        );
    }

    #[test]
    fn every_library_crate_is_wasm_checked_or_explicitly_excluded() {
        let root = workspace_root().unwrap();
        let mut crates = Vec::new();
        for entry in std::fs::read_dir(&root).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if name.starts_with("cubeccino-") && path.join("Cargo.toml").exists() {
                crates.push(name);
            }
        }
        assert!(!crates.is_empty(), "found no cubeccino-* crates");
        for name in &crates {
            assert!(
                WASM_LIBRARIES.contains(&name.as_str()) || WASM_EXCLUDED.contains(&name.as_str()),
                "{name} is neither wasm32-checked nor listed in WASM_EXCLUDED"
            );
        }
        for library in WASM_LIBRARIES {
            assert!(
                crates.iter().any(|name| name == library),
                "{library} has no manifest in the workspace"
            );
        }
    }

    #[test]
    fn no_crate_is_both_wasm_checked_and_excluded() {
        for library in WASM_LIBRARIES {
            assert!(!WASM_EXCLUDED.contains(&library), "{library} is in both");
        }
    }

    #[test]
    fn css_once_readable_has_no_flags() {
        assert_eq!(
            css_args(CssMode::Once, CssOutput::Readable),
            [
                "-i",
                "cubeccino/styles/main.css",
                "-o",
                "cubeccino/assets/main.css"
            ]
        );
    }

    #[test]
    fn css_watch_minified_adds_both_flags() {
        assert_eq!(
            css_args(CssMode::Watch, CssOutput::Minified),
            [
                "-i",
                "cubeccino/styles/main.css",
                "-o",
                "cubeccino/assets/main.css",
                "--minify",
                "--watch"
            ]
        );
    }

    #[test]
    fn serve_watcher_uses_bare_watch() {
        assert_eq!(
            serve_watcher_args(),
            [
                "-i",
                "cubeccino/styles/main.css",
                "-o",
                "cubeccino/assets/main.css",
                "--watch"
            ]
        );
    }

    #[test]
    fn the_css_watch_flag_selects_the_stdin_bound_watcher() {
        assert_eq!(CssMode::from_flag(true), CssMode::Watch);
        assert_eq!(CssMode::from_flag(false), CssMode::Once);
    }

    #[test]
    fn css_flags_parse() {
        let args = Args::try_parse_from(["cargo xtask", "css", "--watch"]).unwrap();
        let Command::Css { watch, minify } = args.command else {
            panic!("expected the css subcommand");
        };
        assert!(watch);
        assert!(!minify);
    }

    #[test]
    fn existing_stylesheet_is_not_missing() {
        let existing = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        assert!(!css_is_missing(&existing));
    }

    #[test]
    fn absent_stylesheet_is_missing() {
        let absent = Path::new(env!("CARGO_MANIFEST_DIR")).join("no-such-stylesheet.css");
        assert!(css_is_missing(&absent));
    }

    #[test]
    fn serving_web_selects_the_web_platform() {
        assert_eq!(
            serve_args(ServePlatform::Web),
            ["serve", "--package", "cubeccino", "--platform", "web"]
        );
    }

    #[test]
    fn serving_desktop_selects_the_desktop_platform() {
        assert_eq!(
            serve_args(ServePlatform::Desktop),
            ["serve", "--package", "cubeccino", "--platform", "desktop"]
        );
    }

    #[test]
    fn serve_defaults_to_the_web_platform() {
        let args = Args::try_parse_from(["cargo xtask", "serve"]).unwrap();
        let Command::Serve { platform } = args.command else {
            panic!("expected the serve subcommand");
        };
        assert_eq!(platform, ServePlatform::Web);
    }

    #[test]
    fn serve_accepts_the_desktop_platform() {
        let args = Args::try_parse_from(["cargo xtask", "serve", "--platform", "desktop"]).unwrap();
        let Command::Serve { platform } = args.command else {
            panic!("expected the serve subcommand");
        };
        assert_eq!(platform, ServePlatform::Desktop);
    }

    #[test]
    fn workspace_root_holds_the_manifest_and_the_stylesheet_source() {
        let root = workspace_root().unwrap();
        assert!(root.join("Cargo.toml").exists());
        assert!(root.join(CSS_INPUT).exists());
    }

    #[test]
    fn root_is_the_parent_of_the_manifest_directory() {
        let root = root_from_manifest_dir(Path::new("/work/cubeccino/xtask")).unwrap();
        assert_eq!(root, Path::new("/work/cubeccino"));
    }

    #[test]
    fn manifest_directory_without_a_parent_is_an_error() {
        assert!(root_from_manifest_dir(Path::new("/")).is_err());
    }
}
