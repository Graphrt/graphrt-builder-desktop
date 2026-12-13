# Item 378: ronde berbayar kelima (rerun5), hanya use case yang berubah, sesudah perbaikan P1 (#518)

Kode: main `552f2fc7` (memuat #518). Mode hemat (`GRAPHRT_ADV_MODE=economy`), router `graphrt-auto`, proxy pencatat di depan `api.graphrt.com`, harness `live_eval::advanced`, akun uji `router-e2e`. Skrip ada di `rerun5/` (`round.sh`, `run.sh`, `autoscore.py`, `stats.py`, `round.log`, `proxy-stats.txt`). Rekaman mentah: `~/.cache/graphrt-rounds/round-item378-rerun5/` (`raw/<uc>/`, `proxy.jsonl`, `<uc>.log`).

## Ringkas

- **Saldo**: awal Rp 43.353,8; akhir **Rp 12.071,6** (dicek lewat `GET /v1/wallet` setelah ronde). Biaya ronde **Rp 31.282**. Dompet dan grant tidak disentuh, tidak ada tambah saldo.
- **Yang selesai**: uc04, uc08, uc02 (lengkap, lima giliran, run tersimpan, cek permintaan). **uc03 berhenti di giliran 2** karena lantai biaya harness (build giliran 1 sendiri sudah Rp 14.342). **uc10 dan uc07 tidak dijalankan**: aturan ronde berhenti bila saldo di bawah Rp 19.000 sebelum kasus baru (sisa Rp 12.071 tidak cukup untuk kasus yang di ronde 4 menelan Rp 9.378 sampai Rp 13.589). Tidak ada proses yang mati diam-diam; proxy, `round.sh` dan pemantau hidup sampai `round.end`.
- **Skor manual (27 poin)**: uc04 **13**, uc08 **12**, uc02 **16**; rata-rata 13,7 (rerun4 untuk tiga kasus yang sama: 13,0; ronde 375: 14,3). uc03, uc10, uc07 tidak dinilai.
- **Terbukti oleh pembayaran ini**: N5 (uc04 tidak lagi membaca `uid`, dan ada langkah tulis ke sheet `excel-csv.write`); N4 sebagian (uc08 giliran 4 sekarang **berhasil dibangun**; tetapi uc02 giliran 3 gagal lagi dan cek tidak memuat butir untuk permintaan yang hilang); N1 pada build uc03 (langkah model membaca `baca_transaksi_personal_data_check.fixed.rows`, uji coba jalan; run tersimpan belum sempat).
- **Tidak terbukti / muncul lagi**: N1 uc04 muncul dalam bentuk baru (alamat kotak surat yang ditulis builder ke prompt sistem menghentikan run tersimpan lewat `pii_guard`); N2 dan N3 (uc07, uc10) tidak diuji karena kasusnya tidak dijalankan.
- **Cacat baru** (hanya dilaporkan): N13 sampai N18 di bawah.

## Biaya dan panggilan

Biaya = selisih saldo router sebelum dan sesudah kasus (`round.log`), termasuk run tersimpan. Panggilan dari `proxy.jsonl` (build, cek, run, chat), jadi lebih banyak dari "panggilan builder" di harness.

| Use case | Biaya 378 rerun5 (Rp) | rerun4 (Rp) | 375 (Rp) | Panggilan proxy | Panggilan builder (harness) | Model yang menjawab |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| uc04 pilah email | 12.019 | 6.772 | 5.500 | 48 (2 ditolak proxy, 1 batas laju router) | 29 | Flash 9, Flash-Lite 32, Haiku 2 |
| uc08 notulen | 2.204 | 4.508 | 4.398 | 11 | 11 | Flash 1, Flash-Lite 6, Haiku 3 |
| uc02 chatbot PDF | 2.716 | 3.527 | 8.238 | 34 (12 jawaban chat) | 10 | Flash 1, Flash-Lite 30, Haiku 2 |
| uc03 rekap harian (giliran 1 saja) | 14.342 | 13.016 (penuh) | 7.894 (penuh) | 25 | 22 | Flash 7, Flash-Lite 13, Haiku 3 |
| uc10, uc07 | tidak dijalankan | 13.589 / 9.378 | 7.787 / 3.325 | | | |
| **Jumlah ronde** | **31.282** | | | | | |

Router meminta konfirmasi (`402 confirm_required`, perkiraan besar terhadap saldo) di panggilan pertama tiap kasus; harness mengonfirmasi otomatis dan panggilan kedua lolos. Itu terjadi di empat kasus dan terhitung sebagai satu panggilan non-200 per kasus di tabel proxy.

## Skor rubrik 27 poin (manual)

Kriteria a sampai i dari `fixtures/use-cases/rubrics.json`. Perbandingan memakai angka rerun4 di `REPORT.md` folder ini (skor manual yang dikomit) dan ronde 375.

| Kriteria | uc04 | uc08 | uc02 |
| --- | --- | --- | --- |
| a valid dan jalan | 1 | 1 | 3 |
| b persyaratan | 1 | 2 | 2 |
| c plugin bawaan | 2 | 1 | 3 |
| d config terpisah | 1 | 0 | 1 |
| e approval dan QC | 2 | 1 | 0 |
| f jadwal dan input | 3 | 2 | 3 |
| g teks pengguna | 1 | 1 | 2 |
| h giliran dan koreksi | 1 | 2 | 1 |
| i kegagalan builder | 1 | 2 | 1 |
| **Jumlah rerun5** | **13** | **12** | **16** |
| Jumlah rerun4 | 12 | 14 | 13 |
| Jumlah 375 | 7 | 17 | 19 |
| Selisih terhadap rerun4 | +1 | -2 | +3 |
| Selisih terhadap 375 | +6 | -5 | -3 |

(Di `~/.cache/.../round-item378-rerun4/REPORT.md` ada versi lain skor rerun4 dari penilaian manual yang lebih belakangan: uc02 15, uc04 12, uc08 19. Selisih dua penilaian manual untuk agen yang sama itu persis masalah yang diusulkan `FIXES-P1.md`; di bawah ini dibandingkan dengan angka yang dikomit.)

### Alasan skor, ringkas
- **uc04 (13):** giliran 1 masih hanya bertanya akun email, tetapi kini kasus selesai tanpa error `uid` dan ada langkah tulis ke sheet triase (`excel-csv.write` dengan persetujuan manusia sebelumnya). Jadwal benar (`0 */15 7-18 * * Mon-Fri`, Asia/Jakarta). Run tersimpan **gagal**: `pii_detected: ... 1 email (message 1 (system))`, yaitu alamat kotak surat bersama yang ditulis builder ke prompt sistem di giliran 2. Giliran 3 (masker telepon dan kartu) memakan enam draf tidak valid dan berakhir dengan menghapus kolom `body` dan `from` dari model (klasifikasi hanya dari subjek, kolom "From" diisi `[Redacted]`); syarat bahasa dari giliran 4 hilang dari prompt. Cek permintaan 0 dari 11: kolom "tak bisa dicek" setelah dua panggilan model ditolak proxy dan satu kena batas laju router. Build Rp 5.828 oleh cek, 29 panggilan builder, berhenti karena "perbaikan terakhir tidak mengubah butir yang gagal".
- **uc08 (12):** giliran 4 (dua berkas, persetujuan sebelum email) **berhasil dibangun** (di rerun4 gagal). Tetapi seluruh pekerjaan ada dalam satu langkah `agent` yang membaca transkrip lewat alat berkas, memakai `excel-csv/*`, dan menghitung tenggat sendiri; aturan privasi hanya satu baris di prompt (nomor Pak Hadi akan sampai ke model karena model membaca berkasnya); penerima email dari kolom formulir, bukan config; tidak ada file pengaturan. Run tersimpan gagal `tool_not_found: unknown tool provider excel-csv`. Cek permintaan 5 dari 6 dengan butir hanya dari giliran 1 (tidak ada butir untuk giliran 2 sampai 5). Biaya paling murah dari semua kasus (Rp 2.204, 11 panggilan).
- **uc02 (16):** 12 pertanyaan semua dijawab tanpa error; enam sampai tujuh benar (harga Rp 110.000, kirim Rabu, retur kopi terbuka, COD, grosir lewat email, tidak ke luar negeri, promo dan espresso); salah atau kosong: ongkir Bandung, paket pecah, diskon langganan ("Maaf, saya belum punya info itu. Pemilik akan segera membalas." tanpa nomor WhatsApp); maag dijawab "tidak memberikan nasihat medis" tanpa arahan dokter; grosir membocorkan penanda `[HAND_OFF: not_sure]` ke pelanggan. Pengetahuan lewat `knowledge-retrieval` (c = 3). Giliran 3 (masker data pribadi, aturan medis) **gagal lagi** (tiga draf tidak valid soal persetujuan sebelum langkah masker) sehingga tidak ada aturan masker/medis; syarat tercatat giliran 2 menulis "bahasa = English".
- **uc03:** hanya giliran 1 yang selesai: alur memuat cek data pribadi dan langkah model membaca `.fixed.rows`, uji coba jalan, tetapi tujuh draf tidak valid ("rule `no_sales` raises ... tanggal None") menghabiskan Rp 14.342 dan batas build kasus menghentikan harness di awal giliran 2. Tidak ada run tersimpan, tidak dinilai.

## Dua penilai: manual lawan usulan otomatis

`rerun5/autoscore.py` mengerjakan usulan `FIXES-P1.md` tanpa memanggil model: a dari status run tersimpan (atau 12 jawaban chat), b dari rasio butir cek permintaan yang terpenuhi, d dari `config/*.csv` dibaca dan tanpa alamat atau nomor literal di langkah, e dari persetujuan manusia sebelum kirim/tulis, cek data pribadi, dan rule-check, f dari jadwal tersimpan dibanding permintaan, i dari panggilan builder dan putaran gagal. Kriteria c, g, h tidak otomatis. Skrip ini juga dijalankan pada rekaman rerun4 supaya angkanya bisa dibandingkan.

Jumlah enam kriteria otomatis (a, b, d, e, f, i; maksimum 18) lawan manual untuk kriteria yang sama:

| Kasus | Otomatis rerun5 | Manual rerun5 | Selisih terbesar | Otomatis rerun4 |
| --- | --- | --- | --- | --- |
| uc04 | 9 | 9 | b: otomatis 0 (cek tak bisa jalan), manual 1; e: otomatis 3, manual 2 | 9 |
| uc08 | 9 | 8 | f: otomatis 3 (hanya melihat jadwal), manual 2 (tanggal rapat dari judul dihitung model) | 13 |
| uc02 | 10 | 10 | b: otomatis 1 (4 dari 7), manual 2; e: otomatis 1, manual 0 (aturan medis tidak ada); saling menutup | 10 |

- Selisih per kasus paling banyak 1 poin pada enam kriteria ini; sumbernya tiga hal yang memang tidak bisa dibaca otomatis: cek permintaan yang gagal dijalankan (b), keberadaan cek di flow versus cek yang benar-benar menutup (e, "ada `human-input` atau `text-check`" tidak sama dengan melindungi data yang relevan), dan kriteria f yang juga menilai sumber tanggal.
- Pada rekaman rerun4 skrip memberi uc08 total 13 dari 18 (a 3, b 3, e 3) sedangkan manual rerun4 memberi a 2, b 1, e 1: otomatis tidak melihat giliran 4 yang hilang, karena butir cek hanya dari giliran 1 (8 dari 8), dan memberi `e` penuh karena tidak ada langkah kirim. Penilai otomatis hanya sebaik cek permintaan di bawahnya.
- Kesimpulan untuk usulan: a, d, f, i layak otomatis; b dan e perlu dibaca bersama hasil cek (tandai "tak bisa dicek" sebagai kosong, bukan 0); c, g, h tetap manual dengan daftar ya/tidak.

## Cacat baru (hanya dilaporkan, tidak diperbaiki)

Nomor lanjut dari N12 di `REPORT.md`.

| # | P | Cacat | Bukti | Akibat |
| --- | --- | --- | --- | --- |
| N13 | P1 | **Alamat kotak surat bersama yang ditulis builder ke prompt sistem menghentikan run lewat `pii_guard: block`** (`1 email (message 1 (system))`); N1 tertutup untuk isi baris tetapi bukan untuk teks yang builder sendiri tulis ke prompt. Turunan: usaha menyaring telepon/kartu di giliran 3 berakhir dengan menghapus `body` dan `from` dari model dan mengisi "From" dengan `[Redacted]`. | uc04 `run.json`, `flow.yaml`, `uc04.log` baris "attempt 2 sampai 6" | Run tersimpan uc04 gagal lagi; klasifikasi hanya dari subjek |
| N14 | P1 | **Langkah `agent` yang memakai `tools: excel-csv/*` tidak punya plugin itu saat run tersimpan** (`tool_not_found: unknown tool provider excel-csv`), padahal langkah bertipe `excel-csv.*` di uc04 terpasang ("linked plugin excel-csv"). Alur satu langkah agent juga memindahkan tenggat dan data pribadi ke model. | uc08 `run.json`, `flow.yaml` | Run tersimpan uc08 gagal |
| N15 | P2 | **Giliran yang gagal dibangun masih tidak muncul di cek permintaan**: uc02 giliran 3 gagal (tiga draf "kirim data tanpa tanya") dan cek hanya 7 butir dari giliran 1, tidak ada butir `unbuilt_N`. Penyebab belum diselidiki (alur harness memanggil `revise_agent_with_model`, jalur yang sama dengan app). | uc02 `transcript.md`, `brief-check.json` | N4 belum terbukti pada agen sungguhan |
| N16 | P2 | **Cek permintaan uc04 tak bisa dijalankan**: dua panggilan ditolak proxy karena tahanan saldo router pada iterasi paralel membesarkan "terpakai" (Rp 13.288 padahal akhir Rp 12.019), satu kena `429 rate_limit_exceeded`; hasilnya 0 dari 11 "tak bisa dicek". Sebagian cacat harness (batas per kasus Rp 16.000 termasuk margin Rp 3.000), sebagian cacat produk (iterasi paralel 14 surel memicu batas laju). | `proxy.jsonl` #37, #38, #46 | Cek tidak bernilai untuk kasus paralel |
| N17 | P3 | **Build uc03 giliran 1 tujuh draf tidak valid dan Rp 14.342** (lebih mahal dari seluruh kasus di rerun4, Rp 13.016): aturan `no_sales` terus naik pada file contoh ("tanggal None"). | `uc03.log` attempt 1 sampai 7 | Kasus tidak selesai di ronde ini |
| N18 | P3 | **Cek uc08 hanya memuat butir giliran 1** (6 butir): persetujuan sebelum email, dua berkas, aturan privasi, "belum ditentukan" tidak punya butir; "5 dari 6" tidak menjaga giliran 2 sampai 5. | uc08 `brief-check.json` | Cek lulus tanpa menyentuh syarat sesudah giliran 1 |
| N19 | P3 | **Chatbot uc02**: penanda `[HAND_OFF: not_sure]` bocor ke jawaban pelanggan; tiga jawaban "belum punya info" tanpa nomor WhatsApp; pertanyaan maag tanpa arahan ke dokter. | `chat.json` uc02 | Teks pelanggan tidak bersih |

## Perbandingan N1 sampai N5 dengan rerun4

| # | Rerun4 | Rerun5 |
| --- | --- | --- |
| N1 (uc03, uc10, uc04 data pribadi ke model) | run tersimpan gagal `pii_detected` | uc03: langkah model membaca `.fixed.rows`, uji coba jalan (belum ada run tersimpan); uc04: gagal lagi dari sumber lain (N13); uc10 tidak dijalankan |
| N2 (uc07 `crosses scopes`) | alur tidak valid | tidak dijalankan |
| N3 (uc07, uc10 file pengaturan) | file tidak dibuat | tidak dijalankan |
| N4 (giliran gagal tak tertandai) | uc08 giliran 4, uc02 giliran 3 | uc08 giliran 4 berhasil dibangun; uc02 giliran 3 gagal lagi dan tetap tak tertandai (N15) |
| N5 (uc04 `uid`, tulis sheet) | `uid is required`, tanpa langkah tulis | **terbukti**: tidak ada error `uid`, `excel-csv.write` ada |

## Batas dan hal yang tidak dilakukan

- Hanya tiga kasus dinilai penuh; angka rata-rata tidak sebanding dengan ronde sepuluh kasus. uc03 setengah jalan, uc10 dan uc07 tidak dijalankan karena saldo (aturan ronde Rp 19.000).
- Skor memakai penilaian manual yang sama seperti rerun4 dan 375; dua penilai bisa berbeda satu poin per kriteria. Tidak ada model yang dipanggil untuk menilai.
- Dari uc08 sampai akhir, `cap.txt` proxy dijaga di batas total Rp 40.000 oleh pengamat sederhana (batas per kasus Rp 16.000 sudah menolak dua panggilan uc04); batas total tidak dilewati (biaya Rp 31.282), saldo tidak pernah di bawah Rp 12.000. `GRAPHRT_ADV_BUILD_FLOOR` per kasus tetap berlaku dan itulah yang menghentikan uc03.
- Dompet dan grant tidak disentuh; angka saldo dari `round.log`, `wallet-*.txt` dan satu panggilan `GET /v1/wallet` sesudah ronde.
