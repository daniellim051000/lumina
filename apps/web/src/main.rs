#[cfg(any(target_arch = "wasm32", test))]
mod blocks;
#[cfg(target_arch = "wasm32")]
mod client;
mod model;

fn main() {
    #[cfg(target_arch = "wasm32")]
    leptos::mount::mount_to_body(client::App);
}
