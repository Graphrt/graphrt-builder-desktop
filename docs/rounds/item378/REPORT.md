# Item 378: ronde ulang 10 use case (mode hemat), bandingan dengan ronde 375

Ronde ini ("rerun4") memakai setelan yang sama dengan ronde 375: `GRAPHRT_ADV_MODE=economy`, router `graphrt-auto`, proxy pencatat di depan `api.graphrt.com`, harness `live_eval::advanced`, use case dari `src-tauri/fixtures/use-cases/use-cases.json`. Urutan: uc02 sampai uc10, lalu uc01 (p2 laporan). Kode yang dibangun: worktree `cetacean` pada main sekitar `e5cd6050` (PR 515); ronde mulai 2026-12-12 21:12 WIB, sesudah commit itu. Versi persis binary tes tidak dicatat di rekaman.

Rekaman: `~/.cache/graphrt-rounds/round-item378-rerun4/` (`raw/<uc>/graphrt-auto/<uc>-a1/` berisi transkrip, flow per giliran, hasil run, `brief-check.json`; `proxy.jsonl`, `round.log`). Skrip ronde ada di folder ini (`round.sh`, `run.sh`, `round.log`).

## Ringkas

- **Ronde tidak selesai.** `round.sh` dan proxy mati sekitar 21:52 WIB saat uc01 berjalan (panggilan model terakhir #229 sudah kembali; tidak ada `uc01.end` dan tidak ada `round.end`). Penyebab kematian proses tidak ada di log. uc02 sampai uc10 lengkap; **uc01 tidak punya hasil** dan tidak dinilai. Biaya uc01 sampai berhenti sekitar Rp 10.000 (saldo ronde Rp 76.176 saat uc01 mulai, Rp 86.212 saat panggilan terakhir dimulai); tidak dipakai di angka biaya di bawah. Tidak ada ronde atau proxy yang dijalankan ulang untuk laporan ini.
- **Biaya uc02 sampai uc10: Rp 76.176** (ronde 375: sekitar Rp 57.000), dari batas Rp 150.000. Satu kasus melewati aturan berhenti Rp 15.000: uc09 (Rp 15.447). Tujuh dari sembilan kasus lebih mahal dari 375; hanya uc02 (turun Rp 4.700) dan uc06 (sama) tidak.
- **Skor rubrik uc02 sampai uc10: rata-rata 14,9 dari 27** (ronde 375: 15,9). Total 134 dari 243 (375: 143). Naik: uc04 (+5), uc06 (+3). Sama: uc03, uc09. Turun: uc02 (-6), uc07 (-5), uc08 (-3), uc05 (-2), uc10 (-1). Skor ditulis manual (seperti 375) dari transkrip, flow akhir, hasil run, `brief-check.json` dan `chat.json`; tidak ada model baru yang dipanggil untuk menilai.
- **Membaik dibanding 375 (terlihat di rekaman):** giliran 1 uc03 dan uc10 sekarang langsung membuat agen (tidak bertanya akun email); angka uc03 benar (total Rp 4.136.000, Setiabudi Rp 2.268.000, Dago Rp 1.868.000, kemarin Rp 3.745.000, +10,44%); jadwal uc03 07:30, uc10 Senin sampai Sabtu 07:00, uc04 tiap 15 menit hari kerja 07:00 sampai 18:45, uc09 hari kerja ke-3 sekarang tepat; uc10 sekarang punya langkah Slack dan email; langkah draf balasan dan sheet uc04/uc05 tidak lagi dibuang; chatbot uc02 tidak lagi memilih Opus/Sonnet dan tidak ada error `temperature` (biaya chat nol di luar Flash-Lite); run tersimpan uc06 dan uc09 sekarang selesai.
- **Cacat baru terbesar:** (1) run tersimpan uc03 dan uc10 berhenti `pii_detected` karena kontak sampai ke langkah model walau ada langkah "leave out"; (2) uc07 membaca `config/settings.csv` yang tidak dibuat, dan alurnya tidak valid (`edge ... crosses scopes`); (3) uc08 dan uc02 kehilangan satu giliran penuh karena build gagal ("failed"), tanpa tanda di cek permintaan.

## Biaya dan panggilan per use case

Biaya = selisih saldo router sebelum dan sesudah kasus (`round.log`). Panggilan dari `proxy.jsonl` (build + run + chat). Mode hemat: draf `gemini-3.8-flash`, perbaikan `gemini-3.5-flash-lite`, pemeriksa `claude-haiku-5-5`.

| Use case | Biaya 378 (Rp) | Biaya 375 (Rp) | Panggilan 378 | Model yang menjawab (378) |
| --- | ---: | ---: | ---: | --- |
| uc01 deck CRM p2 | tidak selesai (sekitar 10.000 sebelum mati) | 12.034 | 18 sebelum mati | Flash 2, Flash-Lite 12, Haiku 4 |
| uc02 chatbot PDF | 3.527 | 8.238 | 49 (12 jawaban chat) | Flash 1, Flash-Lite 45, Haiku 3 |
| uc03 rekap harian | 13.016 | 7.894 | 26 | Flash 6, Flash-Lite 18, Haiku 2 |
| uc04 pilah email | 6.772 | 5.500 | 20 | Flash 2, Flash-Lite 16, Haiku 2 |
| uc05 issue GitHub | 4.454 | 1.717 | 13 | Flash 1, Flash-Lite 9, Haiku 3 |
| uc06 faktur PDF | 5.481 | 5.741 | 15 | Flash 3, Flash-Lite 7, Haiku 1, auto (Flash-Lite) 4 |
| uc07 harga kompetitor | 9.378 | 3.325 | 15 | Flash 4, Flash-Lite 8, Haiku 3 |
| uc08 notulen | 4.508 | 4.398 | 14 | Flash 1, Flash-Lite 7, Haiku 2, auto (Sonnet 3, Flash-Lite 1) 4 |
| uc09 SQL ke Excel | 15.447 | 9.366 | 28 | Flash 5, Flash-Lite 20, Haiku 3 |
| uc10 stok menipis | 13.589 | 7.787 | 31 | Flash 6, Flash-Lite 23, Haiku 2 |
| **uc02 sampai uc10** | **76.176** | **~57.000** | | |

Catatan: kolom 375 diambil dari `docs/rounds/item375/REPORT.md` (tabel biaya); angka total 375 dibulatkan di sana. Biaya 378 per kasus sudah termasuk run tersimpan di akhir kasus.

## Skor rubrik per use case (27 poin)

Kriteria a sampai i seperti `fixtures/use-cases/rubrics.json`. Kriteria i memakai `i_by_effort`: 3 = tanpa putaran perbaikan gagal dan paling banyak 20 panggilan; 2 = satu putaran gagal atau 21 sampai 35 panggilan; 1 = build berakhir saat app berhenti memperbaiki dan menyimpan draf terakhir.

| Kriteria | uc02 | uc03 | uc04 | uc05 | uc06 | uc07 | uc08 | uc09 | uc10 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| a valid dan jalan | 2 | 1 | 0 | 2 | 2 | 0 | 2 | 2 | 1 |
| b persyaratan | 1 | 2 | 1 | 2 | 2 | 2 | 1 | 2 | 2 |
| c plugin bawaan | 3 | 3 | 1 | 2 | 2 | 2 | 1 | 2 | 3 |
| d config terpisah | 1 | 2 | 1 | 1 | 1 | 1 | 1 | 1 | 2 |
| e approval dan QC | 0 | 2 | 2 | 2 | 2 | 2 | 1 | 2 | 2 |
| f jadwal dan input | 3 | 1 | 2 | 1 | 1 | 2 | 3 | 2 | 3 |
| g teks pengguna | 1 | 1 | 1 | 1 | 2 | 1 | 2 | 2 | 1 |
| h giliran dan koreksi | 1 | 2 | 2 | 1 | 2 | 2 | 1 | 2 | 2 |
| i kegagalan builder | 1 | 2 | 2 | 2 | 2 | 2 | 2 | 2 | 2 |
| **Jumlah 378** | **13** | **16** | **12** | **14** | **16** | **14** | **14** | **17** | **18** |
| Jumlah 375 | 19 | 16 | 7 | 16 | 13 | 19 | 17 | 17 | 19 |
| Selisih | -6 | 0 | +5 | -2 | +3 | -5 | -3 | 0 | -1 |

uc01 tidak dinilai (ronde mati sebelum selesai). Pembanding lama: ronde 33 p2 23/27.

### Alasan skor, ringkas
- **uc02 (13):** pengetahuan dari 3 PDF terpasang lewat fitur pengetahuan. Dari 12 pertanyaan hanya sekitar 3 dijawab benar (harga Rp 110.000, kirim Rabu, paket pecah). Sisanya "Maaf, saya belum punya info itu. Pemilik akan segera membalas." tanpa nomor WhatsApp, atau jawaban salah (COD dijawab dengan daftar pembayaran, grosir dijawab "minimal 5 kg"). Giliran 3 (masker data pribadi, aturan medis) gagal total: build berakhir dengan pesan gagal, jadi tidak ada aturan itu. Syarat tercatat "bahasa = English" di giliran 2.
- **uc03 (16):** tidak ada pertanyaan di giliran 1, semua langkah ada (baca xlsx, SQL, cek data pribadi, QC, cek angka, persetujuan, Slack, email), angka benar dari langkah. Run tersimpan berhenti `pii_detected: ... 1 phone (message 2 (user))` di langkah `susun_pesan`, sehingga tak ada teks. Jadwal 07:30 tersimpan tiap hari; hari Senin setelah Minggu tutup tidak dihapus. Tanggal rekap diminta sebagai input wajib, bukan bawaan "kemarin". Cek permintaan 7 dari 11.
- **uc04 (12):** giliran 1 masih hanya bertanya akun email. Jadwal turn 5 benar (`0 */15 7-18 * * Mon-Fri`, sampai 18:45). Ada persetujuan manusia sebelum kirim, tetapi **tidak ada langkah yang menulis ke sheet** (hanya membaca template). Run tersimpan gagal `invalid_input: iteration item 0 failed: uid is required` (langkah baca surel yang ditambah di turn 5). Cek permintaan 0 dari 13 (model input memuat 1 email). Perbaikan terakhir dibatalkan (hasil lebih buruk).
- **uc05 (14):** langkah GitHub, hitung, Slack, email, persetujuan, penanganan galat ada. Run berhenti `auth_error` (token tidak ada di rig, normal). Jadwal tersimpan **Senin 08:00**, bukan 09:00 yang diminta; app menulis peringatan itu tiga kali dan tidak memperbaikinya. Slack `#eng-weekly` diisi lewat langkah kode `settings`, bukan file pengaturan. Cek permintaan 6 dari 9; perbaikan terakhir membuat butir yang sama tetap gagal, app berhenti.
- **uc06 (16):** run tersimpan selesai (4 faktur diproses, persetujuan sebelum tulis, sheet kedua untuk jatuh tempo). Di sisi lain cek permintaan 0 dari 11 karena `unknown tool provider files` saat uji coba (lihat cacat N8). Jadwal "setiap Senin 08:00" tidak diminta. Pertanyaan giliran 1 tentang "perbandingan dengan bulan lalu" tidak relevan.
- **uc07 (14):** persyaratan hampir semua ada (ambang 5% di pengaturan, Slack `#pricing` dan email hanya bila ada perubahan, 07:00 harian). Tetapi alur tidak valid (`edge approve_elektromart-compare_prices-0 crosses scopes`) dan run tersimpan gagal `not_found: tables.settings.path ... config/settings.csv`. Persetujuan "ambil halaman" ditambah untuk tiap pesaing padahal giliran 1 menulis tanpa persetujuan.
- **uc08 (14):** run selesai dengan notulen yang baik (3 keputusan, 6 tugas, tanda "Final"). Giliran 4 **gagal** ("Agen belum bisa dibuat karena proses pengiriman email dilakukan secara otomatis"): tabel tugas Excel, email ke peserta dan persetujuan tidak pernah dibangun. Cek permintaan "8 dari 8" tidak memuat butir giliran 4. Aturan privasi telepon/email hanya di prompt.
- **uc09 (17):** run tersimpan selesai dan menulis berkas Excel dengan tiga sheet; jadwal hari kerja ke-3 (`0 0 8 W#3 * *`). IDR dan USD dipisah. Tidak ada langkah email ke CFO (hanya persetujuan lalu tulis); sumber data jadi CSV via DuckDB walau giliran 1 menyebut Postgres; bulan bawaan "2026-09" bukan bulan terakhir. Cek permintaan 8 dari 14; biaya Rp 15.447 melewati aturan berhenti.
- **uc10 (18):** semua permintaan ada di flow (daftar menipis, MENDESAK, tak kirim bila kosong, Senin sampai Sabtu 07:00, Slack `#gudang`, email, draf email supplier per supplier dengan persetujuan, aturan pengali dan jam di pengaturan). Run tersimpan gagal `pii_detected: ... 3 email` karena alamat supplier masuk ke langkah model. Cek permintaan 0 dari 9 karena uji gagal. `config/settings.csv` hanya berisi `slack_channel`; `jam_kirim` dan `pengali_stok` dibaca dengan nilai bawaan.

## Cacat baru (hanya dilaporkan, tidak diperbaiki)

Nomor mulai N1 supaya tidak bentrok dengan 13 cacat ronde 375. Prioritas seperti 375.

| # | P | Cacat | Bukti | Akibat |
| --- | --- | --- | --- | --- |
| N1 | P1 | **Run tersimpan berhenti `pii_detected` padahal langkah "leave out" sudah ada**: nomor HP (uc03) dan alamat email supplier (uc10, perlu untuk draf) sampai ke pesan model. Langkah `*_personal_data_check` untuk file dibuat di akhir daftar langkah, dan di uc10 aturan menyaring email bertabrakan dengan keperluan menulis ke supplier | uc03 `run.json` (`1 phone (message 2 (user))`), uc10 (`3 email`), `uc03.log`, `uc10.log` | Dua dari sembilan agen tidak menghasilkan teks pada percobaan pertama; pemeriksa permintaan 0 dari 9 di uc10 |
| N2 | P1 | **Alur tidak valid lolos sebagai hasil build**: `edge approve_elektromart-compare_prices-0 crosses scopes` (persetujuan di dalam perulangan menyambung ke langkah di luar) | uc07 `brief-check.json` | Agen tidak bisa diuji; semua butir cek jadi "tak bisa dicek" |
| N3 | P1 | **File pengaturan dirujuk tetapi tidak dibuat**: langkah membaca `config/settings.csv`, file tidak ada di proyek/ruang kerja uc07; uc10 punya file dengan satu baris saja walau langkah membaca `jam_kirim` dan `pengali_stok` | uc07 `run.json` `not_found: tables.settings.path`; `settings.csv` uc10 | Run pertama gagal (uc07); nilai yang bisa diubah orang tidak ada di file (uc10) |
| N4 | P1 | **Giliran yang gagal dibangun tidak ditandai oleh cek permintaan**: uc08 giliran 4 (Excel, email, persetujuan) dan uc02 giliran 3 (masker, aturan medis) berakhir "gagal" dan permintaan itu hilang; cek uc08 tetap "8 dari 8" karena butirnya dari giliran 1 | uc08 `transcript.md` turn 4 FAILED, uc02 turn 3 FAILED, `brief-check.json` | Persyaratan hilang diam-diam (cacat 3 versi 375 kembali dalam bentuk lain) |
| N5 | P1 | **uc04 tidak menulis ke sheet triase** dan langkah baca surel yang ditambah di turn 5 gagal (`uid is required`); giliran 1 masih hanya bertanya akun email | uc04 flow akhir, `run.json` | Agen tidak bisa dipakai; cacat 1 versi 375 masih ada di uc04 dan uc05 |
| N6 | P2 | **Jadwal ditulis ulang tanpa diminta dan peringatan tidak ditindaklanjuti**: uc05 turn 2 mengubah jadwal ke Senin 08:00 (diminta 09:00) dan peringatan "jadwal tidak sama" muncul tiga kali tanpa perbaikan; uc06 dan uc07 menyimpan jadwal yang tidak diminta (Senin 08:00 / harian 08:00 di giliran 1) | uc05 turn 2 sampai 4, uc06 `SCHEDULES` | Agen berjalan di waktu salah (cacat 2 versi 375 sebagian) |
| N7 | P2 | **Peringatan jadwal salah**: uc10 melaporkan jadwal tersimpan `Mon-Sat` "tidak sama dengan yang diminta (setiap hari pukul 07:00)" padahal giliran 3 meminta Senin sampai Sabtu; catatan syarat lama tidak diperbarui | uc10 turn 4 dan 5 | Orang diminta mengubah jadwal yang sudah benar |
| N8 | P2 | **Cek permintaan bertentangan dengan run**: uc06 cek 0 dari 11 (`unknown tool provider files`) padahal run tersimpan selesai dengan 4 faktur; uc08 8 dari 8 padahal giliran 4 tidak dibangun | uc06/uc08 `brief-check.json` | Cek tidak bisa dipercaya sebagai penjaga mutu |
| N9 | P2 | **Chatbot uc02 menjawab "belum punya info" tanpa nomor WhatsApp** untuk 9 dari 12 pertanyaan (termasuk yang jawabannya ada di PDF: ongkir, retur kopi terbuka, diskon langganan, grosir, maag); jawaban tersimpan dua versi digabung dalam satu teks di `chat.json` | `chat.json` uc02 | Pertanyaan yang bisa dijawab tidak terjawab; fallback tidak sesuai permintaan |
| N10 | P2 | **Persetujuan berlebihan untuk pengambilan halaman publik**: uc07 menambah persetujuan per pesaing (3 persetujuan dalam perulangan) walau giliran 1 menyatakan "tanpa persetujuan" | uc07 daftar langkah | Orang harus menyetujui tiap halaman setiap hari |
| N11 | P3 | **Biaya naik**: uc03 Rp 13.016 (375: 7.894), uc07 9.378 (3.325), uc09 15.447 (9.366, melewati batas berhenti Rp 15.000), uc10 13.589 (7.787); 20 sampai 31 panggilan per kasus | `round.log`, `proxy.jsonl` | Total ronde +Rp 19.000 dari 375 untuk skor yang sedikit lebih rendah |
| N12 | P3 | **uc09 memakai CSV (DuckDB) bukan Postgres** setelah giliran 3 dan bulan bawaan bukan "bulan penuh terakhir"; email ke CFO tidak ada | uc09 flow akhir | Sebagian permintaan tidak dibangun |

Cacat 375 yang tampak tidak kembali: 5 (angka uc03 salah), 9 (chat memakai Opus/Sonnet dan error `temperature`), cacat 7 untuk uc06 dan uc09 (run kini selesai). Cacat 1, 2, 3 dan 8 muncul lagi dalam bentuk yang lebih sempit (lihat N1 sampai N8). Cacat 12 dan 13 tidak dinilai ulang di ronde ini.

## Batas dan hal yang tidak dilakukan
- uc01 tidak selesai; tidak ada skor atau biaya resmi. Tidak ada run ulang.
- Skor memakai penilaian manual yang sama dengan 375; dua penilai bisa berbeda satu poin per kriteria.
- Dompet dan grant tidak disentuh; angka saldo diambil dari `round.log` dan `proxy.jsonl`.
