//! `panda` — command-line driver for the PANDA engine.
//!
//! Wraps the same Rust APIs the desktop UI will call. Useful for: smoke
//! testing the engine in CI, debugging deployment problems in the field
//! ("send me your `panda status` output"), and scripting.

use anyhow::{anyhow, Context, Result};
use clap::{Parser, Subcommand};
use panda_archive::{detect_layout, extract_to, ExtractedLayout};
use panda_core::{
    FileHash, Library, ModId, ModManifest, ModSource, PandaPaths, Profile, ProfileEntry,
    SchemaVersion,
};
use panda_deploy::Deployer;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Parser, Debug)]
#[command(
    name = "panda",
    version,
    about = "PANDA Mod Manager engine CLI",
    long_about = None,
)]
struct Cli {
    /// PANDA data directory. Defaults to ./.panda-dev-data for development.
    #[arg(
        long,
        global = true,
        env = "PANDA_DATA_DIR",
        default_value = ".panda-dev-data"
    )]
    data_dir: PathBuf,

    /// Anomaly install directory. Required for deployment commands.
    #[arg(long, global = true, env = "PANDA_ANOMALY_DIR")]
    anomaly_dir: Option<PathBuf>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Initialize the PANDA data directory layout.
    Init,
    /// List installed mods.
    List,
    /// Install a mod from a local archive file.
    Install {
        /// Path to .zip or .7z archive.
        archive: PathBuf,
        /// Override the mod id (otherwise derived from the archive name).
        #[arg(long)]
        id: Option<String>,
    },
    /// Remove a mod from the library (uninstalls it from the active profile first).
    Remove { id: String },
    /// Show the active profile's load order.
    Profile,
    /// Add a mod to the active profile.
    Enable { id: String },
    /// Remove a mod from the active profile.
    Disable { id: String },
    /// Compute (without applying) the deployment plan.
    Plan,
    /// Apply the deployment plan to the Anomaly install.
    Deploy,
    /// Show status overview (data dir, anomaly dir, mod count, deployment state).
    Status,
}

const DEFAULT_PROFILE: &str = "default";

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_target(false)
        .init();

    if let Err(err) = run() {
        eprintln!("error: {err:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    let paths = PandaPaths::new(&cli.data_dir);
    let library = Library::new(paths.clone());

    match cli.command {
        Command::Init => {
            library.ensure_layout()?;
            // Seed an empty default profile if missing.
            let profile_path = paths.profile_file(DEFAULT_PROFILE);
            if !profile_path.exists() {
                Profile::new(DEFAULT_PROFILE).save(&profile_path)?;
            }
            println!("initialized PANDA data at {}", cli.data_dir.display());
        }
        Command::List => {
            library.ensure_layout()?;
            let mods = library.scan()?;
            if mods.is_empty() {
                println!("no mods installed");
            } else {
                for m in mods {
                    println!(
                        "{:<24}  {:<30}  files={}",
                        m.id().as_str(),
                        m.manifest.display_name,
                        m.manifest.files.len(),
                    );
                }
            }
        }
        Command::Install { archive, id } => {
            library.ensure_layout()?;
            install_archive(&library, &paths, &archive, id.as_deref())?;
        }
        Command::Remove { id } => {
            let mod_id = ModId::new(id)?;
            let mut profile = load_or_init_profile(&paths)?;
            profile.remove(&mod_id);
            profile.save(&paths.profile_file(DEFAULT_PROFILE))?;
            library.remove(&mod_id)?;
            println!("removed {mod_id}");
        }
        Command::Profile => {
            let profile = load_or_init_profile(&paths)?;
            if profile.entries.is_empty() {
                println!("profile '{}' is empty", profile.name);
            } else {
                println!("profile: {}", profile.name);
                for (i, entry) in profile.entries.iter().enumerate() {
                    let marker = if entry.enabled { "[x]" } else { "[ ]" };
                    println!("  {:>3}. {marker} {}", i + 1, entry.mod_id);
                }
            }
        }
        Command::Enable { id } => {
            let mod_id = ModId::new(id)?;
            library
                .find(&mod_id)?
                .ok_or_else(|| anyhow!("no mod with id {mod_id} in library"))?;
            let mut profile = load_or_init_profile(&paths)?;
            if !profile.entries.iter().any(|e| e.mod_id == mod_id) {
                profile.entries.push(ProfileEntry {
                    mod_id: mod_id.clone(),
                    enabled: true,
                });
            } else {
                profile.set_enabled(&mod_id, true);
            }
            profile.save(&paths.profile_file(DEFAULT_PROFILE))?;
            println!("enabled {mod_id}");
        }
        Command::Disable { id } => {
            let mod_id = ModId::new(id)?;
            let mut profile = load_or_init_profile(&paths)?;
            profile.set_enabled(&mod_id, false);
            profile.save(&paths.profile_file(DEFAULT_PROFILE))?;
            println!("disabled {mod_id}");
        }
        Command::Plan => {
            let anomaly = require_anomaly(&cli.anomaly_dir)?;
            let plan = build_plan(&library, &paths, &anomaly)?;
            println!("{}", serde_json::to_string_pretty(&plan)?);
        }
        Command::Deploy => {
            let anomaly = require_anomaly(&cli.anomaly_dir)?;
            let plan = build_plan(&library, &paths, &anomaly)?;
            let action_count = plan.actions.len();
            let conflict_count = plan.conflicts.by_path.len();
            let deployer = Deployer::new(&anomaly);
            deployer.apply(&plan)?;
            println!("deployed: {action_count} action(s), {conflict_count} conflict(s)");
        }
        Command::Status => {
            library.ensure_layout()?;
            let mods = library.scan()?;
            println!("data dir: {}", cli.data_dir.display());
            println!(
                "anomaly dir: {}",
                cli.anomaly_dir
                    .as_deref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "(not set)".into())
            );
            println!("installed mods: {}", mods.len());
            let profile = load_or_init_profile(&paths)?;
            let enabled = profile.enabled_entries().count();
            println!(
                "profile '{}': {} entries, {} enabled",
                profile.name,
                profile.entries.len(),
                enabled
            );
        }
    }
    Ok(())
}

