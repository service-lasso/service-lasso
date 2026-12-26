//! Isolated, copy-only projection. Never import an owner or a launch right.
use super::*;
use lasso_native::manifest::Inventory;
use std::os::unix::{ffi::OsStrExt, fs::OpenOptionsExt};

fn stopped(owner: &Workspace, catalog: &Path, digest: &str) -> Result<()> {
    let state = owner
        .read("lifecycle-v1")?
        .ok_or_else(|| anyhow::anyhow!("missing lifecycle"))?;
    ensure!(
        state["phase"] == "stopped"
            && state["desired"] == json!([])
            && state["pending"].is_null()
            && state["owners"] == json!({})
            && state["suspended"] == json!([])
            && state["root"] == catalog.to_str().unwrap()
            && state["digest"] == digest
            && state["receipts"]
                .as_object()
                .is_some_and(|rows| rows.values().all(|r| r["outcome"].is_string())),
        "stopped native catalog required"
    );
    Ok(())
}

fn checked(root: &Path, owner: &Workspace, editor: &Workspace, expected: &str) -> Result<Vec<u8>> {
    let catalog = root.join("catalog");
    let source = root.join("source");
    editor.catalog_marker(false)?;
    let inventory = Inventory::load(&catalog)?;
    ensure!(
        inventory.services.len() == 1 && inventory.services.contains_key("demo"),
        "unexpected catalog"
    );
    stopped(owner, &catalog, &inventory.digest)?;
    let current = editor.catalog_read("demo")?;
    ensure!(
        hash(&current) == expected && current.len() <= 32768,
        "catalog edit drift"
    );
    let state = editor
        .read("catalog-editor-v1")?
        .ok_or_else(|| anyhow::anyhow!("missing editor"))?;
    ensure!(
        state["owner"] == root.join("native").to_str().unwrap()
            && state["schema"] == "service-lasso.writable-catalog.v1"
            && state["ready"] == true
            && state.get("pending") == Some(&Value::Null)
            && state["backups"].as_array().is_some_and(|b| b.len() == 1),
        "ambiguous editor"
    );
    let original = read(&source.join("demo/service.json"))?;
    let backup = &state["backups"][0];
    ensure!(
        backup["service"] == "demo"
            && backup["before"] == hash(&original)
            && backup["content"].as_str().map(str::as_bytes) == Some(original.as_slice())
            && backup["after"] == expected,
        "source or backup changed"
    );
    let mut before = lasso_state::decode_bounded_json(&original)?;
    ensure!(
        before["id"] == "demo"
            && before["name"] == "Before"
            && before["args"] == json!(["sleep"])
            && before["description"] == "Configuration return fixture"
            && before["executable"].as_str().is_some_and(|s| Path::new(s)
                .file_name()
                .is_some_and(|n| n == "lasso-process-fixture"))
            && before.as_object().is_some_and(|m| m.len() == 5),
        "unsupported service"
    );
    before["name"] = json!("Accepted");
    ensure!(
        lasso_state::decode_bounded_json(&current)? == before,
        "unexpected edit"
    );
    let receipts = state["receipts"]
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("missing receipts"))?;
    ensure!(
        receipts.len() == 1
            && receipts.values().all(|r| r["status"] == 200
                && r["result"]["hash"] == expected
                && r["result"]["serviceId"] == "demo"
                && r["result"]["backup"]["previousHash"] == backup["before"]
                && r["result"]["backup"]["id"] == backup["id"]),
        "missing committed edit"
    );
    Ok(current)
}

pub(super) fn execute(root: &Path, args: &[String]) -> Result<()> {
    ensure!(
        args.len() == 4 || (args.len() == 5 && args[4] == "ConfigStaged"),
        "unexpected arguments"
    );
    for dir in [
        "native",
        "catalog",
        "catalog/demo",
        "source",
        "source/demo",
        "previous",
        "previous/demo",
    ] {
        safe(&root.join(dir), true)?;
    }
    let owner = Workspace::open(root.join("native"))?;
    let editor = Workspace::open(root.join("catalog"))?;
    let current = checked(root, &owner, &editor, &args[3])?;
    let output = root.join("previous/demo");
    let file = output.join("service.json");
    let temp = output.join("service.pending");
    ensure!(
        matches!(fs::symlink_metadata(&file),Err(e) if e.kind()==std::io::ErrorKind::NotFound),
        "existing output"
    );
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)
    {
        Ok(mut out) => {
            out.write_all(&current)?;
            out.sync_all()?;
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.into()),
    }
    phase(args.get(4).map(String::as_str), "ConfigStaged");
    safe(&root.join("previous"), true)?;
    safe(&output, true)?;
    ensure!(
        read(&temp)? == current && checked(root, &owner, &editor, &args[3])? == current,
        "divergent stage"
    );
    let from = std::ffi::CString::new(temp.as_os_str().as_bytes())?;
    let to = std::ffi::CString::new(file.as_os_str().as_bytes())?;
    // Both C strings remain live. Never replace an intervening output.
    if unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            from.as_ptr(),
            libc::AT_FDCWD,
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    } != 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    fs::File::open(output)?.sync_all()?;
    ensure!(read(&file)? == current, "published content changed");
    println!("{{\"exported\":true,\"launchAuthorized\":false}}");
    Ok(())
}
