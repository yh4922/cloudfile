//! 生成应用图标：从 assets/icons/icon.svg 渲染多尺寸 PNG、Windows .ico 与 macOS .icns。
//! 运行：cargo run --example gen_icons

use std::fs;
use std::path::Path;

fn render(tree: &resvg::usvg::Tree, size: u32) -> Vec<u8> {
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size).expect("pixmap");
    let transform = resvg::tiny_skia::Transform::from_scale(
        size as f32 / tree.size().width(),
        size as f32 / tree.size().height(),
    );
    resvg::render(tree, transform, &mut pixmap.as_mut());
    pixmap.take()
}

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out_dir = root.join("assets").join("icons");
    fs::create_dir_all(&out_dir).unwrap();

    let svg = fs::read(out_dir.join("icon.svg")).unwrap();
    let opt = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(&svg, &opt).unwrap();

    let sizes: [u32; 7] = [16, 32, 64, 128, 256, 512, 1024];
    for size in sizes {
        let rgba = render(&tree, size);
        let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size).unwrap();
        pixmap.data_mut().copy_from_slice(&rgba);
        pixmap
            .save_png(out_dir.join(format!("icon-{size}.png")))
            .unwrap();
        println!("png {size}");
    }

    // Windows ICO：16/24/32/48/64/128/256
    let mut ico = ico::IconDir::new(ico::ResourceType::Icon);
    for size in [16u32, 24, 32, 48, 64, 128, 256] {
        let rgba = render(&tree, size);
        let img = ico::IconImage::from_rgba_data(size, size, rgba);
        let entry = ico::IconDirEntry::encode(&img).unwrap();
        ico.add_entry(entry);
    }
    ico.write(&mut fs::File::create(out_dir.join("icon.ico")).unwrap())
        .unwrap();
    println!("ico");

    // macOS ICNS
    let mut family = icns::IconFamily::new();
    for size in [16u32, 32, 64, 128, 256, 512, 1024] {
        let rgba = render(&tree, size);
        let img = icns::Image::from_data(icns::PixelFormat::RGBA, size, size, rgba).unwrap();
        match family.add_icon(&img) {
            Ok(()) => println!("icns {size}"),
            Err(e) => println!("skip icns {size}: {e}"),
        }
    }
    family
        .write(&mut fs::File::create(out_dir.join("icon.icns")).unwrap())
        .unwrap();
    println!("icns");

    // 托盘图标（32px 用同一图形）
    fs::copy(out_dir.join("icon-32.png"), out_dir.join("tray-32.png")).unwrap();
    fs::copy(out_dir.join("icon-64.png"), out_dir.join("tray-64.png")).unwrap();
    println!("done");
}
