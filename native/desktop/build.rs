fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=inkdown.rc");
        println!("cargo:rerun-if-changed=inkdown.ico");
        embed_resource::compile("inkdown.rc", embed_resource::NONE)
            .manifest_required()
            .unwrap();
    }
}
