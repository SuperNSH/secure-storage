pub(crate) fn nsh_app_id() -> Option<String> {
    let dir = nsh_core::app_dirs::data_dir()?;
    let name = dir.file_name()?.to_str()?.to_owned();
    valid(name).filter(|name| name != "default")
}

pub(crate) fn valid(id: String) -> Option<String> {
    (!id.is_empty() && !id.contains(['/', '\\', '\0'])).then_some(id)
}

pub(crate) fn scoped_name(app: &str, account: &str) -> String {
    format!("nsh-secure-storage/{app}/{account}")
}
