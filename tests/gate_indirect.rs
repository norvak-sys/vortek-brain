#[test]
fn indirect_measurement_must_not_be_chat() {
    let q = "Mein PC hat wie viel VRAM";
    let talk = ferrum_jarvis::permissions::is_hardware_talk(q);
    let chat = ferrum_jarvis::permissions::chat_permit(q, true).is_some();
    println!("hardware_talk={talk} chat_permit={chat}");
    assert!(!talk && !chat, "indirect measurement classified as conversation");
}
