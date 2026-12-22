use std::{fs, path::PathBuf};
use xdgen::{App, Context, FluentString};

// Shared with the binary; the build script only needs APP_ID.
#[allow(dead_code)]
#[path = "src/identity.rs"]
mod identity;

fn main() {
    let id = identity::APP_ID;
    let ctx = Context::new("i18n", "cosmic_term").unwrap();
    let app = App::new(FluentString("app-name"))
        .comment(FluentString("app-description"))
        .keywords(FluentString("keywords"));
    let output = PathBuf::from("target/xdgen");
    fs::create_dir_all(&output).unwrap();
    fs::write(
        output.join(format!("{}.desktop", id)),
        app.expand_desktop(format!("res/{}.desktop", id), &ctx)
            .unwrap(),
    )
    .unwrap();
    fs::write(
        output.join(format!("{}.metainfo.xml", id)),
        app.expand_metainfo(format!("res/{}.metainfo.xml", id), &ctx)
            .unwrap(),
    )
    .unwrap();
}
