fn main() {
    println!("cargo:rerun-if-changed=assets/icons/icon.ico");
    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icons/icon.ico");
        res.set("ProductName", "CloudFile");
        res.set("FileDescription", "CloudFile 云存储挂载");
        res.set("OriginalFilename", "cloudfile.exe");
        res.compile().expect("编译 Windows 资源失败");
    }
}
