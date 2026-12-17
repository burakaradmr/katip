-- Built-in summary templates (Turkish). Users duplicate them to edit.
INSERT INTO templates (id, title, context, sections, auto_apply, built_in, created_at, updated_at) VALUES
('builtin-1on1', 'Birebir görüşme', 'İki kişinin düzenli birebir toplantısı',
 '[{"title":"Gündem","instructions":"Konuşulan başlıklar, kısa maddeler"},{"title":"Geri bildirim","instructions":"Verilen ve alınan geri bildirimler, kimden kime"},{"title":"Kararlar","instructions":"Varılan kararlar"},{"title":"Sonraki adımlar","instructions":"Kim, neyi, ne zamana kadar yapacak"}]',
 0, 1, 0, 0),
('builtin-sales', 'Satış görüşmesi', 'Bir müşteri veya potansiyel müşteriyle yapılan satış ya da keşif görüşmesi',
 '[{"title":"Müşteri","instructions":"Şirket, katılımcılar ve rolleri"},{"title":"İhtiyaçlar ve sorunlar","instructions":"Müşterinin anlattığı ihtiyaçlar, sıkıntılar, mevcut çözümleri"},{"title":"Bütçe ve zamanlama","instructions":"Bütçe, karar süreci, karar vericiler, tarihler"},{"title":"İtirazlar","instructions":"Dile getirilen çekinceler ve verilen yanıtlar"},{"title":"Sonraki adımlar","instructions":"Üzerinde anlaşılan takip adımları ve tarihleri"}]',
 0, 1, 0, 0),
('builtin-interview', 'İş mülakatı', 'Bir adayla yapılan iş görüşmesi',
 '[{"title":"Aday","instructions":"Adayın geçmişi ve deneyimi, adayın kendi anlatımıyla"},{"title":"Güçlü yönler","instructions":"Görüşmede öne çıkan güçlü yönler, örneklerle"},{"title":"Soru işaretleri","instructions":"Zayıf yönler, belirsiz kalan noktalar"},{"title":"Adayın soruları","instructions":"Adayın sorduğu sorular"},{"title":"Değerlendirme","instructions":"Görüşmeden çıkan genel izlenim; tavsiye uydurma, sadece konuşulanlara dayan"}]',
 0, 1, 0, 0),
('builtin-project', 'Proje toplantısı', 'Bir ekibin proje durumu, planlama veya stand-up toplantısı',
 '[{"title":"Durum","instructions":"Her iş kalemi veya kişi için güncel durum"},{"title":"Engeller","instructions":"Takılan noktalar ve riskler"},{"title":"Kararlar","instructions":"Alınan kararlar ve gerekçeleri"},{"title":"Sonraki adımlar","instructions":"Kim, neyi, ne zamana kadar yapacak"}]',
 0, 1, 0, 0);
