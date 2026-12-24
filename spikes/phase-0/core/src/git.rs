use gix::bstr::{BString, ByteSlice};
type R<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// `gix-raw` opens with the defaults. `gix` also drops every `filter.*` section, so no driver can run.
fn open_gix(lib: &str, dir: &str) -> R<gix::Repository> {
    let mut repo = gix::discover(dir)?;
    if lib == "gix" {
        let mut cfg = repo.config_snapshot_mut();
        let ids: Vec<_> = cfg.sections_and_ids().filter(|(s, _)| s.header().name().eq_ignore_ascii_case(b"filter")).map(|(_, id)| id).collect();
        for id in ids {
            cfg.remove_section_by_id(id);
        }
        cfg.commit()?;
    }
    Ok(repo)
}

fn open_git2(dir: &str) -> R<git2::Repository> {
    // The spec shows repositories owned by someone else, so the ownership check is off.
    unsafe { git2::opts::set_verify_owner_validation(false)? };
    // libgit2 does not read GIT_CONFIG_SYSTEM: the app has to pass the folder of the system gitconfig.
    if let Some(f) = std::env::var_os("GIT_CONFIG_SYSTEM") {
        unsafe { git2::opts::set_search_path(git2::ConfigLevel::System, std::path::Path::new(&f).parent().ok_or("no parent")?)? };
    }
    Ok(git2::Repository::discover(dir)?)
}

/// One line per change: `<conflict|unstaged|staged> <M|A|D|T|U|C> <path>`, sorted.
pub fn status(lib: &str, dir: &str) -> R<Vec<String>> {
    let mut out = if lib == "git2" { status_git2(dir)? } else { status_gix(lib, dir)? };
    out.sort();
    out.dedup();
    Ok(out)
}

fn status_git2(dir: &str) -> R<Vec<String>> {
    use git2::Status as S;
    let repo = open_git2(dir)?;
    let mut o = git2::StatusOptions::new();
    o.include_untracked(true).recurse_untracked_dirs(true).include_ignored(false)
        .renames_head_to_index(false).renames_index_to_workdir(false).update_index(false);
    let prefix = std::fs::canonicalize(dir)?.strip_prefix(std::fs::canonicalize(repo.workdir().ok_or("bare")?)?)?.to_owned();
    if !prefix.as_os_str().is_empty() {
        o.disable_pathspec_match(true).pathspec(&prefix)?;
    }
    let mut out = vec![];
    for e in repo.statuses(Some(&mut o))?.iter() {
        let (s, p) = (e.status(), e.path_bytes().as_bstr().to_owned());
        if s.contains(S::CONFLICTED) {
            out.push(format!("conflict C {p}"));
            continue;
        }
        for (flag, line) in [
            (S::INDEX_NEW, "staged A"), (S::INDEX_MODIFIED, "staged M"), (S::INDEX_DELETED, "staged D"), (S::INDEX_TYPECHANGE, "staged T"),
            (S::WT_NEW, "unstaged U"), (S::WT_MODIFIED, "unstaged M"), (S::WT_DELETED, "unstaged D"), (S::WT_TYPECHANGE, "unstaged T"),
        ] {
            if s.contains(flag) {
                out.push(format!("{line} {p}"));
            }
        }
    }
    Ok(out)
}

