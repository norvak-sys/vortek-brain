# J04SIG2 · Rust-Testpaket C3E.1

Nur für die isolierte Empfängerprüfung. Keine produktiven Vertrauensanker. Die beiden Testschlüssel wurden mit Windows BCrypt ausschließlich im Rust-Prozess erzeugt und nach dem Test zerstört. Nur die öffentlichen P-256-Schlüssel sind enthalten. Die JavaScript-Verifikation steht aus.

Vertragsnachtrag SHA-256 `cad223cf4ffb33c3c17a7848b44d56abd11ae7c312210a7b64f24a7cb32fa9da`

## Prüfanleitung

1. SHA-256 der Datei `SHA256SUMS` mit der Übergabe vergleichen. Danach alle dort aufgeführten Dateien binär prüfen. Keine Zeilenenden umwandeln.
2. `manifest.json` enthält Schlüssel-IDs, Fingerabdrücke (SHA-256 über SPKI-DER), Dateipfade, Zeitpunkte und Sollwerte. Beim separaten Test `setupTests` den Fingerabdruck von A angeben und B ohne expectedKid laden. Erwartet wird `untrusted_key`. Dafür einen eigenen Verifier verwenden.
3. Fälle in Reihenfolge lesen. Für jede neue `group` einen frischen V2-Verifier und Tracker ohne geteilten Speicher verwenden. Den Fingerabdruck von `trustedKey` nur im Test einsetzen und ausschließlich dessen DER laden. Innerhalb derselben Gruppe Zustand und Schlüssel behalten. Keine Produktivkonfiguration verändern.
4. `policySeconds` ist die lokale Obergrenze. Originalbytes aus `frame` ohne Neuformatierung an `verify` übergeben. `nowMs` ist Unix-UTC, `monoMs` die synthetische monotone Zeit. `expected.result` und `reason` beziehen sich auf den Verifier. Bei Annahme mit denselben Zeiten den Tracker aktualisieren und die Liste abfragen. `ageMs` gilt für alle fünf vorhandenen Werte. `stale` nennt die veralteten Schlüssel. Ohne Angabe ist diese Eigenschaft kein eigener Prüfpunkt. Die Daten stammen aus der jeweiligen Zeile von `c3a.jsonl`, Änderungen stehen in `payloadVariant`.
5. Die Dateien in `inputs/` enthalten die exakten signierten Bytes vor Manipulation, ASCII mit acht LF und ohne Schluss-LF. Felder in Reihenfolge: J04SIG2, 2, ES256, kid, sid, seq, iat, exp, payload_b64url. ECDSA über SHA-256, 64 Byte P1363 (r || s). `signatureValidForV2Input` beschreibt nur die kryptografische Prüfung mit dem angegebenen Signiererschlüssel über den aus den gelieferten Feldern gebildeten V2-Input. Bei Fall 13 ist der äußere Versionswert falsch und muss vor einer Signaturprüfung abgewiesen werden.
6. 18 und 19 sind bytegleich. 20 ist neu signiert, behält aber die äußere Sequenz. 21 wechselt beide Sitzungen. Bei 28 und 29 ist nur der Umschlag neu. Auch wenn der Tracker kein Update übernimmt, muss die Liste zum späteren Zeitpunkt das fortgeschriebene Alter zeigen.

## Rahmen

| ID | Profil | Soll | Beschreibung |
|---|---|---|---|
| 01-ttl5 | normal | accept | C3A 1, frische Messung |
| 02-same-sample | normal | accept | C3A 2, erneute Projektion desselben Samples |
| 03-new-sample | normal | accept | C3A 3, neu gemessen bei gleichem Wert |
| 04-ttl2 | normal | accept | Strenge TTL, 2 s |
| 05-ttl2-loose | normal | accept | 2 s unter 5-s-Politik, exakt bei exp |
| 06-policy | normal | reject · bad_exp | 5 s bei strenger Obergrenze |
| 07-expired | normal | reject · expired | 2-s-Fenster um 1 ms überschritten |
| 08-plus500 | normal | accept | iat genau 500 ms voraus |
| 09-plus501 | normal | reject · clock_skew | iat 501 ms voraus |
| 10-payload | normal | reject · invalid_signature | Nach Signatur 55 auf 56 geändert |
| 11-header | normal | reject · invalid_signature | Äußere Sequenz nach Signatur geändert |
| 12-signature | normal | reject · invalid_signature | Ein Bit der Signatur gekippt |
| 13-outer-v1 | normal | reject · bad_version | Äußeres v nach Signatur auf 1 gesetzt |
| 14-inner-v1 | normal | reject · bad_version | V1-Nutzlast unter echter V2-Signatur |
| 15-missing | fehlt | reject · bad_envelope | Profil fehlt in signierter Nutzlast |
| 16-unknown | turbo | reject · bad_envelope | Unbekanntes signiertes Profil |
| 17-wrong-key | normal | reject · unknown_key | Mit B signiert, nur A geladen |
| 18-replay | normal | accept | Erste Annahme der Sequenz |
| 19-duplicate | normal | ignore · duplicate | Byteidentische Wiederholung von 18 |
| 20-stale-seq | normal | reject · stale_seq | Neue gültige Signatur, gleiche äußere Sequenz |
| 21-new-session | normal | accept | Neue Signierer- und Core-Sitzung, Sequenz wieder 1 |
| 22-eco-first | eco | accept | Eco mit ursprünglichen Messwerten |
| 23-eco-same | eco | accept | Eco mit unveränderten neu gemessenen Werten |
| 24-old-anchor | normal | accept | Frische Signatur, Messanker genau 3000 ms alt |
| 25-eco-before | eco | accept | Unveränderte Eco-Nutzlast, 1 ms vor Altersschwelle |
| 26-eco-at | eco | accept | Unveränderte Eco-Nutzlast an der Altersschwelle |
| 27-anchor | normal | accept | B korrekt geladen, separater Negativtest A-Pin gegen B-DER |
| 28-resigned | normal | accept | Ursprüngliche Nutzlast |
| 29-resigned-old | normal | accept | Gleiche Nutzlast erneut signiert, Messanker bleibt alt |

Der Hash des Prüfsummenverzeichnisses ist außerhalb des Pakets dokumentiert. Die Prüfsummendatei selbst ist nicht in ihrer eigenen Liste enthalten.
