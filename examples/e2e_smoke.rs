//! 本地端到端自测：用 rclone serve webdav 作为真实 WebDAV 服务，验证连接测试、目录浏览、
//! 实际挂载到盘符、通过挂载读写文件、卸载。
//! 运行：cargo run --example e2e_smoke

use cloudfile::config::{
    Connection, Protocol, ProtocolConfig, S3Config, Secret, Settings, SftpAuth, SftpConfig,
    WebDavConfig,
};
use cloudfile::rclone;
use cloudfile::{mounts, secrets};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

const PORT: u16 = 18431;
const USER: &str = "cloudfile-test";
const PASS: &str = "cloudfile-pass";
const S3_PORT: u16 = 18432;
const SFTP_PORT: u16 = 18433;

fn main() {
    let root = std::env::temp_dir().join("cloudfile-e2e-serve");
    let data_dir = std::env::temp_dir().join("cloudfile-e2e-data");
    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&data_dir);
    fs::create_dir_all(root.join("docs").join("2025")).unwrap();
    fs::write(
        root.join("docs").join("2025").join("note.txt"),
        "hello cloudfile",
    )
    .unwrap();
    fs::create_dir_all(root.join("empty")).unwrap();

    // 独立数据目录，避免影响应用配置
    std::env::set_var("CLOUDFILE_DATA_DIR", &data_dir);
    cloudfile::config::ensure_data_dir().unwrap();

    let rclone_exe = std::env::var("CLOUDFILE_RCLONE").unwrap_or_else(|_| {
        let local = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/bin/rclone.exe");
        local.to_string_lossy().to_string()
    });
    let mut server = Command::new(&rclone_exe)
        .args([
            "serve",
            "webdav",
            root.to_str().unwrap(),
            "--addr",
            &format!("127.0.0.1:{PORT}"),
            "--user",
            USER,
            "--pass",
            PASS,
            "--log-level",
            "ERROR",
        ])
        .spawn()
        .expect("启动 rclone serve webdav 失败");

    wait_port(PORT, Duration::from_secs(10)).expect("WebDAV 服务未就绪");

    let result =
        std::panic::catch_unwind(run_tests).unwrap_or_else(|_| Err("测试线程 panic".into()));
    let _ = server.kill();
    let _ = server.wait();
    let _ = fs::remove_dir_all(&root);

    // S3 兼容存储（固定桶）
    let s3_root = std::env::temp_dir().join("cloudfile-e2e-s3");
    let _ = fs::remove_dir_all(&s3_root);
    fs::create_dir_all(s3_root.join("studio-archive").join("archive").join("2025")).unwrap();
    fs::write(
        s3_root
            .join("studio-archive")
            .join("archive")
            .join("2025")
            .join("a.txt"),
        "s3 file",
    )
    .unwrap();
    let mut s3_server = Command::new(&rclone_exe)
        .args([
            "serve",
            "s3",
            s3_root.to_str().unwrap(),
            "--addr",
            &format!("127.0.0.1:{S3_PORT}"),
            "--auth-key",
            "testkey,testsecret",
            "--force-path-style",
            "--log-level",
            "ERROR",
        ])
        .spawn()
        .expect("启动 rclone serve s3 失败");
    wait_port(S3_PORT, Duration::from_secs(10)).expect("S3 服务未就绪");
    let s3_result =
        std::panic::catch_unwind(run_s3_tests).unwrap_or_else(|_| Err("S3 测试线程 panic".into()));
    let _ = s3_server.kill();
    let _ = s3_server.wait();
    let _ = fs::remove_dir_all(&s3_root);

    // SFTP
    let sftp_root = std::env::temp_dir().join("cloudfile-e2e-sftp");
    let _ = fs::remove_dir_all(&sftp_root);
    fs::create_dir_all(sftp_root.join("releases").join("v1")).unwrap();
    fs::write(
        sftp_root.join("releases").join("v1").join("b.txt"),
        "sftp file",
    )
    .unwrap();
    let mut sftp_server = Command::new(&rclone_exe)
        .args([
            "serve",
            "sftp",
            sftp_root.to_str().unwrap(),
            "--addr",
            &format!("127.0.0.1:{SFTP_PORT}"),
            "--user",
            USER,
            "--pass",
            PASS,
            "--log-level",
            "ERROR",
        ])
        .spawn()
        .expect("启动 rclone serve sftp 失败");
    wait_port(SFTP_PORT, Duration::from_secs(10)).expect("SFTP 服务未就绪");
    let sftp_result = std::panic::catch_unwind(run_sftp_tests)
        .unwrap_or_else(|_| Err("SFTP 测试线程 panic".into()));
    let _ = sftp_server.kill();
    let _ = sftp_server.wait();
    let _ = fs::remove_dir_all(&sftp_root);
    let _ = fs::remove_dir_all(&data_dir);

    for (name, res) in [("WebDAV", result), ("S3", s3_result), ("SFTP", sftp_result)] {
        match res {
            Ok(()) => println!("\n[{name}] E2E SMOKE: ALL PASSED"),
            Err(e) => {
                eprintln!("\n[{name}] E2E SMOKE FAILED: {e}");
                std::process::exit(1);
            }
        }
    }
}