fn status_gix(lib: &str, dir: &str) -> R<Vec<String>> {
    use gix::status::{Item, Submodule, UntrackedFiles, index_worktree::iter::Summary, tree_index::TrackRenames};
    let repo = open_gix(lib, dir)?;
    let prefix = std::fs::canonicalize(dir)?.strip_prefix(std::fs::canonicalize(repo.workdir().ok_or("bare")?)?)?.to_owned();
    let patterns: Vec<BString> = if prefix.as_os_str().is_empty() { vec![] } else {
        vec![format!(":(top,literal){}", gix::path::to_unix_separators_on_windows(gix::path::into_bstr(prefix)?)).into()]
    };
    // gix cannot read references from reftable. git2 resolves HEAD, and the low-level gix calls do the rest.
    let reftable = lib == "gix" && repo.config_snapshot().string("extensions.refStorage").is_some_and(|v| v.to_string() == "reftable");
    let items: Box<dyn Iterator<Item = gix::Result<Item>>> = if reftable {
        let tree = open_git2(dir)?.head()?.peel_to_tree()?.id();
        Box::new(low_level(&repo, gix::ObjectId::try_from(tree.as_bytes())?, patterns)?.into_iter().map(Ok))
    } else {
        Box::new(repo.status(gix::progress::Discard)?
            .untracked_files(UntrackedFiles::Files)
            .index_worktree_rewrites(None)
            .tree_index_track_renames(TrackRenames::Disabled)
            .index_worktree_submodules(Submodule::Given { ignore: gix::submodule::config::Ignore::Dirty, check_dirty: true })
            .into_iter(patterns)?)
    };
    let mut pipe = repo.filter_pipeline(None)?;
    let mut out = vec![];
    for item in items {
        match item? {
            Item::IndexWorktree(i) => {
                if lib == "gix" && match same_lfs(&repo, &pipe.1, &i)? { Some(same) => same, None => same_after_filters(&repo, &mut pipe, &i)? } { continue }
                let t = match i.summary() {
                    None => continue,
                    Some(Summary::Conflict) => { out.push(format!("conflict C {}", i.rela_path())); continue }
                    Some(Summary::Removed) => "D",
                    Some(Summary::Added) => "U",
                    Some(Summary::Modified) => "M",
                    Some(Summary::TypeChange) => "T",
                    Some(Summary::IntentToAdd) => "A",
                    Some(s) => return Err(format!("unexpected {s:?}").into()),
                };
                out.push(format!("unstaged {t} {}", i.rela_path()));
            }
            Item::TreeIndex(c) => {
                use gix::diff::index::ChangeRef as C;
                let t = match &c {
                    C::Addition { .. } => "A",
                    C::Deletion { .. } => "D",
                    C::Modification { previous_entry_mode: a, entry_mode: b, .. } => {
                        let link = gix::index::entry::Mode::SYMLINK;
                        let sub = gix::index::entry::Mode::COMMIT;
                        if (*a == link) != (*b == link) || (*a == sub) != (*b == sub) { "T" } else { "M" }
                    }
                    C::Rewrite { .. } => return Err("unexpected rewrite".into()),
                };
                out.push(format!("staged {t} {}", c.location()));
            }
        }
    }
    Ok(out)
}

/// Skips submodules. The real core has to compare the submodule's HEAD with the index here.
#[derive(Clone)]
struct NoSubmodules;
impl gix::status::plumbing::index_as_worktree::traits::SubmoduleStatus for NoSubmodules {
    type Output = gix::submodule::Status;
    fn status(&mut self, _: &gix::index::Entry, _: &gix::bstr::BStr) -> gix::Result<Option<Self::Output>> { Ok(None) }
}

