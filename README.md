<p align="center">
  <img src="assets/icon.svg" width="96" height="96" alt="Katip">
</p>

<h1 align="center">Katip</h1>

<p align="center">
  Toplantılarını bot çağırmadan kaydeder, konuşmacıları ayırır, yazıya döker; özeti ve görevleri senin yerine çıkarır.
</p>

<p align="center">
  <a href="https://github.com/perseusdredd/katip/releases/latest"><b>İndir</b></a> ·
  <a href="#android">Android</a> ·
  <a href="#iphone">iPhone</a> ·
  <a href="#kendi-sunucun">Kendi sunucun</a> ·
  <a href="#kaynaktan-derleme">Kaynaktan derleme</a>
</p>

---

## Ne yapar?

Toplantıya bir "not alan bot" katılmaz. Katip bilgisayarında (ya da telefonunda) çalışır ve sesi doğrudan cihazdan kaydeder. Zoom, Meet, Teams, telefon görüşmesi ya da masa başı toplantı fark etmez.

Kayıt bitince Katip şunları yapar:

1. **Yazıya döker.** Deepgram nova-3 ile, Türkçe dahil onlarca dilde. Kendi terimlerini (şirket, ürün, isim) sözlüğe eklersen bir dahaki sefere doğru yazar.
2. **Konuşmacıları ayırır.** Senin mikrofonun ve karşı tarafın sesi ayrı kanallara kaydedilir; aynı kanaldaki farklı sesler de ayrılır. Bir konuşmacının ses örneğini dinleyip adını verirsin.
3. **Sesinden tanır.** Bir kişiye bir kez ad verdiğinde sonraki toplantılarda onu sesinden tanır (hesapla kullanırken).
4. **Özet ve görev çıkarır.** Claude ile: kararlar, konular, kim neyi ne zamana yapacak. Şablon seçebilirsin (birebir görüşme, satış, mülakat, proje toplantısı) ya da kendininkini yazarsın.
5. **Sorularını yanıtlar.** "Bu hafta hangi kararları aldık?", "Bütçe en son ne konuşuldu?" gibi soruları tek bir toplantıya ya da tüm toplantılarına sorabilirsin.

Bunlara ek olarak:

