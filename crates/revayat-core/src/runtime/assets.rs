use std::{
    env, fs,
    path::{Path, PathBuf},
};

fn find_file_in_roots<'a>(
    roots: impl IntoIterator<Item = &'a Path>,
    relative: &Path,
) -> Option<PathBuf> {
    roots.into_iter().find_map(|root| {
        let direct = root.join(relative);
        let installed = root.join("skills/revayat-subtitle").join(relative);
        [direct, installed]
            .into_iter()
            .find(|p| {
                fs::symlink_metadata(p).is_ok_and(|m| m.is_file() && !super::files::linked(&m))
            })
            .and_then(|p| fs::canonicalize(p).ok())
    })
}

pub fn packaged_roots(launcher: Option<&Path>) -> Vec<&Path> {
    let mut roots = Vec::new();
    if let Some(dir) = launcher {
        roots.push(dir);
        if dir
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("bin"))
            && let Some(parent) = dir.parent()
        {
            roots.push(parent);
        }
    }
    roots
}

pub(crate) fn find_file(relative: &Path) -> Option<PathBuf> {
    let executable = env::current_exe().ok();
    #[cfg(debug_assertions)]
    let roots = packaged_roots(executable.as_deref().and_then(Path::parent))
        .into_iter()
        .chain(Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().take(3));
    #[cfg(not(debug_assertions))]
    let roots = packaged_roots(executable.as_deref().and_then(Path::parent));
    find_file_in_roots(roots, relative)
}

pub fn bundled_fonts_dir() -> Option<PathBuf> {
    find_file(Path::new("assets/fonts/BKOODB.TTF"))
        .and_then(|font| font.parent().map(Path::to_path_buf))
}

#[cfg(test)]
mod tests {
    use super::{find_file_in_roots, packaged_roots};
    use std::{fs, path::Path};

    #[test]
    fn packaged_search_ignores_unbundled_ancestor_directories() {
        let root = tempfile::tempdir().expect("temp dir");
        let decoy = root.path().join("assets/fonts/BKOODB.TTF");
        fs::create_dir_all(decoy.parent().expect("parent")).expect("create decoy dir");
        fs::write(&decoy, b"decoy").expect("write decoy");
        let isolated = root.path().join("tools");
        fs::create_dir_all(&isolated).expect("create isolated dir");
        let roots = packaged_roots(Some(&isolated));
        assert!(find_file_in_roots(roots, Path::new("assets/fonts/BKOODB.TTF")).is_none());

        let bin_dir = root.path().join("bin");
        fs::create_dir_all(&bin_dir).expect("create bin dir");
        let bin_roots = packaged_roots(Some(&bin_dir));
        assert!(find_file_in_roots(bin_roots, Path::new("assets/fonts/BKOODB.TTF")).is_some());
    }
}
