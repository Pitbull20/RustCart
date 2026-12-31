//! Turning WebAssembly into machine code.
//!
//! It takes hundreds of megabytes for a large module and as long as an attacker wishes for a specially made
//! one, so it runs in a separate process with limits. The server only waits.

use crate::lanes::cores;
use crate::runtime::engine;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

const TIME: Duration = Duration::from_secs(120);
const MEMORY: u64 = 1536 << 20;

/// How to compile.
#[derive(Clone)]
pub enum Compiler {
    /// Runs this program as `<program> module-compile <input> <output>`.
    Process(PathBuf),
    /// In the current process, without limits. For tests and measurements.
    #[cfg(feature = "testing")]
    Here,
}

/// Ready code of a component. It lives only in the core's own cache folder.
#[derive(Clone)]
pub struct Cache {
    pub dir: PathBuf,
    pub compiler: Compiler,
}

impl Cache {
    pub fn new(dir: PathBuf, compiler: Compiler) -> std::io::Result<Self> {
        std::fs::create_dir_all(&dir)?;
        #[cfg(unix)]
        std::fs::set_permissions(&dir, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
        Ok(Cache { dir, compiler })
    }

    /// Path to the machine code, compiling if it is not there yet. The name includes the version of the
    /// compiler and its settings, so an update of RustCart never loads outdated code.
    pub async fn get(&self, wasm: &[u8]) -> Result<PathBuf, String> {
        let mut key = Sha256::new();
        key.update(wasm);
        let mut h = std::hash::DefaultHasher::new();
        std::hash::Hash::hash(&engine().map_err(|e| e.to_string())?.precompile_compatibility_hash(), &mut h);
        key.update(std::hash::Hasher::finish(&h).to_le_bytes());
        let name = hex::encode(key.finalize());
        let ready = self.dir.join(format!("{name}.cwasm"));
        if tokio::fs::try_exists(&ready).await.unwrap_or(false) {
            return Ok(ready);
        }
        let draft = |ext: &str| self.dir.join(format!("{name}.{:08x}.{ext}", rand::random::<u32>()));
        let (input, output) = (draft("wasm"), draft("tmp"));
        tokio::fs::write(&input, wasm).await.map_err(|e| e.to_string())?;
        let result = self.compiler.run(&input, &output).await;
        let _ = tokio::fs::remove_file(&input).await;
        if let Err(e) = result {
            let _ = tokio::fs::remove_file(&output).await;
            return Err(e);
        }
        tokio::fs::rename(&output, &ready).await.map_err(|e| e.to_string())?;
        Ok(ready)
    }
}

impl Compiler {
    async fn run(&self, input: &Path, output: &Path) -> Result<(), String> {
        let program = match self {
            Compiler::Process(p) => p,
            #[cfg(feature = "testing")]
            Compiler::Here => {
                let (i, o) = (input.to_path_buf(), output.to_path_buf());
                return tokio::task::spawn_blocking(move || compile_file(&i, &o)).await.map_err(|e| e.to_string())?;
            }
        };
        let mut c = tokio::process::Command::new(program);
        c.arg("module-compile").arg(input).arg(output).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).kill_on_drop(true);
        // Nothing of ours, such as the database password, gets to the process that reads untrusted code.
        c.env_clear().env("MALLOC_ARENA_MAX", "2");
        #[cfg(target_os = "linux")]
        #[allow(unsafe_code)]
        // SAFETY: only system calls that are allowed between fork and exec.
        unsafe {
            c.pre_exec(|| {
                let limit = |what, n| match libc::setrlimit(what, &libc::rlimit { rlim_cur: n, rlim_max: n }) {
                    0 => Ok(()),
                    _ => Err(std::io::Error::last_os_error()),
                };
                limit(libc::RLIMIT_DATA, MEMORY)?;
                limit(libc::RLIMIT_CORE, 0)?;
                libc::setpriority(libc::PRIO_PROCESS, 0, 10);
                Ok(())
            });
        }
        let child = c.spawn().map_err(|e| format!("cannot start the compiler: {e}"))?;
        let done = match tokio::time::timeout(TIME, child.wait_with_output()).await {
            Err(_) => return Err(format!("compiling took more than {} s", TIME.as_secs())),
            Ok(r) => r.map_err(|e| e.to_string())?,
        };
        if done.status.success() {
            return Ok(());
        }
        let text = String::from_utf8_lossy(&done.stderr);
        // A panic takes two lines: where it happened and what it says.
        let line = text.lines().filter(|l| !l.starts_with("note:") && !l.starts_with("thread '")).find(|l| !l.trim().is_empty());
        let line = line.unwrap_or("the compiler ran out of memory");
        Err(format!("cannot compile the module: {line}"))
    }
}

/// The body of `rustcart module-compile`.
pub fn compile_file(input: &Path, output: &Path) -> Result<(), String> {
    let wasm = std::fs::read(input).map_err(|e| e.to_string())?;
    let native = engine().and_then(|e| e.precompile_component(&wasm)).map_err(|e| format!("{e:#}").replace('\n', " "))?;
    std::fs::write(output, native).map_err(|e| e.to_string())
}

/// The ceiling for all instances of one module together: a quarter of the machine, 64 to 512 MB.
pub fn default_memory() -> usize {
    let read = |p: &str| std::fs::read_to_string(p).unwrap_or_default();
    let total = read("/proc/meminfo")
        .lines()
        .find_map(|l| l.strip_prefix("MemTotal:")?.trim().strip_suffix(" kB")?.parse::<usize>().ok())
        .map(|k| k << 10);
    let group = read("/sys/fs/cgroup/memory.max").trim().parse::<usize>().ok();
    let known = [total, group].into_iter().flatten().min().unwrap_or(2 << 30);
    (known / 4).clamp(64 << 20, 512 << 20)
}

pub(crate) fn threads_per_module() -> usize {
    (cores() / 2).max(1)
}