- **Kayıt sırasında not:** Kayıt sürerken aldığın notlar özetin önceliklerini belirler.
- **Toplantı algılama (Windows):** Bir toplantı uygulaması mikrofonu açınca kaydı önerir, toplantı bitmiş görünürse haber verir.
- **Kısayol ve küçük kayıt penceresi:** `Ctrl+Alt+Shift+R` kaydı başlatır/durdurur; kayıt sırasında süreyi ve ses seviyesini gösteren küçük bir pencere açılır.
- **Arama, etiketler, görev listesi:** Tüm toplantılarda tam metin arama ve etiketle filtreleme. Tüm açık görevler tek listede: son tarihe göre gruplu, kişiye ve metne göre süzülür, görev birine verilir; liste mesaja yapıştırmak için kopyalanır ya da takvime (.ics) aktarılır.
- **Tekrarlayan toplantılar:** Aynı etiketi taşıyan bir toplantının görevlerinde, önceki toplantılardan açık kalan işler de görünür.
- **Obsidian'a ekleme:** Bitmiş toplantıyı özet, görevler ve dökümle birlikte Obsidian kasana not olarak ekler (istersen otomatik).
- **Kesintiye dayanıklı:** Bilgisayar kapanırsa kayıt bozulmaz; Katip açılınca yarım kalan kaydı onarıp işler. Telefonda sekme kapansa da kayıt cihazda kalır, tekrar açınca yüklenir.
- **Ses dosyası yükle:** Telefonun ses kaydı, Zoom kaydı ya da başka bir kayıt (m4a, mp3, wav, flac, ogg; hesapla kullanırken opus ve webm de) yüklenir, kendi kaydın gibi işlenir. Dosyayı pencereye sürükleyip bırakmak da yeter.
- **Dinle:** Transkriptte bir satırın saatine tıkla, kayıt oradan çalsın (1×, 1,5×, 2×). Sohbetin cevaplarındaki kaynaklar da tıklanır: toplantı o anda açılır.
- **Bölümler:** Uzun bir toplantı konularına ayrılır (00:00 Bütçe, 12:04 Fuar…); bir bölüme tıklayınca transkript ve kayıt oradan açılır.
- **Konuşmacıyı düzelt:** Yanlış kişiye yazılmış bir cümleyi doğru kişiye taşı; ayrılmamış biri için yeni konuşmacı aç.
- **Kim ne kadar konuştu:** Konuşmacı başına konuşma payı. Toplantıda adıyla hitap edilen kişi için ad önerisi.
- **Son tarihler ve hatırlatma:** "Cuma", "haftaya salı" gibi söylenen tarihler göreve yazılır; günü gelen ve geciken görevler için masaüstü bildirimi.
- **Dışa aktar, paylaş:** Toplantıyı Markdown olarak al ya da toplantı notunu PDF olarak yazdır; katılımcılara takip e-postası taslağını tek tıkla hazırlat; hesapla kullanırken özet ve görevler için salt okunur bağlantı paylaş (transkript ve ses paylaşılmaz, bağlantı her an kapatılabilir).
- **Komut paleti:** `Ctrl+K` (macOS'ta `⌘K`) ile toplantı ve görev ara, kayıt başlat, sayfalara git, "Bu haftayı özetle". Aramadan açılan toplantı transkriptte bulunan yere atlar.
- **Kişiler:** İsim verdiğin herkes; kiminle kaç toplantı yaptın, en son ne zaman, açık görevleri. Bir kişiye tıklayıp onun hakkında soru sorabilirsin.
- **Claude'a bağla (MCP):** Claude Code toplantılarını, dökümleri ve görevleri okur; görev ekleyip tamamlayabilir. Ayarlar'daki komutu bir kez çalıştırman yeter; hesapla kullanırken anahtarlar Ayarlar'dan iptal edilebilir.

## İndir

[**Son sürüm →**](https://github.com/perseusdredd/katip/releases/latest)

| Platform | Dosya | Not |
|---|---|---|
| Windows 10/11 | `Katip_x.y.z_x64-setup.exe` (ya da `.msi`) | İmzasız: SmartScreen bir kez sorar → **Ek bilgi → Yine de çalıştır**. |
| macOS 11+ (Apple çipli ve Intel) | `Katip_x.y.z_universal.dmg` | İmzasız: ilk açılışta uygulamaya **sağ tık → Aç**. Mikrofon izni ister. |
| Android 8.0+ (arm64) | `Katip_x.y.z_arm64.apk` | Sunucusuz çalışır; doğrudan cihazda kaydedip işler. |
| iPhone | Uygulama mağazası yok, [web uygulaması](#iphone) olarak | Bir Katip sunucusu gerekir. |

### İlk kurulum (1–2 dakika)

1. Katip'i aç, **Ayarlar**'a gir.
2. **Yazıya döküm:** [Deepgram](https://console.deepgram.com) API anahtarını yapıştır. Yeni hesaplara 200 $ ücretsiz kredi veriliyor; bu, yaklaşık 350 saatlik toplantıya yetiyor.
3. **Özet ve görevler:** İki seçenekten birini seç:
   - **API anahtarı:** [Anthropic Console](https://console.anthropic.com)'dan bir anahtar al, kullandıkça ödersin.
   - **Claude aboneliği:** Bilgisayarında [Claude Code](https://claude.com/claude-code) kuruluysa ve giriş yaptıysan anahtar gerekmez.
4. **Kaydı başlat.**

Anahtar girmezsen Katip demo modunda çalışır: örnek bir döküm ve özetle uygulamayı denemek içindir.

## Android

Katip Android'de yerel bir Tauri uygulaması olarak sunucusuz çalışır. Ses telefonun mikrofonundan AAudio ile kaydedilir; ekran kilitliyken kaydın kesilmemesi için ön plan servisi ve uyanıklık kilidi kullanılır. API anahtarları Android Anahtar Deposu'nda (Keystore) saklanır. İstersen Ayarlar → Hesap'tan bir Katip sunucusuna da bağlanabilirsin.

> Android diğer uygulamaların (Zoom, Meet, telefon görüşmesi) sesini kaydetmeye izin vermez; kayıt odadaki sesi mikrofondan alır.

## iPhone

Katip telefonda bir web uygulaması (PWA) olarak çalışır ve ana ekrana eklenince uygulama gibi açılır.

1. Safari'de Katip sunucunun adresini aç.
2. Hesap oluştur (sunucu sahibinden davet kodu al) ya da giriş yap.
3. **Paylaş → Ana Ekrana Ekle.**

Telefonda kayıt telefonun mikrofonuyla yapılır ve kayıt bitince sunucuya yüklenip işlenir. Masaüstünde aynı hesapla giriş yaparsan iki cihaz aynı toplantıları görür.

> iOS, başka uygulamaların (Zoom, Meet) sesini web uygulamalarına vermez. Telefonda Katip, odadaki konuşmayı mikrofondan kaydeder. Kayıt sırasında ekran açık kalır; kilitlenirse iOS mikrofonu kapatır.

## Hesaplar ve gizlilik

- **Hesapsız (varsayılan):** Her şey yalnızca senin bilgisayarında kalır. Kayıtlar ve veritabanı uygulama klasöründe durur, API anahtarların işletim sisteminin anahtar deposunda (Windows Kimlik Bilgisi Yöneticisi, macOS Anahtar Zinciri) saklanır.
- **Hesapla:** Masaüstünde Ayarlar → Hesap'tan bir Katip sunucusuna giriş yaparsın. Kayıtlar bitince sunucuya yüklenir ve sunucuda işlenir. Her kullanıcının kütüphanesi ayrı bir veritabanında tutulur.
- **Sesin gittiği yerler:** Yazıya döküm için Deepgram'a, özet ve sohbet için Anthropic'e (Claude). Başka hiçbir yere gönderilmez.

## Kendi sunucun

Sunucu tek bir Docker imajıdır: hesaplar, iPhone web uygulaması, yüklenen kayıtların işlenmesi ve ses izi tanıma. Linux bir VPS'te:

```bash
git clone https://github.com/perseusdredd/katip.git && cd katip
cat > .env <<'EOF'
KATIP_INVITE=uzun-rastgele-bir-davet-kodu
TZ=Europe/Istanbul
# İsteğe bağlı: kullanıcılar kendi anahtarlarını Ayarlar'dan da girebilir.
DEEPGRAM_API_KEY=
ANTHROPIC_API_KEY=
EOF
docker build -f server/Dockerfile -t katip-server .
docker run -d --name katip --restart unless-stopped --env-file .env -v "$PWD/data:/data" -p 8080:8080 katip-server
```

Sonra önüne HTTPS koy. iPhone'da mikrofon yalnızca HTTPS'te çalışır. Caddy ile örnek:

```
katip.ornek.com {
    reverse_proxy localhost:8080
}
```

| Ortam değişkeni | Ne işe yarar |
|---|---|
| `KATIP_INVITE` | Kayıt için gereken davet kodu. Boşsa yalnızca ilk hesap açılabilir. |
| `DEEPGRAM_API_KEY`, `ANTHROPIC_API_KEY` | Kendi anahtarını girmemiş kullanıcılar için varsayılan anahtarlar. Bunları kullanan hesapların aylık bir hakkı olur (aşağıda). |
| `KATIP_FREE_MINUTES`, `KATIP_FREE_CHATS` | Sunucunun anahtarlarıyla bir hesabın ayda yazıya dökülebilecek dakikası ve sorabileceği soru sayısı (varsayılan 60 ve 100). Hak dolunca kayıt ya da soru reddedilir; Ayarlar'da "Bu ayki kullanım" görünür. |
| `TZ` | Toplantı tarihlerinin saat dilimi: "yarın", "cuma" gibi son tarihler ve sohbetteki "bugün" buna göre hesaplanır. İmajda varsayılanı `Europe/Istanbul`. |
| `KATIP_DATA` | Veri klasörü (varsayılan `/data`): hesaplar, her kullanıcının veritabanı ve kayıtları. |

Bir hesaba kendi aylık hakkını vermek için (ör. ücretli plan): `docker exec katip katip-server limits <e-posta> <dakika> <soru>`.

Yedek almak için `data/` klasörünü kopyalaman yeterli.

## Kaynaktan derleme

Gerekenler: [Rust](https://rustup.rs), [Node.js 22](https://nodejs.org) ve [Tauri önkoşulları](https://tauri.app/start/prerequisites/).

```bash
cd app
npm ci
npx tauri dev      # geliştirme
npx tauri build    # kurulum dosyası
```

Android (JDK 17+, Android SDK platform 36, NDK 27 ve `aarch64-linux-android` Rust hedefi gerekir):

```bash
rustup target add aarch64-linux-android
cd app
npm ci
npx tauri android build --apk --target aarch64
```

Üretilen imzasız APK `app/src-tauri/gen/android/app/build/outputs/apk/universal/release/` altındadır; cihaza kurmadan önce `zipalign` ve `apksigner` ile imzalanır.

Testler: `cargo test` (`app/src-tauri` ve `server` içinde), `npm test` ve `npx tsc --noEmit -p .` (`app` içinde).

Bir `v*` etiketi push'landığında GitHub Actions, Windows ve macOS kurulumlarını ve Android APK'sını derleyip o sürüme ekler. APK yalnızca imzalanabilirse eklenir: depo sırlarında `ANDROID_KEYSTORE` (`.jks` dosyasının base64 hali) ve `ANDROID_KEYSTORE_PASSWORD` olmalı. Güncellemelerin kurulabilmesi için hep aynı anahtar kullanılmalı. Sürüm notları ve uygulamadaki "Yenilikler" penceresi `app/CHANGELOG.md`'deki `## <sürüm>` bölümünden gelir; uygulama içi güncellemenin okuduğu `latest.json` da sürüme eklenir.

`npx tauri build`, güncelleme paketlerini imzalamak için `TAURI_SIGNING_PRIVATE_KEY` (ve `_PASSWORD`) ister. Anahtarın yoksa `--config '{"bundle":{"createUpdaterArtifacts":false}}'` ile derle.

## Proje yapısı

```
app/              Masaüstü ve Android uygulaması (Tauri 2 + React) ve iPhone web uygulamasının arayüzü
  src/            Arayüz. bridge.ts: komutları yerel uygulamada Tauri'ye, tarayıcıda sunucuya yollar
  src-tauri/      Kayıt (Windows: WASAPI, macOS: CoreAudio, Android: AAudio), SQLite, yazıya döküm, özet
server/           Hesap sunucusu (Rust, axum): masaüstündeki aynı veritabanı ve işleme kodunu kullanır
```

## Bilinen sınırlar

- **macOS ve Android:** Şimdilik yalnız mikrofon kaydediliyor. Online toplantıda karşı tarafın sesi, kulaklık takılı değilse mikrofon üzerinden kayda girer.
- **Toplantı algılama:** Yalnızca Windows'ta çalışıyor.
- **Ses izi tanıma:** Hesapla kullanırken (sunucuda) çalışıyor.
- **Kurulum dosyaları:** İmzasız.

## Lisans

[MIT](LICENSE)
