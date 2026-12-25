use ferrum_jarvis::{inquiry::device_question, permissions::{chat_permit,is_hardware_talk}};
#[test]
fn independent_indirect_probe() {
    for q in [
      "Mich interessiert, wie viel VRAM in meinem Rechner steckt",
      "Ich würde gern wissen, wie warm meine Grafikkarte gerade ist",
      "Ob mein Prozessor gerade ausgelastet ist möchte ich wissen",
      "Mein Rechner wie viel Arbeitsspeicher ist da verbaut",
      "Sag mir, wie viel Videospeicher mein PC besitzt",
      "Ich möchte wissen, ob mein Rechner gerade überhitzt",
      "Wie viel Grafikspeicher hat eigentlich mein PC",
      "Mein Prozessor ist wie schnell",
      "Wie viel VRAM hat mein PC, auch wenn ich nichts spiele",
    ] {
      println!("{q} | route={:?} talk={} chat={}", device_question(q,None), is_hardware_talk(q),chat_permit(q,true).is_some());
    }
}