fn require_anomaly(dir: &Option<PathBuf>) -> Result<PathBuf> {
    dir.clone()
        .ok_or_else(|| anyhow!("--anomaly-dir is required (or set PANDA_ANOMALY_DIR)"))
}

fn load_or_init_profile(paths: &PandaPaths) -> Result<Profile> {
    let p = paths.profile_file(DEFAULT_PROFILE);
    if p.exists() {
        Ok(Profile::load(&p)?)
    } else {
        let prof = Profile::new(DEFAULT_PROFILE);
        prof.save(&p)?;
        Ok(prof)
    }
}

fn build_plan(
    library: &Library,
    paths: &PandaPaths,
    anomaly: &Path,
) -> Result<panda_deploy::DeployPlan> {
    let mods = library.scan()?;
    let profile = load_or_init_profile(paths)?;
    let deployer = Deployer::new(anomaly);
    Ok(deployer.plan(&profile, &mods)?)
}

/// Install a mod from a local archive. This is the engine's primary
/// "happy path" today.
fn install_archive(
    library: &Library,
    paths: &PandaPaths,
    archive: &Path,
    id_override: Option<&str>,
) -> Result<()> {
    let archive = archive
        .canonicalize()
        .with_context(|| format!("archive not found: {}", archive.display()))?;
    let stem = archive
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("mod");
    let mod_id = match id_override {
        Some(s) => ModId::new(s)?,
        None => ModId::from_name_lossy(stem),
    };

    if library.find(&mod_id)?.is_some() {
        return Err(anyhow!(
            "a mod with id '{mod_id}' is already installed; use --id to override or `panda remove` first"
        ));
    }

    let archive_hash = FileHash::of_file(&archive)?;

    // Extract to a tempdir, detect layout, then move the gamedata into the
    // library. We never keep the archive itself — saves disk and keeps the
    // library clean.
    let staging = tempfile::tempdir().context("failed to create temp dir for extraction")?;
    extract_to(&archive, staging.path())
        .with_context(|| format!("failed to extract {}", archive.display()))?;

    let layout = detect_layout(staging.path());
    let mod_root_in_staging = match layout {
        ExtractedLayout::GamedataAt { mod_root } => mod_root,
        ExtractedLayout::NoGamedata => {
            return Err(anyhow!(
                "archive contains no `gamedata/` directory; this doesn't look like an Anomaly mod"
            ));
        }
        ExtractedLayout::Ambiguous { candidates } => {
            return Err(anyhow!(
                "archive contains multiple `gamedata/` directories at the same depth ({} candidates); manual layout picking is a UI feature, not yet in the CLI",
                candidates.len()
            ));
        }
    };

    let target_dir = paths.mod_dir(&mod_id);
    std::fs::create_dir_all(target_dir.parent().unwrap())?;
    if target_dir.exists() {
        std::fs::remove_dir_all(&target_dir)?;
    }
    // Move just the gamedata/ subtree (and any sibling files we want to
    // preserve later — for now, only gamedata/).
    let src_gamedata = mod_root_in_staging.join("gamedata");
    let dst_gamedata = target_dir.join("gamedata");
    std::fs::create_dir_all(&target_dir)?;
    copy_dir_recursive(&src_gamedata, &dst_gamedata)?;

    let files = hash_mod_files(&target_dir)?;
    let installed_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let manifest = ModManifest {
        schema: SchemaVersion::default(),
        id: mod_id.clone(),
        display_name: stem.to_string(),
        version: None,
        author: None,
        description: None,
        source: ModSource::LocalFile {
            original_filename: archive
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "(unknown)".into()),
        },
        archive_hash: Some(archive_hash),
        files,
        installed_at,
    };
    manifest.save(&ModManifest::path_in(&target_dir))?;

    // Add to default profile, disabled-by-default-no — enabled, because the
    // user explicitly installed it.
    let mut profile = load_or_init_profile(paths)?;
    profile.add(mod_id.clone());
    profile.save(&paths.profile_file(DEFAULT_PROFILE))?;

    println!("installed {mod_id} ({} files)", manifest.files.len());
    Ok(())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in walkdir::WalkDir::new(src) {
        let entry = entry?;
        let rel = entry.path().strip_prefix(src)?;
        let target = dst.join(rel);
        if entry.file_type().is_dir() {
            std::fs::create_dir_all(&target)?;
        } else if entry.file_type().is_file() {
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

fn hash_mod_files(mod_root: &Path) -> Result<BTreeMap<String, FileHash>> {
    let mut out = BTreeMap::new();
    let gamedata = mod_root.join("gamedata");
    if !gamedata.exists() {
        return Ok(out);
    }
    for entry in walkdir::WalkDir::new(&gamedata) {
        let entry = entry?;
        if !entry.file_type().is_file() {
            continue;
        }
        let rel = entry.path().strip_prefix(mod_root)?;
        let key = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        let hash = FileHash::of_file(entry.path())?;
        out.insert(key, hash);
    }
    Ok(out)
}