fn low_level(repo: &gix::Repository, tree: gix::ObjectId, patterns: Vec<BString>) -> R<Vec<gix::status::Item>> {
    use gix::status::{Item, plumbing::index_as_worktree_with_renames::{Entry, VisitEntry}, tree_index::TrackRenames};
    struct Collect(Vec<Item>);
    impl<'i> VisitEntry<'i> for Collect {
        type ContentChange = ();
        type SubmoduleStatus = gix::submodule::Status;
        fn visit_entry(&mut self, e: Entry<'i, (), gix::submodule::Status>) { self.0.push(Item::IndexWorktree(e.into())) }
    }
    let index = repo.index()?;
    let mut out = Collect(vec![]);
    repo.tree_index_status(&tree, &index, None, TrackRenames::Disabled, |c, _, _| {
        out.0.push(c.into_owned().into());
        Ok(std::ops::ControlFlow::Continue(()))
    })?;
    let dirwalk_options = Some(repo.dirwalk_options()?.emit_untracked(gix::dir::walk::EmissionMode::Matching));
    repo.index_worktree_status(&index, patterns, &mut out, gix::status::plumbing::index_as_worktree::traits::FastEq, NoSubmodules,
        &mut gix::progress::Discard, &std::sync::atomic::AtomicBool::new(false),
        gix::status::index_worktree::Options { dirwalk_options, ..Default::default() })?;
    Ok(out.0)
}

/// A size change alone counts as a modification in gix, so CRLF-only changes need this second look.
fn same_after_filters(repo: &gix::Repository, pipe: &mut (gix::filter::Pipeline<'_>, gix::worktree::IndexPersistedOrInMemory), i: &gix::status::index_worktree::Item) -> R<bool> {
    use gix::status::plumbing::index_as_worktree::{Change, EntryStatus};
    let gix::status::index_worktree::Item::Modification { entry, rela_path, status: EntryStatus::Change(Change::Modification { executable_bit_changed: false, .. }), .. } = i else { return Ok(false) };
    if entry.mode != gix::index::entry::Mode::FILE && entry.mode != gix::index::entry::Mode::FILE_EXECUTABLE { return Ok(false) }
    let rel = gix::path::from_bstr(rela_path)?;
    let mut buf = vec![];
    std::io::copy(&mut pipe.0.convert_to_git(std::fs::File::open(repo.workdir().ok_or("bare")?.join(&rel))?, &rel, &pipe.1)?, &mut buf)?;
    Ok(gix::objs::compute_hash(repo.object_hash(), gix::objs::Kind::Blob, &buf)? == entry.id)
}

/// The Git LFS pointer in the index names the size and SHA-256 of the real file, so no LFS program is needed to compare.
/// `None` means that this is not downloaded LFS content, and the normal comparison decides.
fn same_lfs(repo: &gix::Repository, index: &gix::index::State, i: &gix::status::index_worktree::Item) -> R<Option<bool>> {
    use gix::status::plumbing::index_as_worktree::{Change, EntryStatus};
    let gix::status::index_worktree::Item::Modification { entry, rela_path, status: EntryStatus::Change(Change::Modification { executable_bit_changed: false, .. }), .. } = i else { return Ok(None) };
    let mut stack = repo.attributes_only(index, gix::worktree::stack::state::attributes::Source::WorktreeThenIdMapping)?;
    let mut found = stack.selected_attribute_matches(["filter"]);
    stack.at_entry(rela_path.as_bstr(), Some(entry.mode))?.matching_attributes(&mut found);
    if !found.iter_selected().any(|m| m.assignment.state.as_bstr().is_some_and(|v| v == "lfs")) { return Ok(None) }
    if repo.find_header(entry.id)?.size() > 1024 { return Ok(None) }
    let blob = repo.find_blob(entry.id)?;
    let Some((oid, size)) = pointer(&blob.data) else { return Ok(None) };
    let mut file = std::fs::File::open(repo.workdir().ok_or("bare")?.join(gix::path::from_bstr(rela_path)?))?;
    let len = file.metadata()?.len();
    if len != size { return Ok(if len == blob.data.len() as u64 { None } else { Some(false) }) }
    let (mut hash, mut buf) = (gix::hash::hasher(gix::hash::Kind::Sha256), vec![0; 1 << 20]);
    loop {
        let n = std::io::Read::read(&mut file, &mut buf)?;
        if n == 0 { break }
        hash.update(&buf[..n]);
    }
    Ok(if hash.try_finalize()?.to_string() == oid { Some(true) } else if len == blob.data.len() as u64 { None } else { Some(false) })
}
fn pointer(blob: &[u8]) -> Option<(String, u64)> {
    let text = std::str::from_utf8(blob).ok()?;
    if !text.starts_with("version https://git-lfs.github.com/spec/v1\n") { return None }
    let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k));
    Some((get("oid sha256:")?.to_string(), get("size ")?.parse().ok()?))
}

/// Unstaged diff of one file: prints added and removed line counts.
pub fn diff(lib: &str, dir: &str, path: &str) -> R<()> {
    if lib == "git2" {
        let repo = open_git2(dir)?;
        let mut o = git2::DiffOptions::new();
        o.update_index(false).disable_pathspec_match(true).pathspec(path)?;
        let s = repo.diff_index_to_workdir(None, Some(&mut o))?.stats()?;
        println!("+{} -{}", s.insertions(), s.deletions());
        return Ok(());
    }
    let repo = open_gix(lib, dir)?;
    let index = repo.index()?;
    let entry = index.entry_by_path(path.into()).ok_or("not in index")?;
    let old = repo.find_blob(entry.id)?.data.clone();
    let (mut pipe, idx) = repo.filter_pipeline(None)?;
    let file = std::fs::File::open(repo.workdir().ok_or("bare")?.join(path))?;
    let mut new = vec![];
    std::io::copy(&mut pipe.convert_to_git(file, std::path::Path::new(path), &idx)?, &mut new)?;
    let input = gix::diff::blob::InternedInput::new(old.as_slice(), new.as_slice());
    let d = gix::diff::blob::Diff::compute(gix::diff::blob::Algorithm::Histogram, &input);
    println!("+{} -{}", d.count_additions(), d.count_removals());
    Ok(())
}
