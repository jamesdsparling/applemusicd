use std::future::Future;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use futures_lite::future;

pub struct Daemon {
    child: Option<Child>,
    pub socket: PathBuf,
}

pub fn socket_path(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("amd-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir.join("socket")
}

impl Daemon {
    pub fn start(name: &str) -> Daemon {
        Daemon::start_at(&socket_path(name))
    }

    pub fn start_with(name: &str, args: &[&str]) -> Daemon {
        Daemon::spawn(&socket_path(name), args)
    }

    pub fn start_at(socket: &Path) -> Daemon {
        Daemon::spawn(socket, &[])
    }

    fn spawn(socket: &Path, extra: &[&str]) -> Daemon {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let child = Command::new("node")
            .arg(root.join("daemon/src/fake-main.js"))
            .arg("--socket")
            .arg(socket)
            .args(["--tick-ms", "20"])
            .args(extra)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("node must be on PATH (run inside `nix develop`)");
        let deadline = Instant::now() + Duration::from_secs(10);
        while !socket.exists() {
            assert!(Instant::now() < deadline, "fake daemon did not start");
            std::thread::sleep(Duration::from_millis(20));
        }
        Daemon {
            child: Some(child),
            socket: socket.to_path_buf(),
        }
    }

    pub fn kill(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        let _ = std::fs::remove_file(&self.socket);
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        self.kill();
    }
}

pub async fn timeout<T>(d: Duration, f: impl Future<Output = T>) -> Option<T> {
    future::or(async { Some(f.await) }, async {
        async_io::Timer::after(d).await;
        None
    })
    .await
}
