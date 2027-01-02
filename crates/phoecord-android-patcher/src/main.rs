//! `phoecord-android-patcher --loader <libpcl.so> --out <folder> [--keystore <path>]
//! [--one-apk beside|instead] <base.apk> <split.apk>...`: the command line over the library of the same name.

mod cli;

use std::{env, fs, process};

use anyhow::Context;
use phoecord_android_patcher::{Font, Job, Progress, default_keystore, patch, patch_one};

fn main() {
    if let Err(err) = run() {
        eprintln!("error: {err:#}");
        process::exit(1);
    }
}

fn run() -> anyhow::Result<()> {
    let args = cli::Args::parse(env::args_os().skip(1))?;
    let keystore = match args.keystore {
        Some(path) => path,
        None => default_keystore().context("pass --keystore")?,
    };
    let loader =
        fs::read(&args.loader).with_context(|| format!("reading {}", args.loader.display()))?;
    let read = |path: &std::path::PathBuf| {
        fs::read(path).with_context(|| format!("reading {}", path.display()))
    };
    // A font that cannot be used is said so, and Discord keeps its own.
    let font = match &args.font {
        None => None,
        Some(path) => {
            let bold = args.font_bold.as_ref().map(read).transpose()?;
            match Font::new(read(path)?, bold) {
                Ok(font) => Some(font),
                Err(why) => {
                    eprintln!("the font is not used, Discord keeps its own: {why}");
                    None
                }
            }
        }
    };
    let job = Job {
        apks: &args.apks,
        loader: &loader,
        keystore: &keystore,
        out: &args.out,
        font: font.as_ref(),
    };
    if let Some(way) = args.one {
        patch_one(&job, way)?;
        println!("one APK, signed with {}:", keystore.display());
        println!("adb install \"{}\"", args.out.display());
        return Ok(());
    }
    let patched = patch(&job, |step| match step {
        Progress::KeyMade(path) => println!(
            "made a new signing key at {}: keep it, updates need the same one (never share it)",
            path.display()
        ),
        Progress::Font { replaced: 0 } => {
            println!("font: none of Discord's text fonts is in these APKs, Discord keeps its own");
        }
        Progress::Font { replaced } => {
            println!("font: {replaced} of Discord's font files replaced by yours");
        }
        Progress::Signed { name, done, total } => {
            println!("[{done}/{total}] aligned and signed {}", name.display());
        }
        Progress::PhoenixForced { found: true } => {
            println!("Phoenix without Nitro: classes.dex patched to choose it on its own");
        }
        Progress::PhoenixForced { found: false } => {
            println!("Phoenix without Nitro: not used, Nitro is still needed to turn Phoenix on");
        }
        _ => {}
    })?;

    println!("signed with {}", keystore.display());
    println!(
        "a Discord on the phone that was not signed with this key (the Play Store's, for one) has \
         to be uninstalled first; then install all of them at once:\n{}",
        cli::install_command(&patched.apks)
    );
    Ok(())
}
