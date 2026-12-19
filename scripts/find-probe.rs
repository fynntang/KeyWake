#![windows_subsystem = "windows"]
fn main(){
    let exe=std::env::current_exe().unwrap();
    let _=std::fs::File::create_new(exe.with_extension("opened"));
}
