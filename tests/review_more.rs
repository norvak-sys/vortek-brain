use ferrum_jarvis::{inquiry::device_question, permissions::{chat_permit,is_hardware_talk}};
#[test]
fn independent_more() {
 for q in [
 "Welche Temperatur hat meine Grafikkarte?",
 "Welche Temperatur hat mein Prozessor gerade",
 "Sag mir die Temperatur meiner GPU",
 "Wie ist die Temperatur meiner CPU",
 "Mich interessiert die aktuelle Auslastung meiner GPU",
 "Meine GPU, wie ist ihre Temperatur gerade",
 "Die Temperatur meiner CPU würde mich interessieren",
 "Welche Grafikkarte ist bei mir verbaut",
 "Wie hoch ist die Auslastung meiner CPU",
 "Mein PC hat wie viel VRAM, auch wenn ich nichts spiele",
 "Wie viel Strom zieht mein PC gerade",
 "Wie viel VRAM ist auf meiner Grafikkarte vorhanden",
 "Wie viel VRAM hat die Grafikkarte in meinem Rechner",
 "Mich würde interessieren welche CPU in meinem Rechner steckt",
 "Was für einen Prozessor habe ich",
 "Kannst du mir die Temperatur meiner GPU sagen",
 "Gib mir die aktuelle GPU Temperatur",
 "Wie viel RAM steht meinem Rechner zur Verfügung",
 "Welche CPU ist in meinem Rechner verbaut"
 ] { println!("{q} | route={:?} talk={} chat={}",device_question(q,None),is_hardware_talk(q),chat_permit(q,true).is_some()); }
}

