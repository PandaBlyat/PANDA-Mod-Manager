//! Integration test: simulate a small library + profile and prove that the
//! planner + applier produce a working deployment, then a clean uninstall.

use panda_core::{
    FileHash, InstalledMod, ModId, ModManifest, ModSource, PandaPaths, Profile, SchemaVersion,
};
use panda_deploy::{Deployer, PlanAction};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

fn make_mod(paths: &PandaPaths, id: &str, files: &[(&str, &[u8])]) -> InstalledMod {
    let mod_id = ModId::new(id).unwrap();
    let root = paths.mod_dir(&mod_id);
    let gamedata = root.join("gamedata");
    fs::create_dir_all(&gamedata).unwrap();
    let mut file_hashes = BTreeMap::new();
    for (rel, body) in files {
        let abs = gamedata.join(rel);
        if let Some(parent) = abs.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&abs, body).unwrap();
        let key = format!("gamedata/{rel}");
        file_hashes.insert(key, FileHash::of_file(&abs).unwrap());
    }
    let manifest = ModManifest {
        schema: SchemaVersion::default(),
        id: mod_id.clone(),
        display_name: id.into(),
        version: None,
        author: None,
        description: None,
        source: ModSource::LocalFile {
            original_filename: "x.zip".into(),
        },
        archive_hash: None,
        files: file_hashes,
        installed_at: 0,
    };
    manifest.save(&ModManifest::path_in(&root)).unwrap();
    InstalledMod { manifest, root }
}

fn read(path: &Path) -> Vec<u8> {
    fs::read(path).unwrap()
}

#[test]
fn deploys_two_mods_with_conflict_then_uninstalls_cleanly() {
    let lib_dir = tempfile::tempdir().unwrap();
    let anomaly = tempfile::tempdir().unwrap();
    let paths = PandaPaths::new(lib_dir.path());

    let alpha = make_mod(
        &paths,
        "alpha",
        &[
            ("configs/x.ltx", b"# alpha\n"),
            ("scripts/alpha_only.script", b"-- alpha\n"),
        ],
    );
    let bravo = make_mod(
        &paths,
        "bravo",
        &[
            ("configs/x.ltx", b"# bravo\n"),
            ("scripts/bravo_only.script", b"-- bravo\n"),
        ],
    );

    // Profile order: alpha first (lowest priority), bravo second (highest).
    // bravo should win the configs/x.ltx conflict.
    let mut profile = Profile::new("default");
    profile.add(alpha.id().clone());
    profile.add(bravo.id().clone());

    let deployer = Deployer::new(anomaly.path());
    let plan = deployer
        .plan(&profile, &[alpha.clone(), bravo.clone()])
        .unwrap();

    // 3 unique paths (x.ltx, alpha_only.script, bravo_only.script).
    let create_count = plan
        .actions
        .iter()
        .filter(|a| matches!(a, PlanAction::CreateLink { .. }))
        .count();
    assert_eq!(create_count, 3, "expected 3 file links");
    // x.ltx is the contested path.
    assert_eq!(plan.conflicts.by_path.len(), 1);
    let conflict = plan.conflicts.by_path.get("configs/x.ltx").unwrap();
    assert_eq!(conflict.winner.as_str(), "bravo");
    assert_eq!(conflict.losers, vec![alpha.id().clone()]);

    deployer.apply(&plan).unwrap();

    // Bravo's x.ltx wins.
    assert_eq!(
        read(&anomaly.path().join("gamedata/configs/x.ltx")),
        b"# bravo\n"
    );
    assert_eq!(
        read(&anomaly.path().join("gamedata/scripts/alpha_only.script")),
        b"-- alpha\n"
    );
    assert_eq!(
        read(&anomaly.path().join("gamedata/scripts/bravo_only.script")),
        b"-- bravo\n"
    );

    // Re-deploying the same plan is a no-op (record matches desired state).
    let plan2 = deployer
        .plan(&profile, &[alpha.clone(), bravo.clone()])
        .unwrap();
    assert!(plan2.is_noop(), "second plan should have no actions");

    // Disable bravo: alpha's x.ltx should take over, and bravo_only.script
    // should be removed.
    let mut profile2 = profile.clone();
    profile2.set_enabled(bravo.id(), false);
    let plan3 = deployer
        .plan(&profile2, &[alpha.clone(), bravo.clone()])
        .unwrap();
    assert!(!plan3.is_noop());
    deployer.apply(&plan3).unwrap();

    assert_eq!(
        read(&anomaly.path().join("gamedata/configs/x.ltx")),
        b"# alpha\n"
    );
    assert!(!anomaly
        .path()
        .join("gamedata/scripts/bravo_only.script")
        .exists());

    // Disable everything: gamedata/ should be empty of mod content.
    let mut empty_profile = profile.clone();
    empty_profile.set_enabled(alpha.id(), false);
    empty_profile.set_enabled(bravo.id(), false);
    let plan4 = deployer.plan(&empty_profile, &[alpha, bravo]).unwrap();
    deployer.apply(&plan4).unwrap();
    assert!(!anomaly.path().join("gamedata/configs/x.ltx").exists());
    assert!(!anomaly
        .path()
        .join("gamedata/scripts/alpha_only.script")
        .exists());
}

#[test]
fn pre_existing_file_is_backed_up_not_clobbered() {
    let lib_dir = tempfile::tempdir().unwrap();
    let anomaly = tempfile::tempdir().unwrap();
    let paths = PandaPaths::new(lib_dir.path());

    // User has a pre-existing file in gamedata/ that PANDA didn't put there.
    let user_file = anomaly.path().join("gamedata/configs/user.ltx");
    fs::create_dir_all(user_file.parent().unwrap()).unwrap();
    fs::write(&user_file, b"# user-original\n").unwrap();

    let m = make_mod(&paths, "modder", &[("configs/user.ltx", b"# mod\n")]);
    let mut profile = Profile::new("default");
    profile.add(m.id().clone());
    let deployer = Deployer::new(anomaly.path());
    let plan = deployer.plan(&profile, &[m]).unwrap();
    deployer.apply(&plan).unwrap();

    // After deploy: link points to mod's content, original is in backup.
    assert_eq!(read(&user_file), b"# mod\n");
    let backup = anomaly.path().join("_panda/backup/configs/user.ltx");
    assert!(
        backup.exists(),
        "expected backup to exist at {}",
        backup.display()
    );
    assert_eq!(read(&backup), b"# user-original\n");
}
