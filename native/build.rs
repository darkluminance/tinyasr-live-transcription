fn main() {
    println!("cargo:rerun-if-changed=soundline.ico");
    println!("cargo:rerun-if-changed=soundline.rc");
    embed_resource::compile("soundline.rc", embed_resource::NONE)
        .manifest_required()
        .expect("Windows SDK resource compiler is required");
}
