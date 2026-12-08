use std::{
    io::Write,
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};

pub(crate) struct Fixture {
    pub(crate) child: Option<Child>,
    pub(crate) work: tempfile::TempDir,
    executable: PathBuf,
    pub(crate) port: u16,
    pub(crate) password: String,
}

impl Fixture {
    pub(crate) fn new(default_user: bool) -> Self {
        let executable = std::env::var_os("MINIAPP_TEST_REDIS_SERVER")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .expect("请指定独立试验所用 redis-server 的绝对路径");
        let work = tempfile::tempdir().unwrap();
        let password = format!(
            "redis-fixture-{}",
            work.path().file_name().unwrap().to_string_lossy()
        );
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let fixture = Self {
            child: None,
            work,
            executable,
            port,
            password,
        };
        fixture.write_config(default_user);
        fixture
    }

    fn write_config(&self, default_user: bool) {
        let mut options = std::fs::OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut config = options.open(self.work.path().join("redis.conf")).unwrap();
        let default_acl = if default_user {
            format!("on resetpass >{}-default -@all +ping", self.password)
        } else {
            "off".to_owned()
        };
        writeln!(
            config,
            "bind 127.0.0.1\nport {}\nprotected-mode yes\nsave \"\"\nappendonly no\nuser default {default_acl}\nuser probe on >{} -@all +ping\nuser denied on >{} -@all\nuser keys on >{}-keys -@all +ping +set +get +del ~miniapp-hub:test:sample:probe:v1:*",
            self.port, self.password, self.password, self.password,
        )
        .unwrap();
    }

    pub(crate) fn start(&mut self) {
        assert!(self.child.is_none());
        self.child = Some(
            Command::new(&self.executable)
                .arg(Path::new("redis.conf"))
                .current_dir(self.work.path())
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("无法启动独立 Redis 试验进程"),
        );
    }

    pub(crate) fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            child.wait().expect("独立 Redis 试验进程未退出");
        }
    }

    pub(crate) fn uri(&self, user: &str, password: &str) -> String {
        format!("redis://{user}:{password}@127.0.0.1:{}", self.port)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.stop();
    }
}
