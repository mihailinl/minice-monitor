//! Everything the monitor reads from the system. No UI code lives here.
//!
//! Every reader takes a [`Root`] so tests can point it at a directory of
//! fixture files instead of the real `/proc` and `/sys`.

pub mod apps;
pub mod cpu;
pub mod desktop;
pub mod details;
pub mod disk;
pub mod fans;
pub mod gpu;
pub mod kill;
pub mod mem;
pub mod net;
pub mod notify;
pub mod priority;
pub mod procs;
pub mod reveal;
pub mod sampler;
pub mod services;
pub mod swapctl;
mod text;

use std::path::PathBuf;

/// Where the kernel's pseudo file systems are mounted.
#[derive(Debug, Clone)]
pub struct Root {
    pub proc_dir: PathBuf,
    pub sys_dir: PathBuf,
}

impl Root {
    pub fn system() -> Self {
        Root { proc_dir: "/proc".into(), sys_dir: "/sys".into() }
    }

    /// A fixture tree with `proc/` and `sys/` inside `dir`.
    #[cfg(test)]
    pub fn at(dir: &std::path::Path) -> Self {
        Root { proc_dir: dir.join("proc"), sys_dir: dir.join("sys") }
    }

    pub fn proc(&self, rel: &str) -> PathBuf {
        self.proc_dir.join(rel)
    }

    pub fn sys(&self, rel: &str) -> PathBuf {
        self.sys_dir.join(rel)
    }
}

#[cfg(test)]
pub(crate) mod fixture {
    //! A throw-away directory tree for tests.
    use std::path::PathBuf;

    pub struct Tree {
        pub dir: PathBuf,
    }

    impl Tree {
        pub fn new(name: &str) -> Self {
            let base = std::env::var_os("TMPDIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
            let dir = base.join(format!("minice-monitor-test-{}-{}-{}", name, std::process::id(), nanos()));
            std::fs::create_dir_all(&dir).unwrap();
            Tree { dir }
        }

        pub fn file(&self, rel: &str, body: &str) -> &Self {
            let p = self.dir.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, body).unwrap();
            self
        }

        pub fn root(&self) -> super::Root {
            super::Root::at(&self.dir)
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn nanos() -> u128 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    }
}
