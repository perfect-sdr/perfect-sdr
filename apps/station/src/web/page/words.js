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
