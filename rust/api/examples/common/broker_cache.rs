// Only generated test directories may share the pinned public payload.
pub fn directory(dir: &std::path::Path, shared: bool) -> anyhow::Result<std::path::PathBuf> {
    use std::os::unix::fs::MetadataExt;
    if !shared {
        return Ok(dir.join("cache"));
    }
    let parent = dir
        .parent()
        .ok_or_else(|| anyhow::anyhow!("missing run parent"))?;
    let meta = parent.symlink_metadata()?;
    anyhow::ensure!(
        parent
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("lasso-acceptance-"))
            && meta.is_dir()
            && meta.mode() & 0o7777 == 0o700
            && meta.uid() == dir.symlink_metadata()?.uid()
            && dir.canonicalize()? == dir,
        "invalid run parent"
    );
    let cache = parent.join("cache");
    let m = cache.symlink_metadata()?;
    anyhow::ensure!(
        m.is_dir() && m.uid() == meta.uid() && m.mode() & 0o7777 == 0o700,
        "invalid run cache"
    );
    Ok(cache)
}
