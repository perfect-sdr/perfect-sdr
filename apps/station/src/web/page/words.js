// SPDX-License-Identifier: MPL-2.0
// English is the key. A word that is missing stays English.

const WORDS = {
  "Language": ["Sprache", "Dil"],
  "Receiver": ["Empfänger", "Alıcı"],
  "Bands": ["Bänder", "Bantlar"],
  "Lower": ["Tiefer", "Aşağı"],
  "Higher": ["Höher", "Yukarı"],
  "Frequency in kHz": ["Frequenz in kHz", "Frekans (kHz)"],
  "Step": ["Schritt", "Adım"],
  "Play": ["Anhören", "Dinle"],
  "Stop": ["Anhalten", "Durdur"],
  "Listen": ["Anhören", "Dinle"],
  "Record": ["Aufnehmen", "Kaydet"],
  "Volume": ["Lautstärke", "Ses"],
  "Mode": ["Betriebsart", "Mod"],
  "Filter": ["Filter", "Filtre"],
  "Squelch": ["Rauschsperre", "Squelch"],
  "Read by the station": ["Von der Station gelesen", "İstasyonun çözdükleri"],
  "Only CQ": ["Nur CQ", "Yalnızca CQ"],
  "Nothing was read yet. FT8 comes every 15 seconds.": ["Noch wurde nichts gelesen. FT8 kommt alle 15 Sekunden.", "Henüz bir şey çözülmedi. FT8 her 15 saniyede bir gelir."],
  "Off": ["Aus", "Kapalı"],
  "Less noise": ["Weniger Rauschen", "Daha az gürültü"],
  "Remove whistles": ["Pfeifen entfernen", "Islıkları sil"],
  "Remove clicks": ["Knacken entfernen", "Çıtırtıları sil"],
  "Better sound": ["Besserer Klang", "Daha iyi ses"],
  "Evens out": ["Regelung", "Ses dengesi"],
  "Fast": ["Schnell", "Hızlı"],
  "Medium": ["Mittel", "Orta"],
  "Slow": ["Langsam", "Yavaş"],
  "Keep this frequency": ["Frequenz merken", "Frekansı sakla"],
  "Copy link": ["Link kopieren", "Bağlantıyı kopyala"],
  "Remove": ["Entfernen", "Sil"],
  "Waterfall": ["Wasserfall", "Şelale"],
  "Waterfall. Left and right arrow keys tune.": ["Wasserfall. Die Pfeiltasten links und rechts stimmen ab.", "Şelale. Sol ve sağ ok tuşları frekansı değiştirir."],
  "Zoom out": ["Verkleinern", "Uzaklaştır"],
  "Zoom in": ["Vergrößern", "Yakınlaştır"],
  "All": ["Alles", "Hepsi"],
  "On the air now": ["Jetzt auf Sendung", "Şu an yayında"],
  "Nothing stands out right now.": ["Gerade ist nichts Deutliches zu hören.", "Şu an belirgin bir sinyal yok."],
  "About this station": ["Über diese Station", "Bu istasyon hakkında"],
  "Antenna": ["Antenne", "Anten"],
  "Radio": ["Funkgerät", "Radyo"],
  "Computer": ["Computer", "Bilgisayar"],
  "Callsign": ["Rufzeichen", "Çağrı işareti"],
  "Locator": ["Locator", "Grid lokatör"],
  "More": ["Mehr", "Daha fazla"],
  "Voice": ["Sprache", "Konuşma"],
  "Digital, FT8": ["Digital, FT8", "Dijital, FT8"],
  "Morse code": ["Morsezeichen", "Mors"],
  "{} of {} places taken": ["{} von {} Plätzen belegt", "{} / {} yer dolu"],
  "The link is copied.": ["Der Link ist kopiert.", "Bağlantı kopyalandı."],
  "This is the link:": ["Das ist der Link:", "Bağlantı:"],
  "This is a strong signal right now: {}": ["Das ist gerade ein starkes Signal: {}", "Şu an güçlü bir sinyal: {}"],
  "The station is full. This page tries again by itself.": ["Die Station ist voll. Diese Seite versucht es von selbst wieder.", "İstasyon dolu. Sayfa kendiliğinden yeniden dener."],
  "Too many pages from your network are open already. This page tries again by itself.": ["Aus deinem Netzwerk sind schon zu viele Seiten offen. Diese Seite versucht es von selbst wieder.", "Senin ağından zaten çok fazla sayfa açık. Sayfa kendiliğinden yeniden dener."],
  "The owner of the station does not let you listen.": ["Der Betreiber der Station lässt dich nicht zuhören.", "İstasyonun sahibi dinlemene izin vermiyor."],
  "You have used your listening time of today. It begins again at midnight UTC.": ["Deine Hörzeit für heute ist aufgebraucht. Um Mitternacht UTC beginnt sie neu.", "Bugünkü dinleme süren doldu. Gece yarısı UTC'de yeniden başlar."],
  "The station is full and nothing was touched here for a while, so somebody else has got the place. Press Play to come back.": ["Die Station ist voll, und hier wurde eine Weile nichts berührt. Darum hat jemand anders den Platz bekommen. Drücke Anhören, um zurückzukommen.", "İstasyon dolu ve burada bir süredir hiçbir şeye dokunulmadı, bu yüzden yer başkasına geçti. Geri dönmek için Dinle'ye bas."],
  "The station does not answer. This page tries again by itself.": ["Die Station antwortet nicht. Diese Seite versucht es von selbst wieder.", "İstasyon yanıt vermiyor. Sayfa kendiliğinden yeniden dener."],
  "The radio of the station does not answer now.": ["Das Funkgerät der Station antwortet gerade nicht.", "İstasyonun radyosu şu an yanıt vermiyor."],
  "This frequency is not open to visitors.": ["Diese Frequenz ist für Besucher nicht freigegeben.", "Bu frekans ziyaretçilere açık değil."],
  "The radio does not receive this frequency now.": ["Das Funkgerät empfängt diese Frequenz gerade nicht.", "Radyo şu an bu frekansı almıyor."],
  "The owner uses the radio right now, so the band may change.": ["Der Betreiber nutzt das Funkgerät gerade, das Band kann sich ändern.", "Radyoyu şu an sahibi kullanıyor, bant değişebilir."],
  "The frequency is not in the band any more. Choose another one.": ["Die Frequenz liegt nicht mehr im Band. Wähle eine andere.", "Frekans artık bandın içinde değil. Başka bir frekans seç."],
  "The station is off the air. It was there at {}.": ["Die Station ist nicht auf Sendung. Um {} war sie noch da.", "İstasyon yayında değil. En son {} saatinde vardı."],
  "The station is off the air.": ["Die Station ist nicht auf Sendung.", "İstasyon yayında değil."],
  "Listeners": ["Hörer", "Dinleyenler"],
  "Looking": ["Sieht nach", "Bakıyor"],
  "Quiet": ["Ruhig", "Sessiz"],
  "1 signal": ["1 Signal", "1 sinyal"],
  "{} signals": ["{} Signale", "{} sinyal"],
  "Put it on your website": ["Auf deine Website setzen", "Kendi sitene koy"],
  "Widgets for your website": ["Widgets für deine Website", "Siten için widget'lar"],
  "Choose what your visitors see, and copy the code into your page.": ["Wähle, was deine Besucher sehen, und kopiere den Code in deine Seite.", "Ziyaretçilerinin ne göreceğini seç ve kodu sayfana kopyala."],
  "Player": ["Player", "Oynatıcı"],
  "Station card": ["Karte der Station", "İstasyon kartı"],
  "Read messages": ["Gelesene Nachrichten", "Çözülen mesajlar"],
  "FT8 and FT4 as they arrive, for a screen at the club": ["FT8 und FT4, wie sie ankommen, für einen Bildschirm im Club", "Geldikçe FT8 ve FT4, kulüpteki bir ekran için"],
  "How lively the bands are": ["Was auf den Bändern los ist", "Bantlar ne kadar canlı"],
  "Badge": ["Plakette", "Rozet"],
  "One frequency, such as a net, a repeater or a beacon": ["Eine Frequenz, etwa eine Runde, ein Relais oder eine Bake", "Tek bir frekans, örneğin bir çevrim, röle veya işaret vericisi"],
  "The whole receiver with waterfall and tuning": ["Der ganze Empfänger mit Wasserfall und Abstimmung", "Şelale ve frekans ayarıyla bütün alıcı"],
  "Antenna, radio, computer and free places": ["Antenne, Funkgerät, Computer und freie Plätze", "Anten, radyo, bilgisayar ve boş yerler"],
  "For a home page: which band is worth a visit now": ["Für eine Startseite: welches Band sich gerade lohnt", "Ana sayfa için: şu an hangi bant dinlemeye değer"],
  "A small picture for forums and pages that allow nothing else": ["Ein kleines Bild für Foren und Seiten, die nichts anderes erlauben", "Başka bir şeye izin vermeyen forumlar ve sayfalar için küçük bir resim"],
  "Band": ["Band", "Bant"],
  "Name above it": ["Name darüber", "Üstündeki ad"],
  "Such as Our net on Sundays": ["Zum Beispiel Unsere Runde am Sonntag", "Örneğin Pazar çevrimimiz"],
  "Visitors may tune": ["Besucher dürfen abstimmen", "Ziyaretçiler frekansı değiştirebilir"],
  "Show the signals": ["Signale zeigen", "Sinyalleri göster"],
  "Show the station": ["Station zeigen", "İstasyonu göster"],
  "Colors": ["Farben", "Renkler"],
  "Dark": ["Dunkel", "Koyu"],
  "Light": ["Hell", "Açık"],
  "Like the visitor's device": ["Wie das Gerät des Besuchers", "Ziyaretçinin cihazı gibi"],
  "Color of the buttons": ["Farbe der Knöpfe", "Düğmelerin rengi"],
  "Like the visitor's browser": ["Wie im Browser", "Tarayıcıdaki gibi"],
  "Preview": ["Vorschau", "Önizleme"],
  "Code": ["Code", "Kod"],
  "For most websites": ["Für die meisten Websites", "Çoğu site için"],
  "Where scripts are not allowed": ["Wo keine Skripte erlaubt sind", "Komut dosyasına izin verilmeyen yerlerde"],
  "For forums": ["Für Foren", "Forumlar için"],
  "Copy": ["Kopieren", "Kopyala"],
  "Copied": ["Kopiert", "Kopyalandı"],
  "Nobody takes a place at the station until somebody presses Listen. If the station is off, a link stays.": ["Niemand belegt einen Platz an der Station, bevor jemand auf Anhören drückt. Ist die Station aus, bleibt ein Link stehen.", "Biri Dinle'ye basana kadar istasyonda yer tutulmaz. İstasyon kapalıysa yerinde bir bağlantı kalır."],
  "The owner of the station decides which websites may show this one. Ask them to add yours.": ["Der Betreiber der Station entscheidet, welche Websites das zeigen dürfen. Bitte ihn, deine einzutragen.", "Bunu hangi sitelerin gösterebileceğine istasyonun sahibi karar verir. Sitenin eklenmesini iste."],
  "This page is not encrypted. Websites with https:// can only show it as a link or as nothing at all.": ["Diese Seite ist nicht verschlüsselt. Websites mit https:// können sie nur als Link oder gar nicht zeigen.", "Bu sayfa şifreli değil. https:// kullanan siteler bunu yalnızca bağlantı olarak gösterir ya da hiç göstermez."],
  "Keys": ["Tasten: ← → abstimmen, ↑ ↓ Lautstärke, + − Zoom, Leertaste anhören, R aufnehmen",
    "Tuşlar: ← → frekans, ↑ ↓ ses, + − yakınlaştırma, boşluk dinle, R kaydet"],
};
const LANGUAGES = ["en", "de", "tr"];

let language = "en";

/** The text in the chosen language, with `values` in the places of `{}`. */
export function t(text, ...values) {
  const place = LANGUAGES.indexOf(language) - 1;
  const found = place < 0 ? text : WORDS[text]?.[place] ?? text;
  const full = text === "Keys" && place < 0 ? "Keys: ← → tune, ↑ ↓ volume, + − zoom, space listen, R record" : found;
  return full.replace(/\{\}/g, () => values.shift());
}

/** The chosen one, that of the browser, or English. */
export function choose(wanted) {
  const all = [wanted, ...navigator.languages ?? []].map((l) => l?.slice(0, 2));
  language = all.find((l) => LANGUAGES.includes(l)) ?? "en";
  document.documentElement.lang = language;
  for (const element of document.querySelectorAll("[data-t]")) element.textContent = t(element.dataset.t);
  for (const element of document.querySelectorAll("[data-l]")) element.setAttribute("aria-label", t(element.dataset.l));
  return language;
}
