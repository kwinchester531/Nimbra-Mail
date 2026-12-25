mod integration {
    #[derive(Debug)]
    pub enum Event { Online, NoNetwork }
    pub fn post(event: Event) {
        println!("{:?} {event:?}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs());
    }
}
mod network_windows;
fn main() {
    println!("watching");
    network_windows::watch();
    std::thread::sleep(std::time::Duration::from_secs(60));
}
