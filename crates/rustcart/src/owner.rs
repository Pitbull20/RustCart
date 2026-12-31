//! Maintenance commands are often run by root, while the server works as another user. Files made by root in
//! the data folder would be closed to the server: the first backup made that way once stopped all later ones.

use crate::Result;
use rc_infra::Config;

/// If this is root and the data belongs to somebody else, starts again as that user.
#[cfg(target_os = "linux")]
pub fn become_owner(config: &Config) -> Result {
    use std::os::unix::fs::MetadataExt;
    use std::os::unix::process::CommandExt;
    let Ok(data) = std::fs::metadata(&config.data_dir) else { return Ok(()) };
    // The folder of a process belongs to the user it runs as.
    if std::fs::metadata("/proc/self")?.uid() != 0 || data.uid() == 0 {
        return Ok(());
    }
    let e = std::process::Command::new(std::env::current_exe()?).args(std::env::args_os().skip(1)).uid(data.uid()).gid(data.gid()).exec();
    Err(format!("cannot go on as the owner of {}: {e}", config.data_dir.display()).into())
}
#[cfg(not(target_os = "linux"))]
pub fn become_owner(_: &Config) -> Result {
    Ok(())
}