fn wait_port(port: u16, timeout: Duration) -> Result<(), String> {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err("port timeout".into())
}

fn run_tests() -> Result<(), String> {
    let conn = Connection::with_id(
        "e2e-webdav",
        "本地WebDAV",
        Protocol::WebDav,
        ProtocolConfig::WebDav(WebDavConfig {
            url: format!("http://127.0.0.1:{PORT}"),
            remote_path: String::new(),
        }),
    );
    let secret = Secret {
        access_key: USER.to_string(),
        password: PASS.to_string(),
        ..Default::default()
    };
    secrets::store(&conn.id, &secret)?;
    let loaded = secrets::load(&conn.id)?;
    assert_eq!(loaded.access_key, USER);
    assert_eq!(loaded.password, PASS);
    println!("[1] 系统钥匙串读写 OK");

    let ms = rclone::test_connection(&conn, &secret)?;
    println!("[2] 连接测试 OK ({ms} ms)");

    let dirs = rclone::list_dirs(&conn, &secret, "")?;
    assert_eq!(dirs, vec!["docs".to_string(), "empty".to_string()]);
    let sub = rclone::list_dirs(&conn, &secret, "docs")?;
    assert_eq!(sub, vec!["2025".to_string()]);
    println!("[3] 目录浏览 OK: root={dirs:?} docs={sub:?}");

    let drive = mounts::pick_drive(None).ok_or("没有可用盘符")?;
    let spec = mounts::MountSpec {
        id: "e2e-mount".into(),
        storage_id: conn.id.clone(),
        path: "docs".into(),
        label: "本地WebDAV · docs".into(),
        prefs: cloudfile::config::MountPrefs {
            read_only: false,
            cache_mode: cloudfile::config::CacheMode::Full,
            drive_type: cloudfile::config::DriveType::Local,
            win_drive: Some(drive.clone()),
            mac_path: None,
        },
        target: None,
        auto_mount: true,
    };
    let target = mounts::mount(&spec, &conn, &secret, &Settings::default())?;
    println!("[4] 挂载 OK -> {target}");
    assert_eq!(target, drive);
    assert!(mounts::is_running(&spec.id));

    // 等待挂载点可见并读取文件
    let mounted_file = format!("{}:\\2025\\note.txt", target.trim_end_matches(':'));
    let start = Instant::now();
    let content = loop {
        match fs::read_to_string(&mounted_file) {
            Ok(c) => break c,
            Err(_) if start.elapsed() < Duration::from_secs(8) => {
                std::thread::sleep(Duration::from_millis(200));
            }
            Err(e) => return Err(format!("读取挂载文件失败 {mounted_file}: {e}")),
        }
    };
    assert_eq!(content, "hello cloudfile");
    println!("[5] 通过盘符读取文件 OK: {content}");

    // 通过挂载写入文件，验证最终落到服务端目录
    let write_path = format!("{}:\\written.txt", target.trim_end_matches(':'));
    fs::write(&write_path, "written via cloudfile").map_err(|e| format!("写入失败：{e}"))?;
    // 关闭缓存后稍等刷盘
    std::thread::sleep(Duration::from_millis(1500));
    let server_copy = std::env::temp_dir().join("cloudfile-e2e-serve/docs/written.txt");
    let start = Instant::now();
    loop {
        if let Ok(c) = fs::read_to_string(&server_copy) {
            if c == "written via cloudfile" {
                break;
            }
        }
        if start.elapsed() > Duration::from_secs(8) {
            return Err("通过挂载写入的文件未同步到服务端".into());
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    println!("[6] 通过盘符写入文件 OK");

    mounts::unmount(&spec.id, &spec.label)?;
    std::thread::sleep(Duration::from_millis(1200));
    assert!(!mounts::is_running(&spec.id));
    println!("[7] 卸载 OK");

    // Windows 网络驱动器模式
    #[cfg(windows)]
    {
        let net_drive = mounts::pick_drive(None).ok_or("没有可用盘符")?;
        let mut net_spec = spec.clone();
        net_spec.id = "e2e-mount-net".into();
        net_spec.prefs.drive_type = cloudfile::config::DriveType::Network;
        net_spec.prefs.win_drive = Some(net_drive.clone());
        net_spec.prefs.read_only = true;
        let net_target = mounts::mount(&net_spec, &conn, &secret, &Settings::default())?;
        assert_eq!(net_target, net_drive);
        let start = Instant::now();
        let net_file = format!("{}:\\2025\\note.txt", net_target.trim_end_matches(':'));
        loop {
            if let Ok(c) = fs::read_to_string(&net_file) {
                assert_eq!(c, "hello cloudfile");
                break;
            }
            if start.elapsed() > Duration::from_secs(8) {
                return Err("网络驱动器挂载后读取失败".into());
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        // 只读模式：写入应当失败
        let ro_write = format!("{}:\\ro.txt", net_target.trim_end_matches(':'));
        assert!(fs::write(&ro_write, "x").is_err(), "只读挂载不应允许写入");
        mounts::unmount(&net_spec.id, &net_spec.label)?;
        std::thread::sleep(Duration::from_millis(1000));
        println!("[8] 网络驱动器 + 只读挂载 OK");
    }

    let _ = secrets::delete(&conn.id);
    Ok(())
}

fn run_s3_tests() -> Result<(), String> {
    let conn = Connection::with_id(
        "e2e-s3",
        "本地S3",
        Protocol::S3,
        ProtocolConfig::S3(S3Config {
            endpoint: format!("http://127.0.0.1:{S3_PORT}"),
            region: "us-east-1".into(),
            bucket: "studio-archive".into(),
            prefix: "archive".into(),
            path_style: true,
        }),
    );
    let secret = Secret {
        access_key: "testkey".into(),
        secret_key: "testsecret".into(),
        ..Default::default()
    };
    let ms = rclone::test_connection(&conn, &secret)?;
    println!("[S3-1] 连接测试 OK ({ms} ms)");
    let dirs = rclone::list_dirs(&conn, &secret, "")?;
    assert_eq!(dirs, vec!["2025".to_string()]);
    println!("[S3-2] 固定桶内前缀目录浏览 OK: {dirs:?}");
    let _ = secrets::store(&conn.id, &secret)?;
    let loaded = secrets::load(&conn.id)?;
    assert_eq!(loaded.secret_key, "testsecret");
    let _ = secrets::delete(&conn.id);
    println!("[S3-3] 固定桶凭据钥匙串 OK");
    Ok(())
}

fn run_sftp_tests() -> Result<(), String> {
    let conn = Connection::with_id(
        "e2e-sftp",
        "本地SFTP",
        Protocol::Sftp,
        ProtocolConfig::Sftp(SftpConfig {
            host: "127.0.0.1".into(),
            port: SFTP_PORT,
            user: USER.into(),
            auth: SftpAuth::Password,
            key_file: String::new(),
            remote_path: "/releases".into(),
        }),
    );
    let secret = Secret {
        password: PASS.into(),
        ..Default::default()
    };
    let ms = rclone::test_connection(&conn, &secret)?;
    println!("[SFTP-1] 连接测试 OK ({ms} ms)");
    let dirs = rclone::list_dirs(&conn, &secret, "")?;
    assert_eq!(dirs, vec!["v1".to_string()]);
    println!("[SFTP-2] 目录浏览 OK: {dirs:?}");
    Ok(())
}
